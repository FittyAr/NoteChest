//! What is sent, built field by field: nothing is collected implicitly (no SDK
//! defaults such as host names, user names, IP-derived user ids or breadcrumbs).
//!
//! - Crash and error reports go as Sentry envelopes, which Atalaya groups into issues.
//! - The daily ping goes as one OTLP/JSON log record (`event.name = notechest.ping`).

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A Rust panic.
    Panic,
    /// An `error!` logged by NoteChest's own code.
    Error,
}

/// Facts about the app build and the system kind, shared by every report and ping.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    /// NoteChest version.
    pub version: String,
    /// `windows` or `linux`.
    pub os: String,
    /// CPU architecture (`x86_64`, `aarch64`).
    pub arch: String,
    /// How NoteChest was installed (`store`, `appimage`, `installer`, …).
    pub channel: String,
    /// `release` or `debug`.
    pub build: String,
}

impl AppInfo {
    pub(crate) fn current(channel: &str) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            channel: token(channel),
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
            .to_owned(),
        }
    }
}

/// A crash or error report waiting to be sent. Saved as JSON in the data folder
/// (`telemetry/pending`) so a crash can be sent on the next start, and so it can be
/// read by the user before it leaves the computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Random event id (32 hex digits).
    pub id: String,
    /// Seconds since 1970-01-01 UTC.
    pub time: f64,
    /// Panic or logged error.
    pub kind: Kind,
    /// The message, scrubbed (see [`crate::scrub`]).
    pub message: String,
    /// Source file, relative to the repository or to the dependency's crate folder.
    pub file: String,
    /// Line in [`Self::file`].
    pub line: u32,
    /// Rust module that logged the error (empty for panics).
    pub module: String,
    /// `main` or `worker`.
    pub thread: String,
    /// Whether the file is NoteChest's own code (not a dependency or the standard library).
    pub in_app: bool,
    /// Build and system kind.
    pub app: AppInfo,
}

impl Report {
    /// The Sentry envelope for this report.
    pub fn envelope(&self) -> Vec<u8> {
        let level = match self.kind {
            Kind::Panic => "fatal",
            Kind::Error => "error",
        };
        let kind = match self.kind {
            Kind::Panic => "panic",
            Kind::Error => "error",
        };
        let module = (!self.module.is_empty()).then(|| self.module.clone());
        let event = json!({
            "event_id": self.id,
            "timestamp": self.time,
            "platform": "native",
            "level": level,
            "logger": module,
            "release": format!("notechest@{}", self.app.version),
            "environment": if self.app.build == "release" { "production" } else { "development" },
            "exception": { "values": [{
                "type": kind,
                "value": self.message,
                "module": module,
                "mechanism": { "type": kind, "handled": self.kind == Kind::Error },
                "stacktrace": { "frames": [{
                    "filename": self.file,
                    "module": module,
                    "lineno": self.line,
                    "in_app": self.in_app,
                }]},
            }]},
            "culprit": format!("{}:{}", self.file, self.line),
            "fingerprint": [kind, self.file, digitless(&self.message)],
            "tags": {
                "service.name": "notechest",
                "os": self.app.os,
                "arch": self.app.arch,
                "channel": self.app.channel,
                "thread": self.thread,
            },
            "contexts": {
                "os": { "name": self.app.os },
                "app": { "app_version": self.app.version, "build_type": self.app.build },
            },
        });
        let body = event.to_string();
        let mut out = Vec::with_capacity(body.len() + 100);
        out.extend_from_slice(json!({ "event_id": self.id }).to_string().as_bytes());
        out.push(b'\n');
        out.extend_from_slice(
            json!({ "type": "event", "length": body.len() })
                .to_string()
                .as_bytes(),
        );
        out.push(b'\n');
        out.extend_from_slice(body.as_bytes());
        out.push(b'\n');
        out
    }
}

/// Group messages that differ only in numbers (lengths, indexes) together.
fn digitless(message: &str) -> String {
    message
        .chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect()
}

/// The daily anonymous ping: no identifier of any kind, so pings from the same
/// computer on different days cannot be linked to each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping {
    /// Build and system kind.
    pub app: AppInfo,
    /// Interface language (`en`, `es`, `pt-BR`…).
    pub language: String,
    /// Linux distribution id from `/etc/os-release` (`ubuntu`, `fedora`…).
    pub distro: String,
    /// Linux distribution version (`24.04`).
    pub distro_version: String,
    /// `wayland` or `x11` on Linux.
    pub session: String,
    /// Linux desktop (`KDE`, `GNOME`…).
    pub desktop: String,
}

impl Ping {
    pub(crate) fn current(channel: &str, language: &str) -> Self {
        let (distro, distro_version) = os_release();
        let env = |k: &str| std::env::var(k).map(|v| token(&v)).unwrap_or_default();
        Self {
            app: AppInfo::current(channel),
            language: token(language),
            distro,
            distro_version,
            session: env("XDG_SESSION_TYPE"),
            desktop: env("XDG_CURRENT_DESKTOP"),
        }
    }

    /// The OTLP/JSON `ExportLogsServiceRequest` body.
    pub fn otlp_json(&self, now: SystemTime) -> Value {
        let nanos = now
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
            .to_string();
        let kv = |k: &str, v: &str| json!({ "key": k, "value": { "stringValue": v } });
        let mut attributes = vec![
            kv("event.name", "notechest.ping"),
            kv("os.type", &self.app.os),
            kv("host.arch", &self.app.arch),
            kv("app.channel", &self.app.channel),
            kv("app.build", &self.app.build),
            kv("app.language", &self.language),
        ];
        for (k, v) in [
            ("os.distro", &self.distro),
            ("os.distro_version", &self.distro_version),
            ("linux.session", &self.session),
            ("linux.desktop", &self.desktop),
        ] {
            if !v.is_empty() {
                attributes.push(kv(k, v));
            }
        }
        json!({ "resourceLogs": [{
            "resource": { "attributes": [
                kv("service.name", "notechest"),
                kv("service.version", &self.app.version),
            ]},
            "scopeLogs": [{
                "scope": { "name": "notechest-telemetry" },
                "logRecords": [{
                    "timeUnixNano": nanos,
                    "observedTimeUnixNano": nanos,
                    "severityNumber": 9,
                    "severityText": "INFO",
                    "eventName": "notechest.ping",
                    "body": { "stringValue": "daily ping" },
                    "attributes": attributes,
                }],
            }],
        }]})
    }
}

/// Distribution id and version from `/etc/os-release` (empty elsewhere).
fn os_release() -> (String, String) {
    if !cfg!(target_os = "linux") {
        return (String::new(), String::new());
    }
    let text = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    parse_os_release(&text)
}

fn parse_os_release(text: &str) -> (String, String) {
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
            .map(|v| token(v.trim_matches(['"', '\''])))
            .unwrap_or_default()
    };
    (field("ID"), field("VERSION_ID"))
}

/// A short, plain value: letters, digits and `._:-` only, at most 32 characters.
/// Anything else (an unexpected or crafted value) is dropped, never sent as is.
pub(crate) fn token(s: &str) -> String {
    let s = s.trim();
    if s.is_empty()
        || s.len() > 32
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
    {
        return String::new();
    }
    s.to_owned()
}

/// Seconds since 1970 as a float, for Sentry's `timestamp`.
pub(crate) fn unix_seconds(now: SystemTime) -> f64 {
    now.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or_default()
}

/// `file` as it is shown in reports: relative to the repository for NoteChest's own
/// code, `crate-version/src/…` for dependencies, `library/…` for the standard
/// library. Never an absolute path (which would name the build or home folder).
pub(crate) fn source_path(file: &str) -> (String, bool) {
    let file = file.replace('\\', "/");
    if let Some(i) = file.find("crates/notechest") {
        return (file[i..].to_owned(), true);
    }
    if let Some(i) = file.find("/registry/src/") {
        // …/registry/src/index.crates.io-xxxx/crate-1.2.3/src/lib.rs
        let rest = &file[i + "/registry/src/".len()..];
        let rest = rest.split_once('/').map_or(rest, |(_, r)| r);
        return (rest.to_owned(), false);
    }
    if let Some(i) = file.find("/library/") {
        return (file[i + 1..].to_owned(), false);
    }
    if !file.starts_with('/') && !file.contains(':') {
        return (file, false);
    }
    // Some other absolute path: keep only the last two components.
    let parts: Vec<&str> = file.rsplit('/').take(2).collect();
    (parts.into_iter().rev().collect::<Vec<_>>().join("/"), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> AppInfo {
        AppInfo {
            version: "2.0.0".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            channel: "appimage".into(),
            build: "release".into(),
        }
    }

    #[test]
    fn envelope_has_only_the_listed_fields() {
        let r = Report {
            id: "0123456789abcdef0123456789abcdef".into(),
            time: 1.5,
            kind: Kind::Panic,
            message: "index out of bounds: the len is 3 but the index is 5".into(),
            file: "crates/notechest-ui/src/card_pane.rs".into(),
            line: 42,
            module: String::new(),
            thread: "main".into(),
            in_app: true,
            app: app(),
        };
        let bytes = r.envelope();
        let text = String::from_utf8(bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        let item: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(item["length"].as_u64().unwrap() as usize, lines[2].len());
        let ev: Value = serde_json::from_str(lines[2]).unwrap();
        let mut keys: Vec<&str> = ev.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "contexts",
                "culprit",
                "environment",
                "event_id",
                "exception",
                "fingerprint",
                "level",
                "logger",
                "platform",
                "release",
                "tags",
                "timestamp"
            ]
        );
        assert_eq!(
            ev["fingerprint"][2],
            "index out of bounds: the len is # but the index is #"
        );
        assert_eq!(
            ev["exception"]["values"][0]["stacktrace"]["frames"][0]["in_app"],
            true
        );
    }

    #[test]
    fn ping_has_no_identifier() {
        let p = Ping {
            app: app(),
            language: "es".into(),
            distro: "ubuntu".into(),
            distro_version: "24.04".into(),
            session: "wayland".into(),
            desktop: String::new(),
        };
        let body = p.otlp_json(UNIX_EPOCH).to_string();
        for forbidden in ["id\"", "user", "host.name", "uuid"] {
            assert!(!body.contains(forbidden), "{forbidden} in {body}");
        }
        assert!(body.contains("\"notechest.ping\""));
        // Empty values are left out.
        assert!(!body.contains("linux.desktop"));
    }

    #[test]
    fn tokens_drop_unexpected_values() {
        assert_eq!(token("KDE"), "KDE");
        assert_eq!(token("ubuntu:GNOME"), "ubuntu:GNOME");
        assert_eq!(token("has space"), "");
        assert_eq!(token(&"x".repeat(40)), "");
    }

    #[test]
    fn os_release_fields() {
        let text = "NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"x\"\n";
        assert_eq!(parse_os_release(text), ("ubuntu".into(), "24.04".into()));
    }

    #[test]
    fn source_paths_are_never_absolute() {
        assert_eq!(
            source_path("crates/notechest-ui/src/app.rs"),
            ("crates/notechest-ui/src/app.rs".into(), true)
        );
        assert_eq!(
            source_path("/home/runner/work/NoteChest/NoteChest/crates/notechest-db/src/lib.rs"),
            ("crates/notechest-db/src/lib.rs".into(), true)
        );
        assert_eq!(
            source_path(
                "/home/bob/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.11/src/window.rs"
            ),
            ("gpui-pre-0.3.11/src/window.rs".into(), false)
        );
        assert_eq!(
            source_path(
                "C:\\Users\\bob\\.cargo\\registry\\src\\index.crates.io-x\\zip-9.3.0\\src\\read.rs"
            ),
            ("zip-9.3.0/src/read.rs".into(), false)
        );
        assert_eq!(
            source_path("/rustc/abc123/library/core/src/str/mod.rs"),
            ("library/core/src/str/mod.rs".into(), false)
        );
        assert_eq!(
            source_path("/home/bob/secret/project/src/x.rs"),
            ("src/x.rs".into(), false)
        );
    }
}
