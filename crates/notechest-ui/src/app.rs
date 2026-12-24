//! The root view: chooses between the wizard, sign-in and the workspace.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Theme, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseDownEvent, ParentElement as _, Render, ScrollEvent, Styled as _,
    Subscription, Task, Window, canvas, div, px,
};
use notechest_core::{AuthMode, User};
use notechest_editor::touch::{self, Fit as _, FitMenu as _};
use notechest_i18n::{t, t_args};

use crate::keymap::*;
use crate::login::{LoginEvent, LoginView};
use crate::state::{AppState, Session};
use crate::wizard::{Wizard, WizardEvent};
use crate::workspace::{Workspace, WorkspaceEvent};

enum Screen {
    /// Before the first screen is known (e.g. while the account loads).
    Loading,
    Wizard(Entity<Wizard>),
    Login(Entity<LoginView>),
    Workspace(Entity<Workspace>),
}

pub struct NoteChestApp {
    screen: Screen,
    /// Last keystroke, click or scroll anywhere in the window (dialogs included).
    last_activity: Rc<Cell<Instant>>,
    /// When a phone went to the background.
    left: Option<SystemTime>,
    _idle_task: Option<Task<()>>,
    _subs: Vec<Subscription>,
    _screen_sub: Option<Subscription>,
    /// A quit is waiting for the open card to be written.
    quitting: bool,
    /// The synced-folder warning was shown this session.
    sync_warned: bool,
}

/// The language of the app changed: texts kept by fields have to be asked for again.
pub(crate) struct LanguageChanged;

impl gpui_kit::Global for LanguageChanged {}

/// Show the app in the language of a user, now and on the next start.
pub(crate) fn use_language(language: &str, cx: &mut App) {
    notechest_i18n::set_locale(&notechest_i18n::resolve(language));
    cx.set_global(LanguageChanged);
    if crate::local_config::LocalPreferences::snapshot(cx).language != language {
        let language = language.to_owned();
        crate::local_config::LocalPreferences::change(cx, |s| s.language = language);
    }
}

impl NoteChestApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Closing the window (X, Alt+F4, the taskbar) goes through `request_quit`: once
        // the window is gone this view, its pending autosave and the quit hook below
        // are dropped, so the open card must be written before the window closes.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.request_quit(window, cx))
                .is_err()
        });
        // Any keystroke counts as activity for the auto-lock timer.
        let subs = vec![
            cx.observe_window_bounds(window, |_, window, cx| {
                if !window.is_visible() || window.is_fullscreen() {
                    return;
                }
                // While maximized these are the bounds the window returns to.
                let normal = window.window_bounds().get_bounds();
                let maximized = window.is_maximized();
                crate::local_config::LocalPreferences::change(cx, |s| {
                    s.window.maximized = maximized;
                    if normal.size.width >= px(100.) && normal.size.height >= px(100.) {
                        s.window.width = normal.size.width.into();
                        s.window.height = normal.size.height.into();
                        s.window.x = Some(normal.origin.x.into());
                        s.window.y = Some(normal.origin.y.into());
                    }
                });
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                // On a phone, another app is in front and this one may be ended at any time.
                let front = window.is_window_active();
                if crate::host::get().is_some() {
                    this.away(!front, cx);
                    if !front && let Screen::Workspace(ws) = &this.screen {
                        ws.update(cx, |ws, cx| ws.flush(cx)).detach();
                    }
                    crate::sync::in_front(front, window, cx);
                }
            }),
            cx.observe_keystrokes(|this, _, _, _| this.last_activity.set(Instant::now())),
            // What had the focus is gone (a closed menu or dialog, the wizard): shortcuts
            // and the "new card" button would do nothing until something is clicked.
            cx.on_focus_lost(window, |this, window, cx| {
                if let Screen::Workspace(ws) = &this.screen
                    && !window.has_active_dialog(cx)
                {
                    ws.focus_handle(cx).focus(window, cx);
                }
            }),
            // Every quit path (menu, Ctrl+Q, the updater's restart) saves the open card
            // and waits (within the toolkit's shutdown timeout) for the write.
            cx.on_app_quit(|this, cx| {
                let saved = match &this.screen {
                    Screen::Workspace(ws) => ws.update(cx, |ws, cx| ws.flush(cx)),
                    _ => Task::ready(()),
                };
                let cleaned = cx.background_spawn(async {
                    crate::export::remove_session_attachments();
                });
                let prefs = cx.global::<crate::local_config::LocalPreferences>().clone();
                let config = cx.background_spawn(async move {
                    if let Err(e) = prefs.persist() {
                        tracing::error!("save window state: {e}");
                    }
                });
                async move {
                    saved.await;
                    cleaned.await;
                    config.await;
                }
            }),
        ];
        let mut app = Self {
            screen: Screen::Loading,
            last_activity: Rc::new(Cell::new(Instant::now())),
            left: None,
            _idle_task: None,
            _subs: subs,
            _screen_sub: None,
            quitting: false,
            sync_warned: false,
        };
        app.route(window, cx);
        app.start_idle_timer(cx);
        app
    }

    /// Decide the screen from the current state.
    fn route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = AppState::get(cx);
        let db_exists = state.db.is_some();
        if !db_exists || !state.app.initialized {
            let wizard = cx.new(|cx| Wizard::new(!db_exists, window, cx));
            self._screen_sub = Some(cx.subscribe_in(
                &wizard,
                window,
                |this, _, ev: &WizardEvent, window, cx| match ev {
                    WizardEvent::Finished(session) => {
                        this.sign_in(Session::clone(session), window, cx)
                    }
                    WizardEvent::UseExisting => this.route(window, cx),
                },
            ));
            self.screen = Screen::Wizard(wizard);
            return;
        }
        match state.app.auth_mode {
            AuthMode::NoPassword => {
                let db = AppState::db(cx);
                let task = cx.background_spawn(async move {
                    let user = db.list_users().ok().and_then(|u| u.into_iter().next())?;
                    let settings = db.user_settings(user.id).unwrap_or_default();
                    Some(Session { user, settings })
                });
                cx.spawn_in(window, async move |this, cx| {
                    let session = task.await;
                    let _ = this.update_in(cx, |this, window, cx| match session {
                        Some(session) => this.sign_in(session, window, cx),
                        None => {
                            // Database without users: run the wizard again.
                            AppState::get_mut(cx).app.initialized = false;
                            this.route(window, cx);
                        }
                    });
                })
                .detach();
            }
            _ => self.show_login(None, window, cx),
        }
    }

    /// Leaving the workspace (lock, sign-out): close what it opened over the window,
    /// so no dialog (settings, history, share…) stays usable behind the sign-in.
    fn leave_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.screen, Screen::Workspace(_)) {
            return;
        }
        Workspace::set_current(None, cx);
        window.close_all_dialogs(cx);
        if window.has_active_sheet(cx) {
            window.close_sheet(cx);
        }
        // Decrypted attachments opened during the session.
        cx.background_spawn(async {
            crate::export::remove_session_attachments();
        })
        .detach();
    }

    fn show_login(&mut self, locked: Option<User>, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_workspace(window, cx);
        let login = cx.new(|cx| LoginView::new(locked, window, cx));
        self._screen_sub = Some(cx.subscribe_in(
            &login,
            window,
            |this, _, ev: &LoginEvent, window, cx| match ev {
                LoginEvent::SignedIn(session) => this.sign_in(session.clone(), window, cx),
            },
        ));
        self.screen = Screen::Login(login);
        cx.notify();
    }

    fn sign_in(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        crate::themes::apply(&session.settings.theme, cx);
        use_language(&session.settings.language, cx);
        AppState::get_mut(cx).session = Some(session);
        // The MCP server is installation-wide; start it once the database is open.
        crate::mcp_host::McpServer::sync(cx);
        crate::ai_settings::load_keys(cx);
        crate::biometric::look(cx).detach();
        crate::updater::cleanup(cx);
        let ws = cx.new(|cx| Workspace::new(window, cx));
        self._screen_sub = Some(cx.subscribe_in(
            &ws,
            window,
            |this, ws, ev: &WorkspaceEvent, window, cx| match ev {
                WorkspaceEvent::Lock => {
                    ws.update(cx, |ws, cx| ws.flush(cx)).detach();
                    let user = AppState::session(cx).map(|s| s.user.clone());
                    this.show_login(user, window, cx);
                }
                WorkspaceEvent::SignOut => {
                    ws.update(cx, |ws, cx| ws.flush(cx)).detach();
                    AppState::get_mut(cx).session = None;
                    this.show_login(None, window, cx);
                }
            },
        ));
        let focus = ws.focus_handle(cx);
        focus.focus(window, cx);
        // The button of the wizard that led here keeps the focus until it is gone.
        window.on_next_frame(move |window, cx| {
            if !window.has_active_dialog(cx) {
                focus.focus(window, cx);
            }
        });
        Workspace::set_current(Some(&ws), cx);
        self.screen = Screen::Workspace(ws);
        crate::data_operations::start_scheduler(window, cx);
        crate::sync::start(window, cx);
        if !self.sync_warned
            && let Some(service) = AppState::get(cx).paths.sync_service()
        {
            self.sync_warned = true;
            window.push_notification(
                Notification::warning(t_args("app.synced_folder", &[("service", service)])),
                cx,
            );
        }
        self.last_activity.set(Instant::now());
        // `sign_in` also runs after every auto-lock unlock; check once per process.
        static UPDATE_CHECKED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        if !UPDATE_CHECKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::updater::check_on_startup(window, cx);
        }
        crate::telemetry::on_sign_in(window, cx);
        cx.notify();
    }

    fn start_idle_timer(&mut self, cx: &mut Context<Self>) {
        self._idle_task = Some(cx.spawn_in_window_free(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let ok = this.update(cx, |this, cx| this.check_idle(cx)).is_ok();
                if !ok {
                    break;
                }
            }
        }));
    }

    /// A phone went to the background, or came back: the time there counts for the
    /// auto-lock, though the timer may have been frozen.
    fn away(&mut self, away: bool, cx: &mut Context<Self>) {
        if away {
            self.left = Some(SystemTime::now());
            return;
        }
        // If the clock was set back, nobody knows how long it was.
        let gone = self
            .left
            .take()
            .map(|at| at.elapsed().unwrap_or(Duration::MAX));
        if gone.is_some_and(|gone| self.is_too_long(gone, cx)) {
            self.lock(cx);
        }
        if let Screen::Login(login) = &self.screen {
            login.update(cx, |login, cx| login.offer(cx));
        }
    }

    /// Whether the session has to be locked after `idle` without anybody.
    fn is_too_long(&self, idle: Duration, cx: &App) -> bool {
        let state = AppState::get(cx);
        let secs = state
            .session
            .as_ref()
            .map_or(0, |s| s.settings.auto_lock_secs);
        state.app.auth_mode != AuthMode::NoPassword
            && secs > 0
            && idle >= Duration::from_secs(u64::from(secs))
    }

    fn lock(&self, cx: &mut Context<Self>) {
        if let Screen::Workspace(ws) = &self.screen {
            ws.update(cx, |ws, cx| ws.dispatch_lock(cx));
        }
    }

    fn check_idle(&mut self, cx: &mut Context<Self>) {
        if self.is_too_long(self.last_activity.get().elapsed(), cx) {
            self.lock(cx);
        }
    }

    // ---------------------------------------------------------------------
    // Global actions
    // ---------------------------------------------------------------------

    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Workspace(_)) {
            crate::settings::open(window, cx);
        }
    }

    /// Nothing inside took it: on a phone, leave the app.
    fn back(&mut self, _: &Back, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = crate::host::get() {
            (host.leave)(cx);
        }
    }

    fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        self.request_quit(window, cx);
    }

    /// Write the open card, then quit. If the write fails, ask before quitting so
    /// edits are never dropped silently. Every user-initiated quit and window close
    /// comes here; the `on_app_quit` hook stays as a last resort for other paths.
    fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::data_operations::busy() || self.quitting {
            return;
        }
        let Screen::Workspace(ws) = &self.screen else {
            cx.quit();
            return;
        };
        self.quitting = true;
        let saved = ws.update(cx, |ws, cx| ws.flush_checked(cx));
        cx.spawn_in(window, async move |this, cx| {
            let result = saved.await;
            if result.is_ok()
                && let Ok(sent) = this.update_in(cx, |_, _, cx| crate::sync::before_quit(cx))
            {
                sent.await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.quitting = false;
                match result {
                    Ok(()) => cx.quit(),
                    Err(e) => {
                        tracing::error!("save before quitting: {e:#}");
                        crate::dialogs::confirm(
                            t("app.unsaved_quit.title"),
                            t_args("app.unsaved_quit.body", &[("error", &format!("{e:#}"))]),
                            t("app.unsaved_quit.quit"),
                            window,
                            cx,
                            |_, cx| cx.quit(),
                        );
                    }
                }
            });
        })
        .detach();
    }

    fn command_palette(&mut self, _: &CommandPalette, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Workspace(_)) {
            let workspace = match &self.screen {
                Screen::Workspace(ws) => ws.update(cx, |ws, cx| {
                    ws.close_drawer(cx);
                    ws.focus_handle(cx)
                }),
                _ => return,
            };
            crate::palette::open(workspace, window, cx);
        }
    }

    fn open_keymap(&mut self, _: &OpenKeymap, window: &mut Window, cx: &mut Context<Self>) {
        let paths = AppState::get(cx).paths.clone();
        let template = crate::keymap::keymap_template(cx);
        let task = cx.background_spawn(async move {
            let path = crate::keymap::ensure_keymap_file(&paths, &template)?;
            open::that_detached(&path)
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(e) = task.await {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(notechest_i18n::t_args(
                            "app.open_keymap_failed",
                            &[("error", &e.to_string())],
                        )),
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    fn open_data_folder(
        &mut self,
        _: &OpenDataFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Open the folder itself: selecting the database in it (`reveal_path`) did
        // nothing on some systems.
        let root = AppState::get(cx).paths.root.clone();
        let task = cx.background_spawn(async move {
            std::fs::create_dir_all(&root).and_then(|()| open::that_detached(&root))
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(e) = task.await {
                let _ = cx.update(|window, cx| {
                    window.push_notification(Notification::error(e.to_string()), cx);
                });
            }
        })
        .detach();
    }

    fn backup_now(&mut self, _: &BackupNow, window: &mut Window, cx: &mut Context<Self>) {
        crate::data_operations::backup(window, cx, false);
    }

    fn check_updates(&mut self, _: &CheckForUpdates, window: &mut Window, cx: &mut Context<Self>) {
        crate::updater::check_now(window, cx);
    }

    fn about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::open_about(window, cx);
    }
}

impl Workspace {
    pub(crate) fn dispatch_lock(&mut self, cx: &mut Context<Self>) {
        drop(self.flush(cx));
        cx.emit(WorkspaceEvent::Lock);
    }
}

/// Save the open card, if any; the task finishes once the write landed (e.g. before
/// the updater starts the new version).
pub(crate) fn flush_all(cx: &mut App) -> Task<()> {
    match Workspace::current(cx) {
        Some(ws) => ws.update(cx, |ws, cx| ws.flush(cx)),
        None => Task::ready(()),
    }
}

trait SpawnExt {
    fn spawn_in_window_free<R: 'static>(
        &mut self,
        f: impl AsyncFnOnce(gpui_kit::WeakEntity<NoteChestApp>, &mut gpui_kit::AsyncApp) -> R + 'static,
    ) -> Task<R>;
}

impl SpawnExt for Context<'_, NoteChestApp> {
    fn spawn_in_window_free<R: 'static>(
        &mut self,
        f: impl AsyncFnOnce(gpui_kit::WeakEntity<NoteChestApp>, &mut gpui_kit::AsyncApp) -> R + 'static,
    ) -> Task<R> {
        self.spawn(f)
    }
}

impl Render for NoteChestApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        touch::set_window_size(window.viewport_size());
        // Notices as wide as a narrow window lets them, and no wider.
        let notice = px(382.).min(width - px(32.));
        if cx.theme().notification.width != notice {
            Theme::global_mut(cx).notification.width = notice;
        }
        // The bars of a phone and its keyboard are drawn over the window.
        let insets = window.insets().effective();
        let content = if crate::data_operations::busy() {
            div()
                .p(px(24.))
                .child(notechest_i18n::t("data_operations.busy"))
                .into_any_element()
        } else {
            match &self.screen {
                Screen::Loading => div().into_any_element(),
                Screen::Wizard(v) => v.clone().into_any_element(),
                Screen::Login(v) => v.clone().into_any_element(),
                Screen::Workspace(v) => v.clone().into_any_element(),
            }
        };
        let title_bar = (!touch::PHONE).then(|| self.render_title_bar(cx));
        let body = gpui_kit::component::v_flex()
            .key_context(crate::keymap::APP)
            .size_full()
            .pt(insets.top)
            .pr(insets.right)
            .pb(insets.bottom)
            .pl(insets.left)
            .children(title_bar)
            .child(div().flex_1().min_h_0().child(content));
        // Activity anywhere in the window, including dialogs and sheets drawn over
        // this view, keeps the auto-lock timer from firing. Window-level listeners
        // are registered again on every paint.
        let activity = self.last_activity.clone();
        let watcher = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let a = activity.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, _, _, _| a.set(Instant::now()));
                let a = activity.clone();
                window.on_mouse_event(move |_: &ScrollEvent, _, _, _| a.set(Instant::now()));
                let a = activity;
                window.on_key_event(move |_: &KeyDownEvent, _, _, _| a.set(Instant::now()));
            },
        )
        .absolute()
        .size_full();
        // The toolkit's Root already wraps the window in `window_border()` (Linux
        // client-side frame and shadow); a second one here drew a double frame.
        div()
            .id("notechest")
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .font_family(cx.theme().font_family.clone())
            .child(watcher)
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::command_palette))
            .on_action(cx.listener(Self::open_keymap))
            .on_action(cx.listener(Self::open_data_folder))
            .on_action(cx.listener(Self::backup_now))
            .on_action(cx.listener(Self::check_updates))
            .on_action(cx.listener(Self::about))
            .child(body)
    }
}

impl NoteChestApp {
    /// NoteChest's own title bar: app menu and title on the left, window controls
    /// (drawn by the toolkit on Windows and Linux) on the right.
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::button::{Button, ButtonVariants as _};
        use gpui_kit::component::h_flex;
        use gpui_kit::component::menu::DropdownMenu as _;

        let signed_in = matches!(self.screen, Screen::Workspace(_));
        let multi = AppState::get(cx).app.auth_mode != AuthMode::NoPassword;
        let user = AppState::session(cx)
            .filter(|_| signed_in && AppState::get(cx).app.auth_mode == AuthMode::MultiUser)
            .map(|s| s.user.display_name.clone());
        let title = match user {
            Some(u) => format!("NoteChest — {u}"),
            None => "NoteChest".to_owned(),
        };
        let menu = Button::new("app-menu")
            .ghost()
            .fit_tiny()
            .icon(gpui_kit::assets::IconName::Menu)
            .dropdown_menu(move |menu, _, _| {
                let mut menu = if signed_in {
                    menu.entry(notechest_i18n::t("card.new"), Box::new(NewCard))
                        .entry(
                            notechest_i18n::t("menu.command_palette"),
                            Box::new(CommandPalette),
                        )
                        .separator()
                        .entry(notechest_i18n::t("menu.settings"), Box::new(OpenSettings))
                        .entry(notechest_i18n::t("menu.keymap"), Box::new(OpenKeymap))
                        .separator()
                        .entry(notechest_i18n::t("menu.export_all"), Box::new(ExportAll))
                        .entry(notechest_i18n::t("menu.backup"), Box::new(BackupNow))
                        .entry(
                            notechest_i18n::t("menu.open_data_folder"),
                            Box::new(OpenDataFolder),
                        )
                        .separator()
                } else {
                    menu
                };
                menu = menu
                    .entry(
                        notechest_i18n::t("menu.check_updates"),
                        Box::new(CheckForUpdates),
                    )
                    .entry(notechest_i18n::t("menu.about"), Box::new(About));
                if signed_in && multi {
                    menu = menu
                        .separator()
                        .entry(notechest_i18n::t("menu.lock"), Box::new(LockApp))
                        .entry(notechest_i18n::t("menu.sign_out"), Box::new(SignOut));
                }
                menu.separator()
                    .entry(notechest_i18n::t("menu.quit"), Box::new(Quit))
            });
        // The toolkit's own close button (drawn on Linux) removes the window without
        // asking `on_window_should_close`, which would skip the final save.
        let this = cx.entity().downgrade();
        gpui_kit::component::TitleBar::new()
            .on_close_window(move |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.request_quit(window, cx));
            })
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(menu)
                    .child(gpui_kit::img("notechest/icon.png").size(px(16.)))
                    .child(
                        div()
                            .text_size(touch::text(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(title),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::Root;
    use gpui_kit::{TestAppContext, VisualTestContext, size};
    use notechest_core::{AppSettings, CardFilter, UserId};
    use notechest_db::Database;

    use super::*;
    use crate::local_config::{LocalConfig, LocalPreferences};
    use crate::paths::DataPaths;

    /// The app with an account and no cards, in a window `width` wide.
    fn open(
        width: f32,
        cx: &mut TestAppContext,
    ) -> (
        Entity<NoteChestApp>,
        UserId,
        tempfile::TempDir,
        &mut VisualTestContext,
    ) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("notechest.db"), None).unwrap();
        let me = db.create_user("me", "me", None, true).unwrap().id;
        let paths = DataPaths::on_phone(dir.path().to_owned());
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::themes::load_fonts(cx);
            crate::themes::init(&paths, cx);
            crate::themes::apply(crate::themes::DEFAULT_THEME, cx);
            crate::keymap::init(&paths, cx);
            cx.set_global(LocalPreferences {
                root: paths.root.clone(),
                config: std::sync::Arc::new(parking_lot::Mutex::new(LocalConfig {
                    daily_backup: false,
                    ..LocalConfig::default()
                })),
                writer: Default::default(),
                generation: Default::default(),
            });
            cx.set_global(AppState {
                paths,
                db: Some(db),
                app: AppSettings {
                    initialized: true,
                    ..AppSettings::default()
                },
                session: None,
            });
        });
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| NoteChestApp::new(window, cx));
            app = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(width), px(800.)));
        settle(cx);
        (app.unwrap(), me, dir, cx)
    }

    /// Let the background work end: it uses real threads for the database.
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..5 {
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
        }
        cx.run_until_parked();
    }

    fn workspace(app: &Entity<NoteChestApp>, cx: &mut VisualTestContext) -> Entity<Workspace> {
        app.read_with(cx, |app, _| match &app.screen {
            Screen::Workspace(ws) => ws.clone(),
            _ => panic!("not signed in"),
        })
    }

    // One test for both widths: `touch::compact` is one value for the whole process, as the
    // app has one window.
    #[gpui_kit::test]
    fn a_narrow_window_goes_back_one_step_at_a_time(cx: &mut TestAppContext) {
        let (app, me, _dir, cx) = open(400., cx);
        let ws = workspace(&app, cx);
        let screen = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.shown(cx));
        assert_eq!(screen(cx), "list");

        cx.dispatch_action(NewCard);
        settle(cx);
        assert_eq!(screen(cx), "card");
        cx.simulate_input("Groceries");
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert_eq!(screen(cx), "list");
        let db = cx.update(|_, cx| AppState::db(cx));
        let titles: Vec<_> = db
            .list_cards(me, &CardFilter::default())
            .unwrap()
            .into_iter()
            .map(|c| c.title)
            .collect();
        assert_eq!(titles, ["Groceries"]);

        cx.dispatch_action(OpenSettings);
        settle(cx);
        assert_eq!(screen(cx), "settings");
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert_eq!(screen(cx), "list");

        // With room, Settings is a dialog over the cards.
        cx.simulate_resize(size(px(1200.), px(800.)));
        settle(cx);
        cx.dispatch_action(OpenSettings);
        settle(cx);
        assert_eq!(screen(cx), "list");
        cx.update(|window, cx| assert!(window.has_active_dialog(cx)));

        // Made narrow with the dialog open, that dialog becomes the screen.
        cx.simulate_resize(size(px(400.), px(800.)));
        settle(cx);
        assert_eq!(screen(cx), "settings");
        cx.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }
}
