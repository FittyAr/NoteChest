//! First-run wizard: a new collection (storage location, sign-in mode, card
//! protection and theme) or one the user already has (see [`crate::existing_db`]).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, img, px,
};
use notechest_core::{AppSettings, AuthMode, LockMode, NewCard, UserSettings};
use notechest_db::Database;
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::{t, t_args};

use crate::existing_db::{Found, UseMode};

use crate::lock_picker::{PROTECTIONS, lock_choices, lock_description, lock_label};
use crate::paths::DataPaths;
use crate::reveal::centered;
use crate::state::{AppState, Session};
use crate::widgets::{error, field, hint, share, side_by_side};

pub enum WizardEvent {
    Finished(Box<Session>),
    /// The chosen location already holds a set-up database (now in [`AppState`]):
    /// sign in to it instead of creating another account.
    UseExisting,
}

/// What the storage step shows; found on the background executor (it touches the
/// file system) when the wizard opens.
struct StorageInfo {
    portable_available: bool,
    standard_path: String,
}

/// Where the wizard puts the database, decided in the background in [`Wizard::finish`].
enum Location {
    Created(
        DataPaths,
        Database,
        AppSettings,
        Box<Session>,
        crate::local_config::LocalConfig,
    ),
    Existing(
        DataPaths,
        Database,
        AppSettings,
        crate::local_config::LocalConfig,
    ),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Welcome,
    /// A new collection, or one the user already has.
    Start,
    /// Choose the existing collection and how to use it.
    Existing,
    Storage,
    Security,
    Protection,
    Appearance,
    Finish,
}

pub struct Wizard {
    /// No collection exists yet: offer to start from one the user already has.
    ask_start: bool,
    /// Ask where to keep the data (see [`DataPaths::storage_preselected`]).
    ask_storage: bool,
    step: usize,
    /// "I already have a NoteChest database" was chosen.
    existing: bool,
    /// The validated collection chosen in the [`Step::Existing`] step.
    found: Option<Found>,
    use_mode: UseMode,
    /// The collection can be kept where it is: only a standard installation follows
    /// the moved-folder pointer (portable mode and `--data-dir` take precedence).
    keep_available: bool,
    /// The chosen file is being checked (in the background).
    checking: bool,
    _pick_task: Option<gpui_kit::Task<()>>,
    portable: bool,
    auth: AuthMode,
    allow_registration: bool,
    lock_modes: Vec<LockMode>,
    default_lock: LockMode,
    theme: SharedString,
    /// Interface language, preselected from the system and changeable on the first
    /// screen; saved as the new account's language.
    language: String,
    username: Entity<InputState>,
    display_name: Entity<InputState>,
    password: Entity<InputState>,
    confirm: Entity<InputState>,
    error: Option<SharedString>,
    scroll: gpui_kit::ScrollHandle,
    busy: bool,
    storage: Option<StorageInfo>,
    _storage_task: Option<gpui_kit::Task<()>>,
}

impl EventEmitter<WizardEvent> for Wizard {}

impl Wizard {
    fn switch_preferences(
        paths: &DataPaths,
        mut config: crate::local_config::LocalConfig,
        cx: &mut Context<Self>,
    ) {
        use crate::local_config::LocalPreferences;
        if cx.global::<LocalPreferences>().root == paths.root {
            return;
        }
        config.window = LocalPreferences::snapshot(cx).window;
        cx.set_global(LocalPreferences {
            root: paths.root.clone(),
            config: std::sync::Arc::new(parking_lot::Mutex::new(config)),
            writer: Default::default(),
            generation: Default::default(),
        });
        LocalPreferences::change(cx, |_| {});
    }

    /// `no_database` is false when a database already exists (set up again because it
    /// has no accounts): then neither the storage nor an existing collection is asked.
    pub fn new(no_database: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ask_storage = no_database && !DataPaths::storage_preselected();
        let input =
            |placeholder: String, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .masked(masked)
                })
            };
        let current_user = whoami_name();
        let storage_task = ask_storage.then(|| {
            let task = cx.background_spawn(async {
                StorageInfo {
                    portable_available: DataPaths::portable_available(),
                    standard_path: DataPaths::standard().root.display().to_string(),
                }
            });
            cx.spawn(async move |this, cx| {
                let info = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.storage = Some(info);
                    cx.notify();
                });
            })
        });
        let paths = &AppState::get(cx).paths;
        let keep_available = paths.origin == crate::paths::DataOrigin::Standard;
        Self {
            ask_start: no_database,
            ask_storage,
            step: 0,
            existing: false,
            found: None,
            use_mode: UseMode::Copy,
            keep_available,
            checking: false,
            _pick_task: None,
            portable: paths.portable,
            auth: AuthMode::NoPassword,
            allow_registration: false,
            lock_modes: LockMode::ALL[1..].to_vec(),
            default_lock: LockMode::None,
            theme: crate::themes::DEFAULT_THEME.into(),
            language: notechest_i18n::SYSTEM_LANGUAGE.into(),
            username: {
                let s = input(t("wizard.security.username"), false, window, cx);
                s.update(cx, |s, cx| s.set_value(current_user.clone(), window, cx));
                s
            },
            display_name: {
                let s = input(t("wizard.security.display_name"), false, window, cx);
                s.update(cx, |s, cx| s.set_value(current_user, window, cx));
                s
            },
            password: input(t("wizard.security.password"), true, window, cx),
            confirm: input(t("wizard.security.confirm"), true, window, cx),
            error: None,
            scroll: gpui_kit::ScrollHandle::new(),
            busy: false,
            storage: None,
            _storage_task: storage_task,
        }
    }

    /// Switch the interface language while the wizard runs. Placeholders are set when
    /// an input is created, so the inputs are rebuilt (keeping what was typed).
    fn set_language(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        self.language = code;
        notechest_i18n::set_locale(&notechest_i18n::resolve(&self.language));
        let rebuild = |old: &Entity<InputState>,
                       key: &str,
                       masked: bool,
                       window: &mut Window,
                       cx: &mut Context<Self>| {
            let value = old.read(cx).value().to_string();
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(t(key))
                    .masked(masked)
            });
            input.update(cx, |s, cx| s.set_value(value, window, cx));
            input
        };
        self.username = rebuild(
            &self.username,
            "wizard.security.username",
            false,
            window,
            cx,
        );
        self.display_name = rebuild(
            &self.display_name,
            "wizard.security.display_name",
            false,
            window,
            cx,
        );
        self.password = rebuild(&self.password, "wizard.security.password", true, window, cx);
        self.confirm = rebuild(&self.confirm, "wizard.security.confirm", true, window, cx);
        self.error = None;
        cx.notify();
        window.refresh();
    }

    /// The steps for the choices made so far. Choices only change steps after the
    /// one where they are made, so the current index stays valid.
    fn steps(&self) -> Vec<Step> {
        wizard_steps(
            self.ask_start,
            self.ask_storage,
            self.existing,
            self.use_mode,
        )
    }

    fn current(&self) -> Step {
        let steps = self.steps();
        steps[self.step.min(steps.len() - 1)]
    }

    fn validate(&mut self, cx: &mut Context<Self>) -> bool {
        self.error = None;
        if self.current() == Step::Existing && self.found.is_none() {
            if !self.checking {
                self.error = Some(t("wizard.existing.error.none").into());
            }
            return false;
        }
        if self.current() == Step::Security {
            let pw = self.password.read(cx).value().to_string();
            let confirm = self.confirm.read(cx).value().to_string();
            let user = self.username.read(cx).value().trim().to_string();
            let needs_pw = self.auth != AuthMode::NoPassword;
            if self.auth == AuthMode::MultiUser && user.is_empty() {
                self.error = Some(t("wizard.error.username").into());
            } else if needs_pw && pw.chars().count() < 4 {
                self.error = Some(t("wizard.error.password_short").into());
            } else if (needs_pw || !pw.is_empty()) && pw != confirm {
                self.error = Some(t("wizard.error.password_mismatch").into());
            } else if !pw.is_empty() && pw.chars().count() < 4 {
                self.error = Some(t("wizard.error.password_short").into());
            }
        }
        self.error.is_none()
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.validate(cx) {
            cx.notify();
            return;
        }
        if self.step + 1 < self.steps().len() {
            self.step += 1;
        } else if self.existing {
            self.finish_existing(cx);
        } else {
            self.finish(window, cx);
        }
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.step = self.step.saturating_sub(1);
        cx.notify();
    }

    fn finish(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let current = AppState::get(cx).paths.clone();
        let (want_portable, asked) = (self.portable, self.steps().contains(&Step::Storage));
        let app = AppSettings {
            initialized: true,
            auth_mode: self.auth,
            enabled_lock_modes: self.lock_modes.clone(),
            allow_registration: self.allow_registration && self.auth == AuthMode::MultiUser,
            ..AppSettings::default()
        };
        let password = self.password.read(cx).value().to_string();
        let mut username = self.username.read(cx).value().trim().to_string();
        let mut display = self.display_name.read(cx).value().trim().to_string();
        if username.is_empty() {
            username = whoami_name();
        }
        if display.is_empty() {
            display = username.clone();
        }
        let auth = self.auth;
        let mut settings = UserSettings {
            theme: self.theme.to_string(),
            default_lock_mode: self.default_lock,
            language: self.language.clone(),
            ..UserSettings::default()
        };
        let dictionary = crate::dictionaries::for_locale(&notechest_i18n::locale());
        let dictionary_dirs = crate::spell::search_dirs(cx);
        let existing_db = AppState::get(cx).db.clone();
        let task = cx.background_spawn(async move {
            let (paths, db) = match existing_db {
                Some(db) => (current, db),
                None => {
                    let paths = chosen_paths(current, asked, want_portable)?;
                    let existed = paths.has_database();
                    let db = Database::open(&paths.db(), Some(&paths.backups()))?;
                    if existed {
                        // e.g. started portable, chose Standard, and NoteChest was
                        // already set up there: use it, never add a second account.
                        let app = db.app_settings()?;
                        if app.initialized {
                            let config = crate::local_config::LocalConfig::load(&paths.root);
                            return anyhow::Ok(Location::Existing(paths, db, app, config));
                        }
                    }
                    (paths, db)
                }
            };
            // Spell-check in the chosen language when its dictionary is installed
            // (English and Spanish ship with the app).
            if let Some(code) = dictionary
                && crate::spell::languages_in(&dictionary_dirs)
                    .iter()
                    .any(|l| l == code)
            {
                settings.spellcheck_language = code.to_owned();
            }
            let settings = settings;
            let hash = if password.is_empty() {
                None
            } else {
                Some(notechest_crypto::hash_password(&password)?)
            };
            let account_hash = if auth == AuthMode::NoPassword {
                None
            } else {
                hash.clone()
            };
            let mut user = db.create_user(&username, &display, account_hash.as_deref(), true)?;
            if auth == AuthMode::NoPassword && hash.is_some() {
                db.set_lock_hash(user.id, hash.as_deref())?;
                user = db.user(user.id)?;
            }
            // A key pair now, so cards can be shared with this user right away.
            if !password.is_empty()
                && let Some(updated) = crate::locks::ensure_keys(&db, &user, &password)?
            {
                user = updated;
            }
            db.save_user_settings(user.id, &settings)?;
            db.save_app_settings(&app)?;
            let welcome = crate::welcome::welcome_document();
            db.create_card(
                &notechest_core::Actor::user(user.id),
                NewCard {
                    title: notechest_i18n::t_raw("welcome.title"),
                    plain_text: notechest_doc::to_plain_text(&welcome),
                    content: welcome.to_json(),
                    lock_mode: LockMode::None,
                },
            )?;
            let config = crate::local_config::LocalConfig::load(&paths.root);
            anyhow::Ok(Location::Created(
                paths,
                db,
                app,
                Box::new(Session { user, settings }),
                config,
            ))
        });
        self.complete(task, cx);
    }

    /// Use the collection chosen in the [`Step::Existing`] step, then sign in to it.
    fn finish_existing(&mut self, cx: &mut Context<Self>) {
        let Some(found) = self.found.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        let current = AppState::get(cx).paths.clone();
        let (want_portable, asked) = (self.portable, self.steps().contains(&Step::Storage));
        let mode = if self.keep_available {
            self.use_mode
        } else {
            UseMode::Copy
        };
        let task = cx.background_spawn(async move {
            let (paths, db, app) = match (mode, found.folder) {
                (UseMode::Keep, Some(folder)) => {
                    let (paths, db, app) = crate::existing_db::open_in_place(&folder)?;
                    // Only once it opened: a pointer to a folder without a usable
                    // collection would stop the next start with an error.
                    DataPaths::set_location(&paths.root)?;
                    tracing::info!(path = %paths.root.display(), "using an existing collection where it is");
                    (paths, db, app)
                }
                _ => {
                    let paths = chosen_paths(current, asked, want_portable)?;
                    let (db, app) = crate::existing_db::copy_into(&found.file, &paths)?;
                    tracing::info!(path = %paths.root.display(), "copied an existing collection");
                    (paths, db, app)
                }
            };
            let config = crate::local_config::LocalConfig::load(&paths.root);
            anyhow::Ok(Location::Existing(paths, db, app, config))
        });
        self.complete(task, cx);
    }

    /// Ask for the existing collection: a database file, or a data folder.
    fn pick_existing(&mut self, folder: bool, cx: &mut Context<Self>) {
        if self.checking || self.busy {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(
                t(if folder {
                    "wizard.existing.prompt_folder"
                } else {
                    "wizard.existing.prompt_file"
                })
                .into(),
            ),
        });
        self._pick_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(picked) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.checking = true;
                this.error = None;
                cx.notify();
            });
            let result = cx
                .background_spawn(async move { crate::existing_db::locate(&picked) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match result {
                    Ok(found) => {
                        if found.folder.is_none() {
                            this.use_mode = UseMode::Copy;
                        }
                        this.found = Some(found);
                    }
                    Err(rejected) => {
                        tracing::warn!("existing collection rejected: {rejected:?}");
                        this.found = None;
                        this.error = Some(rejected.message().into());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Apply the result of [`Self::finish`] or [`Self::finish_existing`].
    fn complete(&mut self, task: gpui_kit::Task<anyhow::Result<Location>>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Location::Existing(paths, db, app, config)) => {
                        Self::switch_preferences(&paths, config, cx);
                        let state = AppState::get_mut(cx);
                        state.paths = paths;
                        state.db = Some(db);
                        state.app = app;
                        cx.emit(WizardEvent::UseExisting);
                    }
                    Ok(Location::Created(paths, db, app, session, config)) => {
                        Self::switch_preferences(&paths, config, cx);
                        let state = AppState::get_mut(cx);
                        state.paths = paths;
                        state.db = Some(db);
                        state.app = app;
                        cx.emit(WizardEvent::Finished(session));
                    }
                    Err(e) => {
                        tracing::error!("wizard: {e:#}");
                        this.error = Some(format!("{e}").into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn option_card(
        id: &'static str,
        title: String,
        desc: String,
        selected: bool,
        cx: &Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let th = cx.theme();
        div()
            .id(id)
            .p(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(if selected { th.primary } else { th.border })
            .when(selected, |d| d.bg(th.primary.opacity(0.08)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                on_click(this, cx);
                cx.notify();
            }))
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(touch::text(13.))
                    .text_color(th.muted_foreground)
                    .child(desc),
            )
    }

    fn render_step(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let _ = window;
        match self.current() {
            Step::Welcome => self.render_welcome(cx),
            Step::Start => self.render_start(cx),
            Step::Existing => self.render_existing(cx),
            Step::Storage => self.render_storage(cx),
            Step::Security => self.render_security(cx),
            Step::Protection => self.render_protection(cx),
            Step::Appearance => self.render_appearance(cx),
            Step::Finish => self.render_finish(cx),
        }
    }

    fn render_welcome(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        v_flex()
            .gap(px(16.))
            .items_center()
            .child(img("notechest/logo.png").size(px(128.)))
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .child(t("wizard.welcome.title")),
            )
            .child(
                div()
                    .text_center()
                    .max_w(px(440.))
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::widgets::paragraph(t("wizard.welcome.body"))),
            )
            .child(self.render_language_picker(cx))
            .into_any_element()
    }

    /// Language menu on the first screen, so the rest of the setup is in the user's
    /// language. Names are shown in their own language.
    fn render_language_picker(&self, cx: &Context<Self>) -> impl IntoElement {
        use gpui_kit::component::menu::DropdownMenu as _;
        let current = self.language.clone();
        let view = cx.entity().downgrade();
        h_flex()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(t("wizard.welcome.language")),
            )
            .child(
                Button::new("wizard-language")
                    .fit_from(Size::Medium)
                    .outline()
                    .label(crate::settings::language_label(&current))
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        for code in crate::settings::languages() {
                            let view = view.clone();
                            let name = crate::settings::language_label(&code);
                            let checked = code == current;
                            menu = menu.item(touch::item(name).checked(checked).on_click(
                                move |_, window, cx| {
                                    let code = code.clone();
                                    let _ = view
                                        .update(cx, |this, cx| this.set_language(code, window, cx));
                                },
                            ));
                        }
                        menu
                    }),
            )
    }

    fn render_start(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        v_flex()
            .gap(px(10.))
            .child(Self::option_card(
                "start-new",
                t("wizard.start.new"),
                t("wizard.start.new_desc"),
                !self.existing,
                cx,
                |this, _| this.existing = false,
            ))
            .child(Self::option_card(
                "start-existing",
                t("wizard.start.existing"),
                t("wizard.start.existing_desc"),
                self.existing,
                cx,
                |this, _| this.existing = true,
            ))
            .into_any_element()
    }

    fn render_existing(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let th = cx.theme();
        let pickers = h_flex()
            .gap(px(8.))
            .child(
                Button::new("existing-file")
                    .fit_from(Size::Medium)
                    .outline()
                    .label(t("wizard.existing.choose_file"))
                    .loading(self.checking)
                    .disabled(self.checking || self.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.pick_existing(false, cx))),
            )
            .when(!touch::PHONE, |d| {
                d.child(
                    Button::new("existing-folder")
                        .outline()
                        .label(t("wizard.existing.choose_folder"))
                        .disabled(self.checking || self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_existing(true, cx))),
                )
            });
        let mut col = v_flex()
            .gap(px(10.))
            .child(hint(t("wizard.existing.intro"), cx))
            .child(pickers);
        let Some(found) = &self.found else {
            return col.into_any_element();
        };
        col = col.child(
            v_flex()
                .p(px(10.))
                .rounded(px(8.))
                .bg(th.muted)
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(t_args(
                            "wizard.existing.found",
                            &[("count", &found.info.cards.to_string())],
                        )),
                )
                .child(
                    div()
                        .text_size(touch::text(13.))
                        .text_color(th.muted_foreground)
                        .child(found.file.display().to_string()),
                ),
        );
        let can_keep = self.keep_available && found.folder.is_some();
        col = col.child(Self::option_card(
            "existing-copy",
            t("wizard.existing.copy"),
            t("wizard.existing.copy_desc"),
            !can_keep || self.use_mode == UseMode::Copy,
            cx,
            |this, _| this.use_mode = UseMode::Copy,
        ));
        if can_keep {
            col = col.child(Self::option_card(
                "existing-keep",
                t("wizard.existing.keep"),
                t("wizard.existing.keep_desc"),
                self.use_mode == UseMode::Keep,
                cx,
                |this, _| this.use_mode = UseMode::Keep,
            ));
        } else if touch::PHONE {
            // The file came from another app: only a copy can be used.
        } else if !self.keep_available {
            col = col.child(hint(t("wizard.existing.keep_unavailable"), cx));
        } else {
            col = col.child(hint(t("wizard.existing.keep_needs_folder"), cx));
        }
        let mut warnings = Vec::new();
        if let Some(service) = found.sync_service {
            warnings.push(t_args("wizard.existing.synced", &[("service", service)]));
        }
        if found.other_system {
            warnings.push(t("wizard.existing.other_system"));
        }
        for warning in warnings {
            col = col.child(
                div()
                    .text_size(touch::text(13.))
                    .text_color(th.warning)
                    .whitespace_normal()
                    .child(warning),
            );
        }
        col.child(hint(t("wizard.existing.after"), cx))
            .into_any_element()
    }

    fn render_storage(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        // Unknown for a moment while the wizard looks (in the background).
        let loaded = self.storage.is_some();
        let portable_ok = self.storage.as_ref().is_some_and(|s| s.portable_available);
        let standard_path = self
            .storage
            .as_ref()
            .map(|s| s.standard_path.clone())
            .unwrap_or_default();
        v_flex()
            .gap(px(10.))
            .child(Self::option_card(
                "storage-standard",
                t("wizard.storage.standard"),
                format!("{} {}", t("wizard.storage.standard_desc"), standard_path),
                !self.portable,
                cx,
                |this, _| this.portable = false,
            ))
            .when(portable_ok, |d| {
                d.child(Self::option_card(
                    "storage-portable",
                    t("wizard.storage.portable"),
                    t("wizard.storage.portable_desc"),
                    self.portable,
                    cx,
                    |this, _| this.portable = true,
                ))
            })
            .when(loaded && !portable_ok, |d| {
                d.child(hint(t("wizard.storage.portable_unavailable"), cx))
            })
            .into_any_element()
    }

    fn render_security(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let mut col = v_flex()
            .gap(px(10.))
            .child(Self::option_card(
                "auth-none",
                t("wizard.security.none"),
                t("wizard.security.none_desc"),
                self.auth == AuthMode::NoPassword,
                cx,
                |this, _| this.auth = AuthMode::NoPassword,
            ))
            .child(Self::option_card(
                "auth-single",
                t("wizard.security.single"),
                t("wizard.security.single_desc"),
                self.auth == AuthMode::SingleUser,
                cx,
                |this, _| this.auth = AuthMode::SingleUser,
            ))
            .child(Self::option_card(
                "auth-multi",
                t("wizard.security.multi"),
                t("wizard.security.multi_desc"),
                self.auth == AuthMode::MultiUser,
                cx,
                |this, _| this.auth = AuthMode::MultiUser,
            ));
        if self.auth == AuthMode::MultiUser {
            col = col.child(
                side_by_side()
                    .gap(px(8.))
                    .child(share().child(field(
                        t("wizard.security.username"),
                        touch::input(&self.username),
                        cx,
                    )))
                    .child(share().child(field(
                        t("wizard.security.display_name"),
                        touch::input(&self.display_name),
                        cx,
                    ))),
            );
        }
        let pw_label = if self.auth == AuthMode::NoPassword {
            t("wizard.security.lock_password")
        } else {
            t("wizard.security.password")
        };
        col = col.child(
            side_by_side()
                .gap(px(8.))
                .child(share().child(field(
                    pw_label,
                    touch::input(&self.password).mask_toggle(),
                    cx,
                )))
                .child(share().child(field(
                    t("wizard.security.confirm"),
                    touch::input(&self.confirm).mask_toggle(),
                    cx,
                ))),
        );
        if self.auth == AuthMode::NoPassword {
            col = col.child(hint(t("wizard.security.lock_password_hint"), cx));
        }
        if self.auth == AuthMode::MultiUser {
            let allow = self.allow_registration;
            col = col.child(
                touch::checkbox("allow-registration")
                    .label(t("wizard.security.allow_registration"))
                    .checked(allow)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.allow_registration = *checked;
                        cx.notify();
                    })),
            );
        }
        col.into_any_element()
    }

    fn render_protection(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let mut col = v_flex()
            .gap(px(8.))
            .child(hint(t("wizard.protection.intro"), cx));
        for mode in PROTECTIONS {
            let checked = self.lock_modes.contains(&mode);
            col = col.child(
                v_flex()
                    .child(
                        touch::checkbox(SharedString::from(format!("lock-{}", mode.as_str())))
                            .label(lock_label(mode))
                            .checked(checked)
                            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                if *on {
                                    this.lock_modes.push(mode);
                                } else {
                                    this.lock_modes.retain(|m| *m != mode);
                                    if this.default_lock == mode {
                                        this.default_lock = LockMode::None;
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().pl(px(24.)).child(hint(lock_description(mode), cx))),
            );
        }
        let options = lock_choices(&self.lock_modes, false);
        let selected = options.iter().position(|m| *m == self.default_lock);
        let mut group = RadioGroup::horizontal("default-lock").selected_index(selected);
        for m in &options {
            group = group.child(
                Radio::new(SharedString::from(format!("default-{}", m.as_str())))
                    .label(lock_label(*m)),
            );
        }
        let opts = options.clone();
        col = col.child(field(
            t("wizard.protection.default"),
            group.on_click(cx.listener(move |this, ix: &usize, _, cx| {
                this.default_lock = opts.get(*ix).copied().unwrap_or_default();
                cx.notify();
            })),
            cx,
        ));
        if self.lock_modes.iter().any(|m| m.hides_content())
            && self.auth == AuthMode::NoPassword
            && self.password.read(cx).value().is_empty()
        {
            col = col.child(hint(t("wizard.protection.needs_password"), cx));
        }
        col.into_any_element()
    }

    fn render_appearance(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let mut grid = h_flex().flex_wrap().gap(px(8.));
        for name in crate::themes::names(cx) {
            let selected = name == self.theme;
            let n = name.clone();
            grid = grid.child(
                Button::new(SharedString::from(format!("theme-{name}")))
                    .fit_from(Size::Medium)
                    .label(name.clone())
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.outline())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.theme = n.clone();
                        crate::themes::apply(&n, cx);
                        cx.notify();
                    })),
            );
        }
        v_flex()
            .gap(px(10.))
            .child(hint(t("wizard.appearance.intro"), cx))
            .child(grid)
            .into_any_element()
    }

    fn render_finish(&self, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let auth = t(match self.auth {
            AuthMode::NoPassword => "wizard.security.none",
            AuthMode::SingleUser => "wizard.security.single",
            AuthMode::MultiUser => "wizard.security.multi",
        });
        let storage = if self.portable {
            t("wizard.storage.portable")
        } else {
            t("wizard.storage.standard")
        };
        v_flex()
            .gap(px(6.))
            .child(hint(t("wizard.finish.intro"), cx))
            // A phone gives the app one place: nothing was asked.
            .when(!touch::PHONE, |d| {
                d.child(format!("• {}: {storage}", t("wizard.step.storage")))
            })
            .child(format!("• {}: {auth}", t("wizard.step.security")))
            .child(format!("• {}: {}", t("wizard.step.appearance"), self.theme))
            .child(hint(t("wizard.finish.later"), cx))
            .into_any_element()
    }
}

fn step_title(step: Step) -> String {
    t(match step {
        Step::Welcome => "wizard.step.welcome",
        Step::Start => "wizard.step.start",
        Step::Existing => "wizard.step.existing",
        Step::Storage => "wizard.step.storage",
        Step::Security => "wizard.step.security",
        Step::Protection => "wizard.step.protection",
        Step::Appearance => "wizard.step.appearance",
        Step::Finish => "wizard.step.finish",
    })
}

/// The wizard's steps: `ask_start` when no collection exists yet, `ask_storage` when
/// the storage location is not preselected, `existing` when the user already has a
/// collection. An existing collection skips the account and preference steps (it
/// has its own), and asks the storage location only when it is copied.
fn wizard_steps(ask_start: bool, ask_storage: bool, existing: bool, mode: UseMode) -> Vec<Step> {
    let mut steps = vec![Step::Welcome];
    if ask_start {
        steps.push(Step::Start);
    }
    if ask_start && existing {
        steps.push(Step::Existing);
        if ask_storage && mode == UseMode::Copy {
            steps.push(Step::Storage);
        }
        return steps;
    }
    if ask_storage {
        steps.push(Step::Storage);
    }
    steps.extend([
        Step::Security,
        Step::Protection,
        Step::Appearance,
        Step::Finish,
    ]);
    steps
}

/// The data folder for a new or copied collection. The storage choice (`asked`,
/// `want_portable`) wins over how this run started (`--portable`, a `portable.flag`
/// next to the executable). Blocking (file system).
fn chosen_paths(current: DataPaths, asked: bool, want_portable: bool) -> anyhow::Result<DataPaths> {
    Ok(if !asked || want_portable == current.portable {
        current
    } else if want_portable {
        DataPaths::make_portable()
            .map_err(|e| anyhow::anyhow!("{}: {e}", t("wizard.error.portable")))?
    } else {
        DataPaths::make_standard()
    })
}

/// The OS user name, used as the default account name.
fn whoami_name() -> String {
    if let Some(host) = crate::host::get() {
        return host.device_name.clone();
    }
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "me".into())
}

impl Render for Wizard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let step = self.current();
        let steps = self.steps();
        let last = self.step + 1 == steps.len();
        let body = self.render_step(window, cx);
        let th = cx.theme();
        let mut dots = h_flex().gap(px(6.));
        for (i, _) in steps.iter().enumerate() {
            dots = dots.child(div().size(px(8.)).rounded_full().bg(if i <= self.step {
                th.primary
            } else {
                th.border
            }));
        }
        div()
            .size_full()
            .bg(th.background)
            .text_color(th.foreground)
            .child(centered(
                &self.scroll,
                v_flex()
                    .w(px(560.))
                    .max_w_full()
                    .gap(px(18.))
                    .p(px(if touch::compact() { 18. } else { 28. }))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(th.border)
                    .bg(th.popover)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(step_title(step)),
                            )
                            .child(dots),
                    )
                    .child(body)
                    .child(error(self.error.as_ref(), cx))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                // Nothing to go back to in the first step.
                                Button::new("wizard-back")
                                    .when(self.step == 0, |b| b.invisible())
                                    .fit_from(Size::Medium)
                                    .label(t("common.back"))
                                    .ghost()
                                    .disabled(self.step == 0 || self.busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                            )
                            .child(
                                Button::new("wizard-next")
                                    .fit_from(Size::Medium)
                                    .label(if last {
                                        t("wizard.finish.start")
                                    } else {
                                        t("common.next")
                                    })
                                    .primary()
                                    .loading(self.busy)
                                    .disabled(self.checking)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.next(window, cx)),
                                    ),
                            ),
                    ),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_collection_walks_through_every_setup_step() {
        let steps = wizard_steps(true, true, false, UseMode::Copy);
        assert_eq!(
            steps,
            [
                Step::Welcome,
                Step::Start,
                Step::Storage,
                Step::Security,
                Step::Protection,
                Step::Appearance,
                Step::Finish
            ]
        );
    }

    #[test]
    fn an_existing_collection_skips_the_account_steps() {
        assert_eq!(
            wizard_steps(true, true, true, UseMode::Copy),
            [Step::Welcome, Step::Start, Step::Existing, Step::Storage]
        );
        // Kept where it is: the storage location does not apply.
        assert_eq!(
            wizard_steps(true, true, true, UseMode::Keep),
            [Step::Welcome, Step::Start, Step::Existing]
        );
        assert_eq!(
            wizard_steps(true, false, true, UseMode::Copy),
            [Step::Welcome, Step::Start, Step::Existing]
        );
    }

    #[test]
    fn a_database_without_accounts_is_set_up_again_without_asking() {
        // `ask_start` is false when the database exists; `existing` cannot apply.
        let steps = wizard_steps(false, false, true, UseMode::Copy);
        assert!(!steps.contains(&Step::Start));
        assert!(!steps.contains(&Step::Existing));
        assert!(steps.contains(&Step::Security));
    }

    #[test]
    fn choices_only_change_the_steps_after_them() {
        for (storage, mode) in [
            (true, UseMode::Copy),
            (true, UseMode::Keep),
            (false, UseMode::Copy),
        ] {
            let new = wizard_steps(true, storage, false, mode);
            let existing = wizard_steps(true, storage, true, mode);
            let start = new.iter().position(|s| *s == Step::Start).unwrap();
            assert_eq!(new[..=start], existing[..=start]);
        }
        let copy = wizard_steps(true, true, true, UseMode::Copy);
        let keep = wizard_steps(true, true, true, UseMode::Keep);
        let at = copy.iter().position(|s| *s == Step::Existing).unwrap();
        assert_eq!(copy[..=at], keep[..=at]);
    }
}
