//! Opt-in diagnostics for NoteChest, sent to the project's Atalaya server.
//!
//! Two things can be sent, each only after the user turns it on (both are off until
//! then, and a missing or damaged settings file counts as off):
//!
//! - **Crash and error reports**: when NoteChest panics or its own code logs an error,
//!   the scrubbed message (see [`scrub`]), the source file and line, the app version,
//!   the system kind and how it was installed. A panic is saved in the data folder
//!   (`telemetry/pending`) and sent on the next start.
//! - **A daily anonymous ping**: version, system kind, install channel and interface
//!   language, at most once a day, with no identifier of any kind.
//!
//! Never sent: card titles or content, tags, file names, paths, user names, e-mail
//! addresses, settings, AI prompts or keys, the database, log files, the host name, or
//! any per-install or per-user id. The server does not keep IP addresses.
//!
//! Nothing here blocks the caller on the network: sending happens on a background
//! thread. Builds without a destination (development builds, forks) never send.

pub mod config;
mod report;
pub mod scrub;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use tracing::{Event, Level, Subscriber, field::Field};
use tracing_subscriber::layer::{Context, Layer};

pub use config::Consent;
pub use report::{AppInfo, Kind, Ping, Report};

use config::Stored;
use scrub::Identity;

/// Where release builds send, in Sentry DSN form (`https://<key>@host/<project id>`).
/// The ingest key only allows *sending* to the NoteChest project; like any crash
/// reporter's DSN it ships inside every binary, so it is not a secret. Empty: the
/// feature is hidden. Overridden at build time by the `NOTECHEST_TELEMETRY_DSN`
/// environment variable.
const BUILT_IN_DSN: &str =
    "https://atl_512f75bece4074f441456c3a641e8ce23379ad8dc9b2e394@atalaya.fitty.ar/2";

/// Target of the panic log line in `main`, which this crate reports itself: a
/// panic must not also be reported a second time as a logged error.
pub const PANIC_TARGET: &str = "notechest::panic";

/// Pending reports kept at most; newer ones are dropped while the server is unreachable.
const MAX_PENDING: usize = 20;
/// Logged errors reported per run at most (each call site once).
const MAX_ERRORS_PER_RUN: usize = 10;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);

/// The Atalaya endpoints and key, from a DSN.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Endpoint {
    key: String,
    envelope_url: String,
    logs_url: String,
}

impl Endpoint {
    fn parse(dsn: &str) -> Option<Self> {
        let (scheme, rest) = dsn.trim().split_once("://")?;
        if scheme != "https" && scheme != "http" {
            return None;
        }
        let (key, rest) = rest.split_once('@')?;
        let (host, project) = rest.split_once('/')?;
        let project = project.trim_end_matches('/');
        if key.is_empty()
            || host.is_empty()
            || project.is_empty()
            || !project.chars().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        Some(Self {
            key: key.to_owned(),
            envelope_url: format!("{scheme}://{host}/api/{project}/envelope/"),
            logs_url: format!("{scheme}://{host}/v1/logs"),
        })
    }

    /// The runtime override (for testing against a local Atalaya), then the
    /// destination built into release builds.
    fn configured() -> Option<Self> {
        if let Some(dsn) = std::env::var("NOTECHEST_TELEMETRY_DSN")
            .ok()
            .filter(|d| !d.is_empty())
        {
            return Self::parse(&dsn);
        }
        // Development builds never send unless told to by the variable above.
        if cfg!(debug_assertions) {
            return None;
        }
        Self::parse(option_env!("NOTECHEST_TELEMETRY_DSN").unwrap_or(BUILT_IN_DSN))
    }
}

enum Command {
    Report(Box<Report>),
    /// Write the settings file, then send or delete pending reports.
    Save,
    Flush,
    Ping {
        language: String,
    },
}

struct State {
    root: PathBuf,
    endpoint: Endpoint,
    stored: Mutex<Stored>,
    who: Identity,
    channel: Mutex<String>,
    tx: Mutex<mpsc::Sender<Command>>,
    seen_errors: Mutex<HashSet<(&'static str, u32)>>,
}

static STATE: OnceLock<Arc<State>> = OnceLock::new();

impl State {
    fn consent(&self) -> Consent {
        self.stored.lock().consent.unwrap_or_default()
    }

    fn pending_dir(&self) -> PathBuf {
        self.root.join("telemetry").join("pending")
    }

    fn send(&self, command: Command) {
        // The worker only goes away when the process ends.
        let _ = self.tx.lock().send(command);
    }

    fn app_info(&self) -> AppInfo {
        AppInfo::current(&self.channel.lock())
    }
}

/// Start the telemetry worker for the data folder `root`. Sends any report left
/// by a crash in the previous run (if the user allows it). Call once, before
/// logging starts; does nothing in builds without a destination.
pub fn init(root: &Path) {
    let Some(endpoint) = Endpoint::configured() else {
        return;
    };
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(State {
        root: root.to_owned(),
        endpoint,
        stored: Mutex::new(Stored::load(root)),
        who: Identity::current(),
        channel: Mutex::new("unknown".to_owned()),
        tx: Mutex::new(tx),
        seen_errors: Mutex::default(),
    });
    if STATE.set(state.clone()).is_err() {
        return;
    }
    let worker = state.clone();
    let spawned = std::thread::Builder::new()
        .name("telemetry".into())
        .spawn(move || run_worker(&worker, &rx));
    if spawned.is_ok() {
        state.send(Command::Flush);
    }
}

/// Whether this build can send anything at all (it has a destination). When
/// `false`, the settings and the question are not shown.
pub fn available() -> bool {
    STATE.get().is_some()
}

/// The user's choices, or `None` if they have not been asked yet.
pub fn consent() -> Option<Consent> {
    STATE.get().and_then(|s| s.stored.lock().consent)
}

/// Record the user's choices. Takes effect at once; the file is written on the
/// telemetry thread, so this never blocks. Turning crash reports off deletes
/// reports not sent yet.
pub fn set_consent(consent: Consent) {
    if let Some(state) = STATE.get() {
        state.stored.lock().consent = Some(consent);
        state.send(Command::Save);
    }
}

/// How NoteChest was installed (`store`, `appimage`, `installer`…), for reports and
/// pings. Unknown until set.
pub fn set_channel(channel: &str) {
    if let Some(state) = STATE.get() {
        *state.channel.lock() = report::token(channel);
    }
}

/// Send today's anonymous ping in the background, if the user allows it and it was
/// not sent today yet. `language` is the interface language code.
pub fn ping(language: &str) {
    if let Some(state) = STATE.get() {
        state.send(Command::Ping {
            language: language.to_owned(),
        });
    }
}

/// Save a crash report for a panic, if the user allows it. Called from the panic
/// hook: writes the report to disk right away (the process may be about to end),
/// and the worker sends it now or on the next start.
pub fn record_panic(info: &std::panic::PanicHookInfo<'_>) {
    let Some(state) = STATE.get() else {
        return;
    };
    if !state.consent().crash_reports {
        return;
    }
    let message = info
        .payload_as_str()
        .unwrap_or("panic with a non-string payload");
    let (file, line) = info
        .location()
        .map_or(("<unknown>", 0), |l| (l.file(), l.line()));
    let report = build_report(state, Kind::Panic, message, file, line, "");
    if write_pending(state, &report).is_ok() {
        state.send(Command::Flush);
    }
}

fn build_report(
    state: &State,
    kind: Kind,
    message: &str,
    file: &str,
    line: u32,
    module: &str,
) -> Report {
    let (file, in_app) = report::source_path(file);
    let thread = match std::thread::current().name() {
        Some("main") => "main",
        _ => "worker",
    };
    Report {
        id: uuid::Uuid::now_v7().simple().to_string(),
        time: report::unix_seconds(SystemTime::now()),
        kind,
        message: scrub::scrub(message, &state.who),
        file,
        line,
        module: report::token(module),
        thread: thread.to_owned(),
        in_app,
        app: state.app_info(),
    }
}

fn write_pending(state: &State, report: &Report) -> std::io::Result<()> {
    let dir = state.pending_dir();
    std::fs::create_dir_all(&dir)?;
    if pending_files(&dir).len() >= MAX_PENDING {
        return Ok(());
    }
    let json = serde_json::to_vec_pretty(report)?;
    // Write under a temporary name so the worker never reads half a file.
    let tmp = dir.join(format!("{}.tmp", report.id));
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, dir.join(format!("{}.json", report.id)))
}

/// Pending report files, oldest first (ids are UUIDv7, ordered by time).
fn pending_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_send_request(Some(RESPONSE_TIMEOUT))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT))
        .user_agent(concat!("notechest/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// What to do with a report after trying to send it.
enum Delivery {
    /// Sent, or refused for good (a malformed report or a revoked key): delete it.
    Done,
    /// The server could not be reached or is busy: keep it for later.
    Retry,
}

fn delivery<T>(result: Result<T, ureq::Error>) -> Delivery {
    match result {
        Ok(_) => Delivery::Done,
        Err(ureq::Error::StatusCode(code)) if code == 429 || code >= 500 => Delivery::Retry,
        Err(ureq::Error::StatusCode(code)) => {
            tracing::warn!("telemetry refused by the server (HTTP {code})");
            Delivery::Done
        }
        Err(e) => {
            tracing::debug!("telemetry not sent: {e}");
            Delivery::Retry
        }
    }
}

fn run_worker(state: &State, rx: &mpsc::Receiver<Command>) {
    let agent = agent();
    while let Ok(command) = rx.recv() {
        match command {
            Command::Report(report) => {
                if state.consent().crash_reports && write_pending(state, &report).is_ok() {
                    flush(state, &agent);
                }
            }
            Command::Save => {
                let stored = state.stored.lock().clone();
                if let Err(e) = stored.save(&state.root) {
                    tracing::warn!("cannot save the telemetry settings: {e}");
                }
                flush(state, &agent);
            }
            Command::Flush => flush(state, &agent),
            Command::Ping { language } => ping_now(state, &agent, &language),
        }
    }
}

/// Send pending reports, or delete them if the user no longer allows sending.
fn flush(state: &State, agent: &ureq::Agent) {
    let allowed = state.consent().crash_reports;
    for path in pending_files(&state.pending_dir()) {
        if !allowed {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let report = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Report>(&b).ok());
        let Some(report) = report else {
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let result = agent
            .post(&state.endpoint.envelope_url)
            .header(
                "x-sentry-auth",
                format!(
                    "Sentry sentry_version=7, sentry_key={}, sentry_client=notechest/{}",
                    state.endpoint.key,
                    env!("CARGO_PKG_VERSION")
                ),
            )
            .content_type("application/x-sentry-envelope")
            .send(&report.envelope()[..]);
        match delivery(result) {
            Delivery::Done => {
                let _ = std::fs::remove_file(&path);
            }
            // Offline: try again on the next start or the next report.
            Delivery::Retry => break,
        }
    }
}

fn today() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or_default()
}

fn ping_now(state: &State, agent: &ureq::Agent, language: &str) {
    let day = today();
    {
        let stored = state.stored.lock();
        if !stored.consent.unwrap_or_default().usage_stats || stored.last_ping_day == Some(day) {
            return;
        }
    }
    let ping = Ping::current(&state.channel.lock(), language);
    let body = ping.otlp_json(SystemTime::now()).to_string();
    let result = agent
        .post(&state.endpoint.logs_url)
        .header("authorization", format!("Bearer {}", state.endpoint.key))
        .content_type("application/json")
        .send(body.as_bytes());
    if matches!(delivery(result), Delivery::Done) {
        let mut stored = state.stored.lock();
        stored.last_ping_day = Some(day);
        if let Err(e) = stored.save(&state.root) {
            tracing::warn!("cannot save the telemetry settings: {e}");
        }
    }
}

/// A `tracing` layer that turns `error!` events from NoteChest's own crates into
/// error reports, when the user allows crash reports. Each call site is reported
/// once per run, and at most [`MAX_ERRORS_PER_RUN`] per run.
#[derive(Debug, Default, Clone, Copy)]
pub struct ErrorLayer;

/// The layer to add to the `tracing` subscriber.
pub fn layer() -> ErrorLayer {
    ErrorLayer
}

impl<S: Subscriber> Layer<S> for ErrorLayer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() != Level::ERROR
            || !meta.target().starts_with("notechest")
            || meta.target() == PANIC_TARGET
        {
            return;
        }
        let Some(state) = STATE.get() else {
            return;
        };
        if !state.consent().crash_reports {
            return;
        }
        let line = meta.line().unwrap_or_default();
        let file = meta.file().unwrap_or("<unknown>");
        {
            let mut seen = state.seen_errors.lock();
            if seen.len() >= MAX_ERRORS_PER_RUN || !seen.insert((file, line)) {
                return;
            }
        }
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let report = build_report(state, Kind::Error, &visitor.text, file, line, meta.target());
        state.send(Command::Report(Box::new(report)));
    }
}

/// The event's message followed by its other fields (`key=value`).
#[derive(Default)]
struct MessageVisitor {
    text: String,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        if field.name() == "message" {
            let rest = std::mem::take(&mut self.text);
            let _ = write!(self.text, "{value:?}{rest}");
        } else {
            let _ = write!(self.text, " {}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        // Plain strings are values, never code: always quote them so the scrubber
        // hides them.
        self.record_debug(field, &value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_dsn() {
        let e = Endpoint::parse("https://atl_abc@atalaya.fitty.ar/7").unwrap();
        assert_eq!(e.key, "atl_abc");
        assert_eq!(e.envelope_url, "https://atalaya.fitty.ar/api/7/envelope/");
        assert_eq!(e.logs_url, "https://atalaya.fitty.ar/v1/logs");
        assert_eq!(
            Endpoint::parse("http://atl_x@127.0.0.1:4318/1/")
                .unwrap()
                .logs_url,
            "http://127.0.0.1:4318/v1/logs"
        );
        for bad in [
            "",
            "atalaya.fitty.ar/1",
            "https://atalaya.fitty.ar/1",
            "https://k@host/",
            "https://k@host/abc",
            "ftp://k@host/1",
        ] {
            assert!(Endpoint::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn pending_files_are_oldest_first_and_skip_temporaries() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.json", "a.json", "c.tmp"] {
            std::fs::write(dir.path().join(name), b"{}").unwrap();
        }
        let names: Vec<String> = pending_files(dir.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.json", "b.json"]);
    }

    #[test]
    fn visitor_quotes_string_fields() {
        struct V(MessageVisitor);
        let mut v = V(MessageVisitor::default());
        tracing::field::Visit::record_str(
            &mut v.0,
            &tracing::field::FieldSet::new(&["tool"], tracing::callsite::Identifier(&CALLSITE))
                .field("tool")
                .unwrap(),
            "My secret card",
        );
        let scrubbed = scrub::scrub(&v.0.text, &Identity::default());
        assert_eq!(scrubbed, "tool=\"…\"");
    }

    struct Callsite;
    static CALLSITE: Callsite = Callsite;
    impl tracing::callsite::Callsite for Callsite {
        fn set_interest(&self, _: tracing::subscriber::Interest) {}
        fn metadata(&self) -> &tracing::Metadata<'_> {
            unreachable!()
        }
    }
}
