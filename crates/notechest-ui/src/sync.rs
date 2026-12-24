//! When the collection syncs, and what the views need to know about it.
//!
//! The engine (`notechest-sync`) does the work; here it gets its key (from the credential
//! store), its places (a folder, a WebDAV server and the local network, from the local preferences) and its
//! moments: shortly after a change, every minute, and before quitting. The local network is
//! in `sync_lan`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::{App, AppContext as _, Global, Task, Window};
use notechest_core::{CardFilter, CardId, UserId};
use notechest_db::Database;
use notechest_devices::{
    self as devices, AFTER_CHANGES, EVERY, Found, Hooks, Keys, Net, Phase, Places, Ready, Round,
    Setup, Where, conflicts_of, describe,
};
use notechest_i18n::t;
use notechest_sync::{
    Engine, OtherVersion, RecoveryPhrase, Report, Resolution, SyncError, SyncResult,
};
use notechest_transport::Internet;
use zeroize::Zeroizing;

use crate::local_config::LocalPreferences;
use crate::state::{AppState, Session};
use crate::sync_lan;
use crate::workspace::Workspace;

/// How long quitting may wait for the last changes to be sent.
const BEFORE_QUIT: Duration = Duration::from_secs(5);

/// The credential store of the system.
struct Credentials;

impl Keys for Credentials {
    fn read(&self, vault: uuid::Uuid) -> Option<Zeroizing<String>> {
        crate::secrets::read_vault_key(vault)
    }

    fn write(&self, vault: uuid::Uuid, key: Option<&str>) -> bool {
        crate::secrets::write_vault_key(vault, key)
            .inspect_err(|e| tracing::warn!("credential store, sync key: {e}"))
            .is_ok()
    }
}

/// Where this computer syncs, from the local preferences.
fn places(cx: &mut App) -> Places {
    let config = LocalPreferences::snapshot(cx);
    Places {
        folder: config.sync,
        dav: config.sync_dav,
        lan: config.sync_lan,
    }
}

#[derive(Default)]
pub struct Sync {
    phase: Phase,
    engine: Option<Engine>,
    user: Option<UserId>,
    places: Places,
    net: Option<Arc<Net>>,
    /// The credential store did not take the key: it is lost on quitting.
    key_not_kept: bool,
    running: bool,
    last_try: Option<Instant>,
    last_done: Option<i64>,
    last_report: Report,
    error: Option<String>,
    /// Why the last change to the setup was not made. A round that goes well does not clear it.
    setup_error: Option<String>,
    /// What the server said the last time.
    dav_error: Option<String>,
    /// It did not take the password. It is not tried again until the user says so: servers
    /// lock accounts after some tries.
    dav_locked: bool,
    conflicts: Rc<HashMap<CardId, Vec<OtherVersion>>>,
    /// Another app is in front. Only on phones, which may freeze this one at any moment.
    away: bool,
}

impl Global for Sync {}

fn state(cx: &mut App) -> &mut Sync {
    if !cx.has_global::<Sync>() {
        cx.set_global(Sync::default());
    }
    cx.global_mut::<Sync>()
}

fn get(cx: &App) -> Option<&Sync> {
    cx.try_global::<Sync>()
}

pub fn phase(cx: &App) -> Phase {
    get(cx).map_or(Phase::Unknown, |s| s.phase)
}

pub fn running(cx: &App) -> bool {
    get(cx).is_some_and(|s| s.running)
}

pub fn error(cx: &App) -> Option<String> {
    let s = get(cx)?;
    s.setup_error.clone().or_else(|| s.error.clone())
}

/// The user went on to something else.
pub fn forget_setup_error(cx: &mut App) {
    state(cx).setup_error = None;
}

pub fn key_not_kept(cx: &App) -> bool {
    get(cx).is_some_and(|s| s.key_not_kept)
}

pub fn folder(cx: &App) -> Option<PathBuf> {
    get(cx)?.places.folder.as_ref().map(|f| f.path.clone())
}

/// The address of the server.
pub fn dav(cx: &App) -> Option<(String, String)> {
    let dav = get(cx)?.places.dav.as_ref()?;
    Some((dav.address.clone(), dav.user.clone()))
}

pub fn dav_error(cx: &App) -> Option<String> {
    get(cx)?.dav_error.clone()
}

/// Whether this computer would go on syncing without the server.
pub fn can_leave_dav(cx: &App) -> bool {
    get(cx).is_some_and(|s| {
        s.places.folder.is_some() || s.net.as_ref().is_some_and(|n| !n.devices().is_empty())
    })
}

/// Whether this computer would go on syncing without the local network.
pub fn can_leave_lan(cx: &App) -> bool {
    get(cx).is_some_and(|s| s.places.folder.is_some() || s.places.dav.is_some())
}

/// This device in the local network, if it takes part.
pub(crate) fn net(cx: &App) -> Option<Arc<Net>> {
    get(cx)?.net.clone()
}

pub(crate) fn uses_lan(cx: &App) -> bool {
    get(cx).is_some_and(|s| s.places.lan.is_some())
}

pub(crate) fn engine(cx: &App) -> Option<Engine> {
    get(cx)?.engine.clone()
}

/// What linking needs to know.
pub(crate) fn setup(cx: &mut App) -> (Option<Engine>, Option<Arc<Net>>, Places) {
    let places = places(cx);
    let s = state(cx);
    (s.engine.clone(), s.net.clone(), places)
}

/// Whether the user who syncs is the one signed in.
pub(crate) fn is_signed_in(cx: &App) -> bool {
    let me = AppState::session(cx).map(|s| s.user.id);
    me.is_some() && get(cx).is_some_and(|s| s.user == me)
}

/// Leave the local network until somebody signs in.
pub(crate) fn disconnect(cx: &mut App) {
    let net = state(cx).net.take();
    cx.background_spawn(async move { drop(net) }).detach();
}

pub(crate) fn fail(text: String, cx: &mut App) {
    state(cx).error = Some(text);
    cx.refresh_windows();
}

/// When the last round finished well (ms), and what it did.
pub fn last(cx: &App) -> Option<(i64, Report)> {
    let s = get(cx)?;
    // With other devices only, they may be the ones that call.
    let called = match (&s.places.folder, &s.places.dav, &s.net) {
        (None, None, Some(net)) => net.last(),
        _ => None,
    };
    Some((s.last_done.max(called)?, s.last_report))
}

/// The other versions of a card, if there is something to choose.
pub fn others(cx: &App, card: CardId) -> Option<Vec<OtherVersion>> {
    get(cx)?.conflicts.get(&card).cloned()
}

pub fn has_conflict(cx: &App, card: CardId) -> bool {
    get(cx).is_some_and(|s| s.conflicts.contains_key(&card))
}

pub fn conflict_count(cx: &App) -> usize {
    get(cx).map_or(0, |s| s.conflicts.len())
}

/// The engine, to save cards of `owner` without overwriting what arrives meanwhile.
pub fn engine_for(cx: &App, owner: UserId) -> Option<Engine> {
    let s = get(cx)?;
    (s.user == Some(owner)).then(|| s.engine.clone())?
}

/// What this device is called on the others.
pub(crate) fn device_name() -> String {
    crate::host::get().map_or_else(devices::device_name, |h| h.device_name.clone())
}

impl Sync {
    fn take(&mut self, found: Found) {
        self.phase = found.phase;
        self.engine = found.engine;
        self.user = found.user;
        self.places = found.places;
        self.key_not_kept = found.key_not_kept;
        self.conflicts = Rc::new(found.conflicts);
    }
}

/// Look at the setup of the user who signed in, and keep syncing from now on.
pub fn start(window: &mut Window, cx: &mut App) {
    refresh(window, cx);
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    window
        .spawn(cx, async move |cx| {
            loop {
                for _ in 0..5 {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if cx.update(sync_lan::listen).is_err() {
                        return;
                    }
                }
                if cx.update(tick).is_err() {
                    return;
                }
            }
        })
        .detach();
}

/// The app went to the background of a phone, or came back from there. Android may freeze it
/// within seconds: send the last changes and leave the network until the user is back.
pub fn in_front(front: bool, window: &mut Window, cx: &mut App) {
    let Some(host) = crate::host::get() else {
        return;
    };
    if state(cx).away != front {
        return;
    }
    state(cx).away = !front;
    // Somebody may be copying the invitation to another app.
    let linking = net(cx).is_some_and(|n| n.code().is_some() || n.asking().is_some());
    if front {
        // The phone may be in another network by now, and nothing told the old connection.
        if linking {
            round(window, cx);
        } else {
            connect(window, cx);
            if !uses_lan(cx) {
                round(window, cx);
            }
        }
        return;
    }
    let saved = Workspace::current(cx).map_or_else(
        || Task::ready(Ok(())),
        |ws| ws.update(cx, |ws, cx| ws.flush_checked(cx)),
    );
    let ready = ready(cx);
    if !linking {
        // The last round only calls devices whose address is known.
        (host.hear_announcements)(false);
    }
    state(cx).running |= ready.is_some();
    let task = cx.background_spawn(async move {
        let _ = saved.await;
        let worked = ready.is_some();
        if let Some(ready) = ready {
            ready.last_changes();
        }
        worked
    });
    window
        .spawn(cx, async move |cx| {
            let worked = task.await;
            let _ = cx.update(|window, cx| {
                if worked {
                    state(cx).running = false;
                }
                if !state(cx).away {
                    round(window, cx);
                } else if !linking {
                    connect(window, cx);
                }
            });
        })
        .detach();
}

fn refresh(window: &mut Window, cx: &mut App) {
    let Some(me) = AppState::session(cx).map(|s| s.user.id) else {
        return;
    };
    let same_user = get(cx).is_some_and(|s| s.user == Some(me));
    let engine = state(cx).engine.clone().filter(|_| same_user);
    let db = AppState::db(cx);
    let places = places(cx);
    let restored = LocalPreferences::snapshot(cx).sync_restored;
    let task = cx.background_spawn(async move {
        devices::look(&db, &Credentials, me, engine, places, restored)
    });
    window
        .spawn(cx, async move |cx| {
            let found = task.await;
            let _ = cx.update(|window, cx| {
                match found {
                    Ok(found) => {
                        let phase = found.phase;
                        state(cx).take(found);
                        connect(window, cx);
                        match phase {
                            Phase::On => round(window, cx),
                            Phase::NoKey | Phase::NoPlace | Phase::Restored => window
                                .push_notification(
                                    Notification::warning(t("sync.needs_attention")),
                                    cx,
                                ),
                            _ => {}
                        }
                    }
                    Err(e) => {
                        tracing::warn!("sync setup: {e}");
                        state(cx).error = Some(describe(&e));
                    }
                }
                cx.refresh_windows();
            });
        })
        .detach();
}

/// Whether rounds may run now: signed in (or locked) as the user who syncs.
fn ready(cx: &App) -> Option<Ready> {
    let s = get(cx)?;
    let me = AppState::session(cx)?.user.id;
    if s.phase != Phase::On
        || s.running
        || s.user != Some(me)
        || crate::data_operations::busy()
        || crate::updater::busy()
    {
        return None;
    }
    Some(Ready {
        engine: s.engine.clone()?,
        folder: s.places.folder.clone(),
        dav: s.places.dav.clone().filter(|_| !s.dav_locked),
        net: s.net.clone(),
    })
}

/// Join or leave the local network, as the setup says.
fn connect(window: &mut Window, cx: &mut App) {
    let s = state(cx);
    let old = s.net.take();
    let wanted = (s.phase == Phase::On && !s.away)
        .then(|| s.places.lan.clone())
        .flatten()
        .zip(s.engine.clone());
    if let Some(host) = crate::host::get() {
        (host.hear_announcements)(wanted.is_some());
    }
    if old.is_none() && wanted.is_none() {
        return;
    }
    // Closing takes a moment, and frees the port for the new one.
    let task = cx.background_spawn(async move {
        drop(old);
        wanted.map(|(lan, engine)| {
            let hooks = Hooks {
                name: device_name(),
                busy: || crate::data_operations::busy() || crate::updater::busy(),
            };
            Net::start(engine, &lan, hooks)
        })
    });
    window
        .spawn(cx, async move |cx| {
            let net = task.await;
            let _ = cx.update(|window, cx| {
                match net {
                    Some(Ok(net)) => {
                        // Unless the setup changed meanwhile.
                        if state(cx).phase == Phase::On && uses_lan(cx) && !state(cx).away {
                            state(cx).net = Some(Arc::new(net));
                            round(window, cx);
                        }
                    }
                    Some(Err(e)) => {
                        tracing::warn!("local network: {e}");
                        fail(e, cx);
                    }
                    None => {}
                }
                cx.refresh_windows();
            });
        })
        .detach();
}

fn tick(window: &mut Window, cx: &mut App) {
    if state(cx).away {
        return;
    }
    let Some(mut ready) = ready(cx) else {
        return;
    };
    // A server that did not answer waits for the next round of its own: it would hold up the
    // others each time.
    ready.dav.take_if(|_| dav_error(cx).is_some());
    let waited = get(cx)
        .and_then(|s| s.last_try)
        .map_or(EVERY, |at| at.elapsed());
    // A drive that was missing may be back.
    let retry = get(cx).is_some_and(|s| s.error.is_some()) && waited >= AFTER_CHANGES;
    if waited >= EVERY || retry {
        round(window, cx);
    } else if waited >= AFTER_CHANGES {
        let task = cx.background_spawn(async move { ready.has_news() });
        window
            .spawn(cx, async move |cx| {
                if matches!(task.await, Ok(true)) {
                    let _ = cx.update(round);
                }
            })
            .detach();
    }
}

/// The user asks for a round: a server that did not take the password is tried again.
pub fn round_now(window: &mut Window, cx: &mut App) {
    state(cx).dav_locked = false;
    if let Some(net) = net(cx) {
        net.insist();
    }
    round(window, cx);
}

/// Send and receive now, if sync is in use.
pub fn round(window: &mut Window, cx: &mut App) {
    let Some(ready) = ready(cx) else {
        return;
    };
    let s = state(cx);
    s.running = true;
    s.last_try = Some(Instant::now());
    cx.refresh_windows();
    // What is being typed goes too. If it cannot be saved, that is told elsewhere.
    let saved = Workspace::current(cx).map_or_else(
        || Task::ready(Ok(())),
        |ws| ws.update(cx, |ws, cx| ws.flush_checked(cx)),
    );
    let db = AppState::db(cx);
    let task = cx.background_spawn(async move {
        let _ = saved.await;
        ready.round(&db)
    });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| finished(result, window, cx));
        })
        .detach();
}

fn finished(result: SyncResult<Round>, window: &mut Window, cx: &mut App) {
    let s = state(cx);
    s.running = false;
    s.last_try = Some(Instant::now());
    let mut reached = false;
    let (report, problem) = match result {
        Ok(mut round) => {
            if let Some(user) = round.user.take() {
                // The lock password may have been changed on another device.
                AppState::refresh_user(cx, user);
            }
            show_conflicts(std::mem::take(&mut round.conflicts), window, cx);
            let outcome = round.outcome();
            reached = outcome.reached;
            let s = state(cx);
            match outcome.dav {
                Some(Ok(())) => s.dav_error = None,
                Some(Err(trouble)) => {
                    s.dav_error = Some(trouble.text);
                    s.dav_locked = trouble.locked;
                }
                None => {}
            }
            (outcome.report, outcome.problem)
        }
        Err(e) => (None, Some(e)),
    };
    if let Some(report) = report {
        let s = state(cx);
        // With other devices only, there may have been nobody to talk to.
        if s.places.folder.is_some() || reached {
            s.last_done = Some(notechest_core::now_millis());
        }
        s.last_report = report;
        if report.received > 0
            && let Some(ws) = Workspace::current(cx)
        {
            ws.update(cx, |ws, cx| ws.data_changed(window, cx));
        }
    }
    let known = net(cx).map(|n| (n.port(), n.known(), n.vpn()));
    if let Some((port, known, vpn)) = known
        && let Some(lan) = &mut state(cx).places.lan
        && (lan.port != port || lan.known != known || lan.vpn != vpn)
    {
        (lan.port, lan.known, lan.vpn) = (port, known, vpn);
        let lan = lan.clone();
        LocalPreferences::change(cx, |c| c.sync_lan = Some(lan));
    }
    let s = state(cx);
    match problem {
        None => s.error = None,
        Some(e) => {
            // A drive that is not connected is normal: Settings shows it, nothing pops up.
            tracing::warn!("sync round: {e}");
            let text = describe(&e);
            let is_new = s.error.as_ref() != Some(&text);
            s.error = Some(text.clone());
            if is_new && matches!(e, SyncError::NewerFormat | SyncError::OtherVault) {
                window.push_notification(Notification::error(text), cx);
            }
        }
    }
    crate::vpn::check(window, cx);
    cx.refresh_windows();
}

/// The network changed under the connections: start them again.
pub(crate) fn reconnect(window: &mut Window, cx: &mut App) {
    // A code being shown would be lost.
    let linking = net(cx).is_some_and(|n| n.code().is_some() || n.asking().is_some());
    if linking {
        round_now(window, cx);
    } else if !state(cx).away {
        connect(window, cx);
    }
}

fn show_conflicts(
    conflicts: HashMap<CardId, Vec<OtherVersion>>,
    window: &mut Window,
    cx: &mut App,
) {
    let s = state(cx);
    let more = conflicts.keys().any(|c| !s.conflicts.contains_key(c));
    s.conflicts = Rc::new(conflicts);
    if more {
        window.push_notification(Notification::warning(t("sync.new_conflicts")), cx);
    }
}

/// Another device brought changes by itself.
pub(crate) fn arrived(window: &mut Window, cx: &mut App) {
    let Some(engine) = engine(cx) else {
        return;
    };
    let db = AppState::db(cx);
    let task = cx.background_spawn(async move {
        let user = Engine::info(&db)?.and_then(|i| db.user(i.user).ok());
        Ok::<_, SyncError>((conflicts_of(&engine)?, user))
    });
    window
        .spawn(cx, async move |cx| {
            if let Ok((conflicts, user)) = task.await {
                let _ = cx.update(|window, cx| {
                    if let Some(user) = user {
                        AppState::refresh_user(cx, user);
                    }
                    state(cx).last_done = Some(notechest_core::now_millis());
                    show_conflicts(conflicts, window, cx);
                    if let Some(ws) = Workspace::current(cx) {
                        ws.update(cx, |ws, cx| ws.data_changed(window, cx));
                    }
                    cx.refresh_windows();
                });
            }
        })
        .detach();
}

/// Send the last changes before quitting, for a few seconds at most. An interrupted round
/// goes on the next time.
pub fn before_quit(cx: &mut App) -> Task<()> {
    let Some(ready) = ready(cx) else {
        return Task::ready(());
    };
    state(cx).running = true;
    let done = Arc::new(AtomicBool::new(false));
    let signal = done.clone();
    cx.background_spawn(async move {
        ready.last_changes();
        signal.store(true, Ordering::SeqCst);
    })
    .detach();
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        let start = Instant::now();
        while !done.load(Ordering::SeqCst) && start.elapsed() < BEFORE_QUIT {
            executor.timer(Duration::from_millis(50)).await;
        }
    })
}

// ── setting up ───────────────────────────────────────────────────────────────

/// Run a step of the setup in the background and take what it leaves.
pub(crate) fn step(
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&Database, UserId) -> SyncResult<Setup> + Send + 'static,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let Some(session) = AppState::session(cx).cloned() else {
        return;
    };
    if running(cx) || crate::data_operations::busy() {
        return;
    }
    let s = state(cx);
    s.running = true;
    s.error = None;
    s.setup_error = None;
    s.dav_error = None;
    s.dav_locked = false;
    cx.refresh_windows();
    let saved = Workspace::current(cx).map_or_else(
        || Task::ready(Ok(())),
        |ws| ws.update(cx, |ws, cx| ws.flush_checked(cx)),
    );
    let providers: Vec<String> = session
        .settings
        .ai_providers
        .iter()
        .filter_map(|p| Some(p.get("id")?.as_str()?.to_owned()))
        .collect();
    let restored = LocalPreferences::snapshot(cx).sync_restored;
    let db = AppState::db(cx);
    let me = session.user.id;
    let task = cx.background_spawn(async move {
        saved
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let (engine, places) = f(&db, me)?;
        if let Some(engine) = &engine {
            devices::keep_key(&db, &Credentials, engine)?;
        }
        // Joining gives the user the id of the vault.
        let id = Engine::info(&db)?.map_or(me, |i| i.user);
        if id != me && db.user(me).is_err() {
            crate::secrets::move_user(me, id, &providers);
        }
        let id = if db.user(me).is_ok() { me } else { id };
        let session = Session {
            user: db.user(id)?,
            settings: db.user_settings(id)?,
        };
        let found = devices::look(&db, &Credentials, id, engine, places, restored)?;
        Ok::<_, SyncError>((found, session))
    });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| {
                state(cx).running = false;
                let ok = match result {
                    Ok((found, session)) => {
                        let places = found.places.clone();
                        LocalPreferences::change(cx, |c| {
                            c.sync = places.folder;
                            c.sync_dav = places.dav;
                            c.sync_lan = places.lan;
                        });
                        state(cx).take(found);
                        if session.user.id != me {
                            AppState::get_mut(cx).session = Some(session);
                            crate::ai_settings::load_keys(cx);
                        }
                        true
                    }
                    Err(e) => {
                        tracing::warn!("sync setup: {e}");
                        state(cx).setup_error = Some(describe(&e));
                        false
                    }
                };
                after(ok, window, cx);
                // If it failed everything stays as it was, and the user can try again at once.
                if ok {
                    connect(window, cx);
                    round(window, cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
}

/// Whether the folder can be used: the data folder itself cannot, nor anything in it.
fn check(at: &Where, cx: &mut App) -> bool {
    let Where::Folder(path) = at else {
        return true;
    };
    let inside = path.starts_with(&AppState::get(cx).paths.root);
    if inside {
        state(cx).setup_error = Some(t("sync.error.data_folder"));
        cx.refresh_windows();
    }
    !inside
}

/// Start a vault with the cards of this computer, for the devices of the local network.
pub fn create_for_lan(
    phrase: RecoveryPhrase,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    LocalPreferences::change(cx, |c| c.sync_restored = false);
    step(
        window,
        cx,
        move |db, me| devices::create_for_lan(db, me, &phrase),
        after,
    );
}

/// Take part in the local network, or stop doing it.
pub fn use_lan(on: bool, window: &mut Window, cx: &mut App) {
    let s = state(cx);
    let (Some(engine), places) = (s.engine.clone(), s.places.clone()) else {
        return;
    };
    step(
        window,
        cx,
        move |_, _| devices::use_lan(engine, places, on),
        |_, _, _| {},
    );
}

/// The relay of this computer or, without one, that of another device: usually all use the
/// same.
pub(crate) fn relay(cx: &App) -> Option<String> {
    let s = get(cx)?;
    devices::relay(s.engine.as_ref()?, &s.places)
}

/// Also look for the devices through the internet, or stop doing it. Without a new key, the
/// same relay goes on with the one it had.
pub(crate) fn use_internet(
    internet: Option<Internet>,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let s = state(cx);
    let (Some(engine), places) = (s.engine.clone(), s.places.clone()) else {
        return;
    };
    step(
        window,
        cx,
        move |_, _| devices::use_internet(engine, places, internet),
        after,
    );
}

/// Start a vault with the cards of this computer.
pub(crate) fn create(
    phrase: RecoveryPhrase,
    at: Where,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    if !check(&at, cx) {
        return;
    }
    LocalPreferences::change(cx, |c| c.sync_restored = false);
    step(
        window,
        cx,
        move |db, me| devices::create(db, me, at, &phrase),
        after,
    );
}

/// The card that greets a new user does not make a collection used.
pub(crate) fn welcome_cards(db: &Database, me: UserId) -> SyncResult<Vec<CardId>> {
    Ok(db
        .list_cards(me, &CardFilter::default())?
        .iter()
        .filter_map(|c| db.card(c.id).ok())
        .filter(|c| c.owner_id == me && crate::welcome::is_welcome(&c.content))
        .map(|c| c.id)
        .collect())
}

/// Bring the cards of a vault to this computer.
pub(crate) fn join(
    phrase: RecoveryPhrase,
    at: Where,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    if !check(&at, cx) {
        return;
    }
    LocalPreferences::change(cx, |c| c.sync_restored = false);
    step(
        window,
        cx,
        move |db, me| devices::join(db, me, at, &phrase, &welcome_cards(db, me)?),
        after,
    );
}

/// Give this computer the key again.
pub fn unlock(
    phrase: RecoveryPhrase,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let places = places(cx);
    step(
        window,
        cx,
        move |db, _| devices::unlock(db, &phrase, places),
        after,
    );
}

/// Use a folder or a server, instead of the one of its kind in use if there is one. It may be
/// the same one in another place, or with a new password.
pub(crate) fn change(
    at: Where,
    window: &mut Window,
    cx: &mut App,
    after: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    if !check(&at, cx) {
        return;
    }
    let s = state(cx);
    let (Some(engine), places) = (s.engine.clone(), s.places.clone()) else {
        return;
    };
    step(
        window,
        cx,
        move |_, _| devices::change(engine, places, at),
        after,
    );
}

/// Stop using the server. What is in it stays there.
pub fn forget_dav(window: &mut Window, cx: &mut App) {
    let s = state(cx);
    let (Some(engine), places) = (s.engine.clone(), s.places.clone()) else {
        return;
    };
    step(
        window,
        cx,
        move |_, _| devices::forget_dav(engine, places),
        |_, _, _| {},
    );
}

/// Stop syncing here. Cards stay, here and in the folder.
pub fn leave(window: &mut Window, cx: &mut App) {
    let engine = state(cx).engine.clone();
    LocalPreferences::change(cx, |c| c.sync_restored = false);
    step(
        window,
        cx,
        move |db, _| devices::leave(db, &Credentials, engine),
        |ok, window, cx| {
            // Versions not chosen are cards now.
            if let Some(ws) = Workspace::current(cx).filter(|_| ok) {
                ws.update(cx, |ws, cx| ws.reload(window, cx));
            }
            let s = state(cx);
            s.last_done = None;
            s.last_report = Report::default();
        },
    );
}

/// Go on after restoring a backup: with what the other devices have, or with the backup.
pub fn continue_restored(use_backup: bool, window: &mut Window, cx: &mut App) {
    let s = state(cx);
    let (Some(engine), places) = (s.engine.clone(), s.places.clone()) else {
        return;
    };
    step(
        window,
        cx,
        move |_, _| devices::continue_restored(engine, places, use_backup),
        |ok, _, cx| {
            if ok {
                LocalPreferences::change(cx, |c| c.sync_restored = false);
                state(cx).phase = Phase::On;
            }
        },
    );
}

/// Decide about the versions of a card, after saving it. `prepare` runs first, in the
/// background (e.g. making a card of an encrypted version).
pub fn resolve(
    card: CardId,
    resolution: Resolution,
    prepare: impl FnOnce(&Database) -> anyhow::Result<()> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(engine) = get(cx).and_then(|s| s.engine.clone()) else {
        return;
    };
    let saved = Workspace::current(cx).map_or_else(
        || Task::ready(Ok(())),
        |ws| ws.update(cx, |ws, cx| ws.flush_checked(cx)),
    );
    let db = AppState::db(cx);
    let task = cx.background_spawn(async move {
        saved.await?;
        prepare(&db)?;
        engine
            .resolve(&card.to_string(), resolution)
            .map_err(|e| anyhow::anyhow!(describe(&e)))?;
        anyhow::Ok(conflicts_of(&engine).map_err(|e| anyhow::anyhow!(describe(&e)))?)
    });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| match result {
                Ok(conflicts) => {
                    state(cx).conflicts = Rc::new(conflicts);
                    if let Some(ws) = Workspace::current(cx) {
                        ws.update(cx, |ws, cx| ws.data_changed(window, cx));
                    }
                    cx.refresh_windows();
                }
                Err(e) => window.push_notification(Notification::error(e.to_string()), cx),
            });
        })
        .detach();
}

/// A save may have set a version aside: show it without waiting for the next round.
pub fn saved(window: &mut Window, cx: &mut App) {
    let Some(engine) = get(cx).and_then(|s| s.engine.clone()) else {
        return;
    };
    let task = cx.background_spawn(async move { conflicts_of(&engine) });
    window
        .spawn(cx, async move |cx| {
            if let Ok(conflicts) = task.await {
                let _ = cx.update(|_, cx| {
                    state(cx).conflicts = Rc::new(conflicts);
                    cx.refresh_windows();
                });
            }
        })
        .detach();
}
