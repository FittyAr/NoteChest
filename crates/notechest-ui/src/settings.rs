//! Settings dialog.

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::InputState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, img, px,
};
use notechest_core::{AuthMode, SearchScope, User, UserId};
use notechest_editor::touch::{self, Fit as _, ListMenu as _};
use notechest_i18n::{t, t_args};

use notechest_db::CredentialUpdate;
use zeroize::Zeroizing;

use crate::biometric;
use crate::keymap::*;
use crate::lock_picker::{PROTECTIONS, lock_choices, lock_label};
use crate::reveal::reveal;
use crate::state::{AppState, run_db};
use crate::widgets::{
    Label, error, explained, field, group, hint, screen, setting, setting_wide, share,
    side_by_side, state,
};
use crate::workspace::Workspace;

/// The password of the cards becomes the one to sign in with.
fn lock_to_sign_in(
    db: &notechest_db::Database,
    user: notechest_core::UserId,
    hash: Option<&str>,
) -> Result<(), notechest_db::DbError> {
    db.set_password_hash(user, hash)?;
    db.set_lock_hash(user, None)
}

/// Ask for the password of the cards to open NoteChest too, which has none.
pub(crate) fn ask_to_open(user: &notechest_core::User, window: &mut Window, cx: &mut App) {
    let (db, id, hash) = (AppState::db(cx), user.id, user.lock_hash.clone());
    if hash.is_none() || AppState::get(cx).app.auth_mode != AuthMode::NoPassword {
        return;
    }
    let task = cx.background_spawn(async move {
        lock_to_sign_in(&db, id, hash.as_deref())?;
        db.user(id)
    });
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| match result {
                Ok(user) => {
                    AppState::refresh_user(cx, user);
                    AppState::get_mut(cx).app.auth_mode = AuthMode::SingleUser;
                    AppState::save_app_settings(cx);
                    cx.refresh_windows();
                }
                Err(e) => window.push_notification(Notification::error(e.to_string()), cx),
            });
        })
        .detach();
}

pub fn open(window: &mut Window, cx: &mut App) {
    if touch::compact() {
        if let Some(ws) = crate::workspace::Workspace::current(cx) {
            ws.update(cx, |ws, cx| ws.open_settings(window, cx));
        }
        return;
    }
    let view = cx.new(|cx| SettingsView::new(window, cx));
    // Large enough for the sidebar layout, never wider than the window.
    let width = (window.viewport_size().width * 0.9).clamp(px(640.), px(1080.));
    // Built again in every frame, also while it fades out.
    let moved = std::cell::Cell::new(false);
    window.open_dialog(cx, move |dialog, window, cx| {
        if touch::compact() && !moved.replace(true) {
            // The window was made narrow: go on in the screen that takes its place there.
            let view = view.clone();
            window.defer(cx, move |window, cx| {
                window.close_dialog(cx);
                if let Some(ws) = crate::workspace::Workspace::current(cx) {
                    ws.update(cx, |ws, cx| ws.show_settings(view, window, cx));
                }
            });
        }
        dialog
            .title(t("settings.title"))
            .w(width)
            .child(view.clone())
    });
}

pub fn open_about(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| dialog.w(px(560.)).child(about(cx)));
}

fn about(cx: &App) -> AnyElement {
    let th = cx.theme();
    let version = env!("CARGO_PKG_VERSION");
    let channel = if version.contains('-') {
        t("about.channel_preview")
    } else {
        t("about.channel_stable")
    };
    let platform = format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH);
    let link = |id: &'static str, label: String, url: &'static str| {
        Button::new(id)
            .fit()
            .ghost()
            .label(label)
            .on_click(move |_, _, cx| cx.open_url(url))
    };
    let info = |label: String, value: String| {
        h_flex()
            .justify_between()
            .py(px(4.))
            .border_b_1()
            .border_color(th.border.opacity(0.6))
            .text_size(touch::text(12.))
            .child(div().text_color(th.muted_foreground).child(label))
            .child(div().child(value))
    };
    v_flex()
        .gap(px(14.))
        .child(
            h_flex()
                .gap(px(16.))
                .items_center()
                .child(img("notechest/icon.png").size(px(72.)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(24.))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .child(t("app.name")),
                        )
                        .child(
                            div()
                                .text_color(th.muted_foreground)
                                .child(crate::widgets::paragraph(t("about.description"))),
                        ),
                ),
        )
        .child(
            v_flex()
                .child(info(t("about.version_label"), version.to_owned()))
                .child(info(t("about.channel"), channel))
                .child(info(t("about.platform"), platform))
                .child(info(
                    t("about.license_label"),
                    "MIT OR Apache-2.0".to_owned(),
                ))
                .child(info(t("about.copyright"), "© 2026 FittyAr".to_owned())),
        )
        .child(
            div()
                .text_size(touch::text(12.))
                .text_color(th.muted_foreground)
                .child(crate::widgets::paragraph(t("about.built_with"))),
        )
        .child(
            div()
                .text_size(touch::text(12.))
                .text_color(th.muted_foreground)
                .child(crate::widgets::paragraph(t("about.translations"))),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(4.))
                .child(link(
                    "about-site",
                    t("about.website"),
                    "https://notechest.fitty.ar/",
                ))
                .child(link(
                    "about-guide",
                    t("about.guide"),
                    "https://github.com/FittyAr/NoteChest/blob/main/docs/USER_GUIDE.md",
                ))
                .child(link(
                    "about-issue",
                    t("about.report"),
                    "https://github.com/FittyAr/NoteChest/issues/new",
                ))
                .child(link(
                    "about-changelog",
                    t("about.changelog"),
                    "https://github.com/FittyAr/NoteChest/blob/main/CHANGELOG.md",
                ))
                .child(
                    Button::new("about-licenses")
                        .fit()
                        .ghost()
                        .label(t("about.third_party"))
                        .on_click(|_, _, cx| open_third_party(cx)),
                ),
        )
        // On a phone the store brings the updates.
        .children((!touch::PHONE).then(|| {
            h_flex().justify_end().child(
                Button::new("about-update")
                    .fit()
                    .primary()
                    .label(t("menu.check_updates"))
                    .on_click(|_, window, cx| crate::updater::check_now(window, cx)),
            )
        }))
        .into_any_element()
}

fn open_third_party(cx: &mut App) {
    let local = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("THIRD_PARTY_LICENSES.html")))
        .filter(|p| p.exists());
    match local {
        Some(path) => {
            let _ = open::that_detached(path);
        }
        None => cx.open_url("https://github.com/FittyAr/NoteChest/blob/main/docs/CREDITS.md"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab_ {
    General,
    Editor,
    Security,
    Diagnostics,
    Users,
    AiServices,
    AiAssistant,
    Mcp,
    Sync,
    Data,
}

/// Which password a change applies to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Secret {
    Login,
    Lock,
}

pub struct SettingsView {
    tab: Tab_,
    /// In a narrow window: the section is shown, not the list of them.
    inside: bool,
    /// Kept here: during a backup the screen is another one for a moment.
    scroll: ScrollHandle,
    current_pw: Entity<InputState>,
    new_pw: Entity<InputState>,
    confirm_pw: Entity<InputState>,
    pw_error: Option<SharedString>,
    pw_busy: bool,
    lock_current: Entity<InputState>,
    lock_new: Entity<InputState>,
    lock_confirm: Entity<InputState>,
    lock_error: Option<SharedString>,
    /// What to ask for once there is a password.
    then_ask: Option<AuthMode>,
    ai: Entity<crate::ai_settings::AiSettings>,
    sync: Entity<crate::sync_settings::SyncSettings>,
    users: Vec<User>,
    new_user: Entity<InputState>,
    new_user_pw: Entity<InputState>,
    user_error: Option<SharedString>,
    auth_error: Option<SharedString>,
    /// Installed spelling dictionaries; `None` until the folders were read.
    dictionaries: Option<Vec<String>>,
    /// The dictionary being downloaded.
    installing_dictionary: Option<&'static str>,
}

const AUTO_LOCK: &[u32] = &[0, 60, 300, 900, 1800, 3600];
const RELOCK: &[u32] = &[0, 30, 60, 300, 900];
const HISTORY: &[u32] = &[0, 10, 25, 50, 100, 250];

/// The languages to choose from: first the one of the system, which is what there is until
/// the user chooses.
pub(crate) fn languages() -> Vec<String> {
    std::iter::once(notechest_i18n::SYSTEM_LANGUAGE.to_owned())
        .chain(notechest_i18n::available_locales())
        .collect()
}

pub(crate) fn language_label(code: &str) -> String {
    if code == notechest_i18n::SYSTEM_LANGUAGE {
        let name = language_name(&notechest_i18n::system_locale());
        t_args("settings.general.language_system", &[("name", &name)])
    } else {
        language_name(code)
    }
}

impl SettingsView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The user may have added a finger in the settings of the system.
        biometric::look(cx).detach();
        let masked = |p: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(p))
        };
        let mut v = Self {
            tab: Tab_::General,
            inside: false,
            scroll: ScrollHandle::new(),
            current_pw: masked(String::new(), window, cx),
            new_pw: masked(String::new(), window, cx),
            confirm_pw: masked(String::new(), window, cx),
            pw_error: None,
            pw_busy: false,
            lock_current: masked(String::new(), window, cx),
            lock_new: masked(String::new(), window, cx),
            lock_confirm: masked(String::new(), window, cx),
            lock_error: None,
            then_ask: None,
            ai: cx.new(|cx| crate::ai_settings::AiSettings::new(window, cx)),
            sync: cx.new(|cx| crate::sync_settings::SyncSettings::new(window, cx)),
            users: Vec::new(),
            new_user: cx.new(|cx| InputState::new(window, cx).placeholder(t("login.username"))),
            new_user_pw: masked(t("login.password"), window, cx),
            user_error: None,
            auth_error: None,
            dictionaries: None,
            installing_dictionary: None,
        };
        v.load_users(cx);
        v.load_dictionaries(cx);
        v
    }

    fn load_dictionaries(&mut self, cx: &mut Context<Self>) {
        let dirs = crate::spell::search_dirs(cx);
        let task = cx.background_spawn(async move { crate::spell::languages_in(&dirs) });
        cx.spawn(async move |this, cx| {
            let langs = task.await;
            let _ = this.update(cx, |this, cx| {
                this.dictionaries = Some(langs);
                cx.notify();
            });
        })
        .detach();
    }

    fn has_dictionary(&self, code: &str) -> bool {
        self.dictionaries
            .as_ref()
            .is_some_and(|d| d.iter().any(|l| l == code))
    }

    /// Follow the interface language with the spelling dictionary when one is installed.
    /// A different dictionary can still be picked afterwards in Editor.
    fn match_spell_language(&mut self, locale: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(code) = crate::dictionaries::for_locale(locale)
            && self.has_dictionary(code)
            && AppState::user_settings(cx).spellcheck_language != code
        {
            self.set(window, cx, |s| s.spellcheck_language = code.into());
        }
    }

    /// The way to install the dictionary of the interface language, when it is missing.
    fn missing_dictionary(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let locale = notechest_i18n::locale();
        let code = crate::dictionaries::for_locale(&locale)
            .filter(|code| self.dictionaries.is_some() && !self.has_dictionary(code))?;
        let installing = self.installing_dictionary.is_some();
        let row = Self::row(
            explained(t("settings.general.dictionary"), "dictionary"),
            Some(t_args(
                "settings.general.dictionary_missing",
                &[("language", &language_name(&locale))],
            )),
            Button::new("install-dictionary")
                .fit()
                .outline()
                .loading(installing)
                .label(if installing {
                    t("settings.general.installing_dictionary")
                } else {
                    t("settings.general.install_dictionary")
                })
                .on_click(cx.listener(move |v, _, window, cx| {
                    v.install_dictionary(code, window, cx);
                })),
            cx,
        );
        Some(row.into_any_element())
    }

    /// The dictionaries to choose from: those that are here, and those that can be downloaded,
    /// which choosing them does.
    fn spell_languages(&self, current: &str, cx: &mut Context<Self>) -> AnyElement {
        if self.installing_dictionary.is_some() {
            return Button::new("dict")
                .fit()
                .outline()
                .loading(true)
                .label(t("settings.general.installing_dictionary"))
                .into_any_element();
        }
        let here = self.dictionaries.clone().unwrap_or_default();
        let name = |code: &str| {
            crate::dictionaries::locale_of(code).map_or_else(|| code.to_owned(), language_name)
        };
        let missing: Vec<_> = crate::dictionaries::downloadable()
            .filter(|code| !self.has_dictionary(code))
            .collect();
        let install = t("settings.general.install_dictionary");
        let options: Vec<(usize, String)> = here
            .iter()
            .map(|code| name(code))
            .chain(missing.iter().map(|c| format!("{} · {install}", name(c))))
            .enumerate()
            .collect();
        let current = here
            .iter()
            .map(String::as_str)
            .chain(missing.iter().copied())
            .position(|code| code == current)
            .unwrap_or(usize::MAX);
        let view = cx.entity();
        Self::choice("dict", current, options, move |i, window, cx| {
            view.update(cx, |v, cx| match here.get(i) {
                Some(code) => v.set(window, cx, |s| s.spellcheck_language = code.clone()),
                None => v.install_dictionary(missing[i - here.len()], window, cx),
            });
        })
        .into_any_element()
    }

    fn install_dictionary(
        &mut self,
        code: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.installing_dictionary.is_some() {
            return;
        }
        self.installing_dictionary = Some(code);
        cx.notify();
        let dest = AppState::get(cx).paths.dictionaries();
        let task = cx.background_spawn(async move { crate::dictionaries::install(code, &dest) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.installing_dictionary = None;
                match result {
                    Ok(()) => {
                        crate::spell::forget(code, cx);
                        let list = this.dictionaries.get_or_insert_default();
                        if !list.iter().any(|l| l == code) {
                            list.push(code.to_owned());
                            list.sort();
                        }
                        this.set(window, cx, |s| s.spellcheck_language = code.into());
                        window.push_notification(
                            Notification::success(t("settings.general.dictionary_installed")),
                            cx,
                        );
                    }
                    Err(e) => {
                        tracing::warn!("installing dictionary {code}: {e:#}");
                        window.push_notification(
                            Notification::error(t_args(
                                "settings.general.dictionary_failed",
                                &[("error", &format!("{e:#}"))],
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select(&mut self, tab: Tab_, _window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.inside = true;
        self.scroll = ScrollHandle::new();
        let page = match tab {
            Tab_::AiAssistant => Some(crate::ai_settings::AiPage::Assistant),
            Tab_::Mcp => Some(crate::ai_settings::AiPage::Mcp),
            Tab_::AiServices => Some(crate::ai_settings::AiPage::Services),
            _ => None,
        };
        if let Some(page) = page {
            self.ai.update(cx, |a, cx| a.set_page(page, cx));
        }
        cx.notify();
    }

    /// Go back from a section to the list of them; `false` if there is nothing to go back to.
    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.inside {
            return false;
        }
        let stayed = match self.tab {
            Tab_::Sync => self.sync.update(cx, |s, cx| s.back(window, cx)),
            Tab_::AiServices => self.ai.update(cx, |a, cx| a.back(cx)),
            _ => false,
        };
        self.inside = stayed;
        cx.notify();
        true
    }

    fn is_admin(cx: &App) -> bool {
        AppState::session(cx).is_some_and(|s| s.user.is_admin)
    }

    fn load_users(&mut self, cx: &mut Context<Self>) {
        let db = AppState::db(cx);
        let task = run_db(cx, move |_| db.list_users());
        cx.spawn(async move |this, cx| {
            if let Ok(users) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.users = users;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Persist a user setting and refresh the workspace.
    fn set(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut notechest_core::UserSettings),
    ) {
        AppState::update_user_settings(cx, f);
        // Looked up live: the dialog may outlive a sign-out or lock.
        if let Some(ws) = Workspace::current(cx) {
            ws.update(cx, |ws, cx| ws.apply_settings(window, cx));
        }
        cx.notify();
    }

    fn set_app(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut notechest_core::AppSettings),
    ) {
        f(&mut AppState::get_mut(cx).app);
        AppState::save_app_settings(cx);
        cx.notify();
    }

    /// Click handler running `action` from the workspace. Actions dispatched from inside
    /// this dialog bubble up to the window root, not through the workspace and the app
    /// view where their handlers are, so they would do nothing.
    fn dispatcher<A: gpui_kit::Action>(
        &self,
        action: A,
        _cx: &App,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        move |_, window, cx| {
            if let Some(ws) = Workspace::current(cx) {
                let focus = gpui_kit::Focusable::focus_handle(ws.read(cx), cx);
                focus.dispatch_action(&action, window, cx);
            }
        }
    }

    fn row(
        label: impl Into<Label>,
        desc: Option<String>,
        control: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        setting(label, desc, control, cx)
    }

    pub(crate) fn choice<T: Copy + PartialEq + 'static>(
        id: &'static str,
        current: T,
        options: Vec<(T, String)>,
        on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let label = options
            .iter()
            .find(|(v, _)| *v == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let on_pick = std::rc::Rc::new(on_pick);
        Button::new(id)
            .fit()
            .outline()
            .label(label)
            .dropdown_caret(true)
            .list_menu(id, move |mut menu, _, _| {
                for (value, label) in &options {
                    let f = on_pick.clone();
                    let value = *value;
                    menu = menu.item(
                        touch::item(label.clone())
                            .checked(value == current)
                            .on_click(move |_, window, cx| f(value, window, cx)),
                    );
                }
                menu
            })
    }

    fn duration_label(secs: u32) -> String {
        match secs {
            0 => t("settings.never"),
            s if s < 60 => t_args("settings.seconds", &[("n", &s.to_string())]),
            60 => t("settings.minute"),
            s => t_args("settings.minutes", &[("n", &(s / 60).to_string())]),
        }
    }

    fn general(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = AppState::user_settings(cx);
        let view = cx.entity();
        let themes: Vec<(usize, String)> = crate::themes::names(cx)
            .into_iter()
            .enumerate()
            .map(|(i, n)| (i, n.to_string()))
            .collect();
        let current_theme = themes
            .iter()
            .find(|(_, n)| *n == s.theme)
            .map_or(0, |(i, _)| *i);
        let theme_names = themes.clone();
        let languages: Vec<(usize, String)> = languages().into_iter().enumerate().collect();
        let current_lang = languages
            .iter()
            .find(|(_, l)| *l == s.language)
            .map_or(0, |(i, _)| *i);
        let langs = languages.clone();
        let v1 = view.clone();
        let v2 = view.clone();
        let channel_view = view.clone();
        let looks = group(t("settings.general.looks"), None, cx)
            .child(Self::row(
                t("settings.general.theme"),
                None,
                Self::choice("theme", current_theme, themes, move |i, window, cx| {
                    let name = theme_names[i].1.clone();
                    crate::themes::apply(&name, cx);
                    v1.update(cx, |v, cx| v.set(window, cx, |s| s.theme = name));
                }),
                cx,
            ))
            .child(setting_wide(
                explained(t("settings.general.language"), "language"),
                Some(t("about.translations")),
                [Self::choice(
                    "language",
                    current_lang,
                    languages
                        .iter()
                        .map(|(i, l)| (*i, language_label(l)))
                        .collect(),
                    move |i, window, cx| {
                        let lang = langs[i].1.clone();
                        crate::app::use_language(&lang, cx);
                        v2.update(cx, |v, cx| {
                            v.set(window, cx, |s| s.language = lang.clone());
                            v.match_spell_language(&notechest_i18n::locale(), window, cx);
                        });
                        window.refresh();
                    },
                )
                .into_any_element()],
                cx,
            ))
            .children(self.missing_dictionary(cx));
        let cards = group(t("settings.general.cards"), None, cx).child(Self::row(
            explained(t("settings.general.confirm_delete"), "confirm_delete"),
            None,
            Switch::new("confirm-delete")
                .checked(s.confirm_delete)
                .on_click(cx.listener(|v, on: &bool, window, cx| {
                    let on = *on;
                    v.set(window, cx, |s| s.confirm_delete = on);
                })),
            cx,
        ));
        let updates = crate::updater::enabled().then(|| {
            group(t("settings.general.updates"), None, cx)
                .child(Self::row(
                    explained(t("settings.general.check_updates"), "updates"),
                    Some(t("settings.general.check_updates_hint")),
                    Switch::new("check-updates")
                        .checked(s.check_for_updates)
                        .on_click(cx.listener(|v, on: &bool, window, cx| {
                            let on = *on;
                            v.set(window, cx, |s| s.check_for_updates = on);
                        })),
                    cx,
                ))
                .child(setting_wide(
                    explained(t("settings.general.update_channel"), "update_channel"),
                    Some(t("settings.general.update_channel_hint")),
                    [Self::choice(
                        "update-channel",
                        usize::from(s.update_channel == notechest_core::UpdateChannel::Prerelease),
                        vec![
                            (0, t("settings.general.update_latest")),
                            (1, t("settings.general.update_prerelease")),
                        ],
                        move |i, window, cx| {
                            channel_view.update(cx, |v, cx| {
                                v.set(window, cx, |s| {
                                    s.update_channel = if i == 0 {
                                        notechest_core::UpdateChannel::Latest
                                    } else {
                                        notechest_core::UpdateChannel::Prerelease
                                    };
                                })
                            });
                            crate::updater::check_now(window, cx);
                        },
                    )
                    .into_any_element()],
                    cx,
                ))
        });
        let keys = (!touch::PHONE).then(|| {
            group(t("settings.general.keyboard"), None, cx).child(Self::row(
                explained(t("settings.general.keymap"), "keymap"),
                Some(t("settings.general.keymap_hint")),
                Button::new("keymap")
                    .fit()
                    .outline()
                    .label(t("settings.open"))
                    .on_click(self.dispatcher(OpenKeymap, cx)),
                cx,
            ))
        });
        v_flex()
            .child(looks)
            .child(cards)
            .children(updates)
            .children(keys)
            .into_any_element()
    }

    fn editor(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = AppState::user_settings(cx);
        let view = cx.entity();
        let lock_options = lock_choices(&AppState::get(cx).app.enabled_lock_modes, false)
            .into_iter()
            .map(|m| (m, lock_label(m)))
            .collect();
        let no_dictionaries = self.dictionaries.as_ref().is_some_and(Vec::is_empty);
        let (v2, v3, v4) = (view.clone(), view.clone(), view.clone());
        let text = group(t("settings.editor.text"), None, cx)
            .child(Self::row(
                t("settings.general.font_size"),
                None,
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        Button::new("font-dec")
                            .fit()
                            .outline()
                            .label("A−")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.set(window, cx, |s| {
                                    s.editor_font_size = (s.editor_font_size - 1.).max(10.)
                                })
                            })),
                    )
                    .child(
                        div()
                            .w(px(32.))
                            .text_center()
                            .child(format!("{}", s.editor_font_size)),
                    )
                    .child(
                        Button::new("font-inc")
                            .fit()
                            .outline()
                            .label("A+")
                            .on_click(cx.listener(|v, _, window, cx| {
                                v.set(window, cx, |s| {
                                    s.editor_font_size = (s.editor_font_size + 1.).min(28.)
                                })
                            })),
                    ),
                cx,
            ))
            .child(Self::row(
                explained(t("settings.editor.markdown_shortcuts"), "markdown"),
                Some(t("settings.editor.markdown_shortcuts_hint")),
                Switch::new("md-shortcuts")
                    .checked(s.markdown_shortcuts)
                    .on_click(cx.listener(|v, on: &bool, window, cx| {
                        let on = *on;
                        v.set(window, cx, |s| s.markdown_shortcuts = on);
                    })),
                cx,
            ));
        let spelling = group(t("settings.editor.spelling"), None, cx)
            .child(Self::row(
                explained(t("settings.editor.spellcheck"), "spellcheck"),
                Some(if no_dictionaries {
                    t("settings.editor.no_dictionaries")
                } else {
                    t(if touch::PHONE {
                        "settings.editor.spellcheck_hint_phone"
                    } else {
                        "settings.editor.spellcheck_hint"
                    })
                }),
                Switch::new("spellcheck")
                    .checked(s.spellcheck)
                    .on_click(cx.listener(|v, on: &bool, window, cx| {
                        let on = *on;
                        v.set(window, cx, |s| s.spellcheck = on);
                    })),
                cx,
            ))
            .children(self.missing_dictionary(cx))
            .child(Self::row(
                explained(t("settings.editor.spell_language"), "dictionary"),
                None,
                self.spell_languages(&s.spellcheck_language, cx),
                cx,
            ));
        let cards = group(t("settings.editor.cards"), None, cx)
            .child(Self::row(
                explained(t("settings.editor.default_lock"), "default_lock"),
                Some(t("settings.editor.default_lock_hint")),
                Self::choice(
                    "default-lock",
                    s.default_lock_mode,
                    lock_options,
                    move |m, window, cx| {
                        v3.update(cx, |v, cx| v.set(window, cx, |s| s.default_lock_mode = m))
                    },
                ),
                cx,
            ))
            .child(Self::row(
                explained(t("settings.editor.history"), "history"),
                Some(t("settings.editor.history_hint")),
                Self::choice(
                    "history",
                    s.max_revisions,
                    HISTORY
                        .iter()
                        .map(|n| {
                            (
                                *n,
                                if *n == 0 {
                                    t("settings.off")
                                } else {
                                    n.to_string()
                                },
                            )
                        })
                        .collect(),
                    move |n, window, cx| {
                        v4.update(cx, |v, cx| v.set(window, cx, |s| s.max_revisions = n))
                    },
                ),
                cx,
            ))
            .child(Self::row(
                explained(t("settings.editor.search_scope"), "search_scope"),
                None,
                Self::choice(
                    "scope",
                    s.search_scope,
                    vec![
                        (SearchScope::TitleOnly, t("settings.editor.scope_title")),
                        (
                            SearchScope::TitleAndContent,
                            t("settings.editor.scope_content"),
                        ),
                        (SearchScope::Everything, t("settings.editor.scope_all")),
                    ],
                    move |sc, window, cx| {
                        v2.update(cx, |v, cx| v.set(window, cx, |s| s.search_scope = sc))
                    },
                ),
                cx,
            ));
        v_flex()
            .child(text)
            .child(spelling)
            .child(cards)
            .into_any_element()
    }

    /// `has_password`: without one there is nothing to unlock.
    fn biometric(has_password: bool, cx: &App) -> AnyElement {
        let user = AppState::session(cx).map(|s| s.user.clone());
        let on = user.as_ref().is_some_and(|u| biometric::is_on(u, cx));
        let about = if !on && !biometric::available(cx) {
            "biometric.missing"
        } else if !on && !has_password {
            "biometric.no_password"
        } else if on && AppState::get(cx).app.auth_mode == AuthMode::NoPassword {
            "biometric.hint_cards"
        } else if cfg!(target_os = "linux") {
            "biometric.hint_linux"
        } else {
            "biometric.hint"
        };
        let id = user.map(|u| u.id.to_string()).unwrap_or_default();
        Self::row(
            explained(
                t_args("biometric.unlock", &[("name", &biometric::name())]),
                "biometric",
            ),
            Some(t(about)),
            Switch::new("biometric")
                .checked(on)
                .disabled(!on && !(has_password && biometric::available(cx)))
                .on_click(move |on: &bool, window, cx| {
                    if *on {
                        biometric::turn_on(window, cx);
                    } else {
                        biometric::turn_off(&id, cx);
                    }
                }),
            cx,
        )
    }

    fn security(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let asks = AppState::get(cx).app.auth_mode != AuthMode::NoPassword;
        let (icon, now) = if asks {
            (IconName::Lock, t("settings.security.now_asks"))
        } else {
            (IconName::LockOpen, t("settings.security.now_open"))
        };
        v_flex()
            .pt(px(4.))
            .child(state(icon, asks, now, cx))
            .child(self.opening(asks, cx))
            .child(self.protected_cards(asks, cx))
            .into_any_element()
    }

    /// What NoteChest asks for before it opens.
    fn opening(&mut self, asks: bool, cx: &mut Context<Self>) -> Div {
        let app = AppState::get(cx).app.clone();
        let several = app.auth_mode == AuthMode::MultiUser;
        let has_lock = AppState::lock_password_hash(cx).is_some();
        let secs = AppState::user_settings(cx).auto_lock_secs;
        let view = cx.entity();
        let mut col = group(
            t("settings.security.opening"),
            Some(t("settings.security.opening_about")),
            cx,
        );
        if Self::is_admin(cx) {
            col = col.child(Self::row(
                explained(t("settings.security.ask"), "ask"),
                Some(t(if several {
                    "settings.security.ask_several"
                } else {
                    "settings.security.ask_about"
                })),
                Switch::new("ask-password")
                    .checked(asks)
                    .disabled(several)
                    .on_click(cx.listener(|v, on: &bool, window, cx| {
                        let mode = if *on {
                            AuthMode::SingleUser
                        } else {
                            AuthMode::NoPassword
                        };
                        v.choose_auth_mode(mode, window, cx);
                    })),
                cx,
            ));
        }
        if asks {
            col = col.child(Self::row(
                t("settings.security.password"),
                None,
                self.password_button("change-pw", Secret::Login, true, cx),
                cx,
            ));
        }
        // For the cards only, it is with them.
        if asks || !has_lock {
            col = col.child(Self::biometric(asks, cx));
        }
        if asks {
            col = col.child(Self::row(
                explained(t("settings.security.auto_lock"), "auto_lock"),
                Some(t("settings.security.auto_lock_hint")),
                Self::choice(
                    "auto-lock",
                    secs,
                    AUTO_LOCK
                        .iter()
                        .map(|n| (*n, Self::duration_label(*n)))
                        .collect(),
                    move |n, window, cx| {
                        view.update(cx, |v, cx| v.set(window, cx, |s| s.auto_lock_secs = n))
                    },
                ),
                cx,
            ));
        }
        if Self::is_admin(cx) {
            col = col.child(Self::row(
                explained(t("settings.security.several"), "several"),
                Some(t("wizard.security.multi_desc")),
                Switch::new("several-users")
                    .checked(several)
                    .on_click(cx.listener(|v, on: &bool, window, cx| {
                        let mode = if *on {
                            AuthMode::MultiUser
                        } else {
                            AuthMode::SingleUser
                        };
                        v.choose_auth_mode(mode, window, cx);
                    })),
                cx,
            ));
            if several {
                col = col.child(Self::row(
                    explained(t("wizard.security.allow_registration"), "registration"),
                    None,
                    Switch::new("allow-registration")
                        .checked(app.allow_registration)
                        .on_click(cx.listener(|v, on: &bool, _, cx| {
                            let on = *on;
                            v.set_app(cx, |a| a.allow_registration = on);
                        })),
                    cx,
                ));
            }
        }
        col.child(error(self.auth_error.as_ref(), cx))
    }

    /// The cards that stay closed with NoteChest open.
    fn protected_cards(&mut self, asks: bool, cx: &mut Context<Self>) -> Div {
        let s = AppState::user_settings(cx);
        let app = AppState::get(cx).app.clone();
        let has_lock = AppState::lock_password_hash(cx).is_some();
        let separate = AppState::session(cx).is_some_and(|s| s.user.lock_hash.is_some());
        let (v1, v2) = (cx.entity(), cx.entity());
        let about = match (asks, separate) {
            _ if !has_lock => "settings.security.cards_password_none",
            (false, _) => "settings.security.cards_password_set",
            (true, true) => "settings.security.cards_password_own",
            (true, false) => "settings.security.cards_password_same",
        };
        let mut col = group(
            explained(t("settings.security.cards"), "protected"),
            Some(t("settings.security.cards_about")),
            cx,
        )
        .child(Self::row(
            explained(t("settings.security.cards_password"), "cards_password"),
            Some(t(about)),
            self.password_button("change-lock-pw", Secret::Lock, !asks || separate, cx),
            cx,
        ));
        if !asks && has_lock {
            col = col.child(Self::biometric(true, cx));
        }
        col = col
            .child(Self::row(
                explained(t("settings.security.close_again"), "close_again"),
                Some(t("settings.security.close_again_about")),
                Self::choice(
                    "relock",
                    s.relock_card_secs,
                    RELOCK
                        .iter()
                        .map(|n| (*n, Self::duration_label(*n)))
                        .collect(),
                    move |n, window, cx| {
                        v1.update(cx, |v, cx| v.set(window, cx, |s| s.relock_card_secs = n))
                    },
                ),
                cx,
            ))
            .child(Self::row(
                explained(t("settings.security.letters"), "letters"),
                Some(t("settings.security.letters_about")),
                Self::choice(
                    "mask",
                    s.mask_visible_chars,
                    (0..=6).map(|n| (n, n.to_string())).collect(),
                    move |n, window, cx| {
                        v2.update(cx, |v, cx| v.set(window, cx, |s| s.mask_visible_chars = n))
                    },
                ),
                cx,
            ));
        if !Self::is_admin(cx) {
            return col;
        }
        col = col.child(group(
            explained(t("settings.security.kinds"), "kinds"),
            Some(t("settings.security.kinds_about")),
            cx,
        ));
        for m in PROTECTIONS {
            col = col.child(Self::row(
                lock_label(m),
                Some(t(&format!("settings.security.kind.{}", m.as_str()))),
                Switch::new(SharedString::from(format!("enabled-{}", m.as_str())))
                    .checked(app.enabled_lock_modes.contains(&m))
                    .on_click(cx.listener(move |v, on: &bool, _, cx| {
                        let on = *on;
                        v.set_app(cx, |a| {
                            a.enabled_lock_modes.retain(|x| *x != m);
                            if on {
                                a.enabled_lock_modes.push(m);
                            }
                        });
                    })),
                cx,
            ));
        }
        col
    }

    /// Opens the form of a password. `own`: it is not simply the other one.
    fn password_button(
        &self,
        id: &'static str,
        which: Secret,
        own: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let label = if AppState::lock_password_hash(cx).is_none() {
            "settings.security.create"
        } else if own {
            "settings.security.change"
        } else {
            "settings.security.use_another"
        };
        Button::new(id)
            .fit()
            .outline()
            .label(t(label))
            .on_click(cx.listener(move |v, _, window, cx| {
                v.then_ask = None;
                v.password_form(which, window, cx);
            }))
    }

    /// Switch what NoteChest asks for, making up for what is missing.
    fn choose_auth_mode(&mut self, mode: AuthMode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == AuthMode::NoPassword {
            let view = cx.entity();
            crate::dialogs::confirm(
                t("settings.security.stop_asking"),
                t("settings.security.stop_asking_body"),
                t("settings.security.stop_asking_ok"),
                window,
                cx,
                move |window, cx| {
                    view.update(cx, |v, cx| {
                        v.set_auth_mode(AuthMode::NoPassword, window, cx);
                    });
                },
            );
        } else if AppState::lock_password_hash(cx).is_none() {
            // Create it first, and then go on.
            self.then_ask = Some(mode);
            self.password_form(Secret::Lock, window, cx);
        } else {
            self.set_auth_mode(mode, window, cx);
        }
    }

    /// Ask for the passwords that `change_secret` needs.
    fn password_form(&mut self, which: Secret, window: &mut Window, cx: &mut Context<Self>) {
        let first = AppState::lock_password_hash(cx).is_none();
        let asks = AppState::get(cx).app.auth_mode != AuthMode::NoPassword;
        let separate = AppState::session(cx).is_some_and(|s| s.user.lock_hash.is_some());
        let inputs = match which {
            Secret::Login => [&self.current_pw, &self.new_pw, &self.confirm_pw],
            Secret::Lock => [&self.lock_current, &self.lock_new, &self.lock_confirm],
        }
        .map(Entity::clone);
        for input in &inputs {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.pw_error = None;
        self.lock_error = None;
        let (title, body) = match which {
            _ if first && self.then_ask.is_some() => ("create_password", "create_body_opening"),
            _ if first => ("create_password", "create_body_cards"),
            Secret::Login if separate => ("change_password", "change_body_opening"),
            Secret::Login => ("change_password", "change_body_both"),
            Secret::Lock if !asks => ("change_cards_password", "change_body_cards"),
            Secret::Lock if separate => ("change_cards_password", "change_body_own"),
            Secret::Lock => ("change_cards_password", "change_body_same"),
        };
        let (title, body) = (
            t(&format!("settings.security.{title}")),
            t(&format!("settings.security.{body}")),
        );
        let focus = gpui_kit::Focusable::focus_handle(inputs[usize::from(first)].read(cx), cx);
        let view = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let [current, new, confirm] = &inputs;
            let this = view.read(cx);
            let problem = match which {
                Secret::Login => &this.pw_error,
                Secret::Lock => &this.lock_error,
            };
            let labels = [
                "settings.security.current_password",
                "settings.security.new_password",
                "wizard.security.confirm",
            ];
            let mut form = v_flex()
                .gap(px(10.))
                .w_full()
                .max_w(px(400.))
                .child(hint(body.clone(), cx));
            for (input, label) in [current, new, confirm].into_iter().zip(labels) {
                if first && input == current {
                    continue;
                }
                let input = touch::input(input).mask_toggle();
                form = form.child(field(t(label), input, cx));
            }
            let view = view.clone();
            dialog
                .title(title.clone())
                .child(form.child(error(problem.as_ref(), cx)))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t("settings.security.save_password"))
                        .cancel_text(t("common.cancel"))
                        .show_cancel(true),
                )
                .footer(crate::dialogs::footer(
                    t("settings.security.save_password"),
                    false,
                ))
                .on_ok(move |_, window, cx| {
                    view.update(cx, |v, cx| {
                        if !v.pw_busy {
                            v.change_secret(which, window, cx);
                        }
                    });
                    // It closes once the password is changed.
                    false
                })
        });
        // After opening: the dialog takes the focus for itself.
        focus.focus(window, cx);
    }

    /// Change the sign-in password (`Secret::Login`) or the lock password that
    /// protects private and encrypted cards (`Secret::Lock`).
    ///
    /// Only the user's secret key is re-sealed: card keys stay as they are, so cards
    /// shared with others keep working. Legacy encrypted cards are upgraded on the way.
    fn change_secret(&mut self, which: Secret, window: &mut Window, cx: &mut Context<Self>) {
        let [cur, new, confirm] = match which {
            Secret::Login => [&self.current_pw, &self.new_pw, &self.confirm_pw],
            Secret::Lock => [&self.lock_current, &self.lock_new, &self.lock_confirm],
        };
        let current = Zeroizing::new(cur.read(cx).value().to_string());
        let new = Zeroizing::new(new.read(cx).value().to_string());
        let confirm = Zeroizing::new(confirm.read(cx).value().to_string());
        let set_error = |this: &mut Self, msg: String| match which {
            Secret::Login => this.pw_error = Some(msg.into()),
            Secret::Lock => this.lock_error = Some(msg.into()),
        };
        if new.chars().count() < 4 {
            set_error(self, t("wizard.error.password_short"));
            cx.notify();
            return;
        }
        if *new != *confirm {
            set_error(self, t("wizard.error.password_mismatch"));
            cx.notify();
            return;
        }
        let Some(session) = AppState::session(cx).cloned() else {
            return;
        };
        let auth = AppState::get(cx).app.auth_mode;
        let db = AppState::db(cx);
        self.pw_busy = true;
        self.pw_error = None;
        self.lock_error = None;
        cx.notify();
        let task = cx.background_spawn(async move {
            let user = db.user(session.user.id)?;
            let new_hash = notechest_crypto::hash_password(&new)?;
            let mut update = match which {
                Secret::Login => {
                    // Argon2 is slow by design: verify here, off the UI thread.
                    if let Some(h) = &user.password_hash
                        && !notechest_crypto::verify_password(h, &current)
                    {
                        return Err(anyhow::anyhow!(t("card.unlock.wrong")));
                    }
                    // Locks follow the sign-in password unless a separate one is set.
                    let mut update = if user.lock_hash.is_none() && user.password_hash.is_some() {
                        crate::locks::relock_user(&db, &user, &current, &new)?
                    } else {
                        CredentialUpdate::default()
                    };
                    update.password_hash = Some(Some(new_hash));
                    update
                }
                Secret::Lock => {
                    let mut update = if user.effective_lock_hash().is_some() {
                        crate::locks::relock_user(&db, &user, &current, &new)?
                    } else {
                        let (public, sealed, _) =
                            notechest_crypto::generate_user_keys(&new, &user.id.to_string())?;
                        CredentialUpdate {
                            keys: Some((public, sealed)),
                            ..Default::default()
                        }
                    };
                    // Typing the sign-in password as the lock password goes back to
                    // one password for both.
                    let same_as_login = auth != AuthMode::NoPassword
                        && user
                            .password_hash
                            .as_deref()
                            .is_some_and(|h| notechest_crypto::verify_password(h, &new));
                    update.lock_hash = Some((!same_as_login).then_some(new_hash));
                    update
                }
            };
            update.rekey.card_keys.sort_by_key(|(c, _, _)| *c);
            db.update_credentials(user.id, &update)?;
            anyhow::Ok(db.user(user.id)?)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pw_busy = false;
                match result {
                    Ok(user) => {
                        window.close_dialog(cx);
                        window.push_notification(
                            Notification::success(t("settings.security.password_saved")),
                            cx,
                        );
                        // What the system keeps is the old one.
                        if biometric::is_on(&user, cx) {
                            biometric::turn_off(&user.id.to_string(), cx);
                            let name = biometric::name();
                            window.push_notification(
                                Notification::info(t_args("biometric.again", &[("name", &name)])),
                                cx,
                            );
                        }
                        AppState::refresh_user(cx, user);
                        let inputs = match which {
                            Secret::Login => [&this.current_pw, &this.new_pw, &this.confirm_pw],
                            Secret::Lock => {
                                [&this.lock_current, &this.lock_new, &this.lock_confirm]
                            }
                        };
                        for input in inputs {
                            input.update(cx, |s, cx| s.set_value("", window, cx));
                        }
                        if let Some(mode) = this.then_ask.take() {
                            this.set_auth_mode(mode, window, cx);
                        }
                    }
                    Err(e) => match which {
                        Secret::Login => this.pw_error = Some(e.to_string().into()),
                        Secret::Lock => this.lock_error = Some(e.to_string().into()),
                    },
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Switch the installation's sign-in mode (admins only).
    fn set_auth_mode(&mut self, mode: AuthMode, window: &mut Window, cx: &mut Context<Self>) {
        let current = AppState::get(cx).app.auth_mode;
        if mode == current {
            return;
        }
        self.auth_error = None;
        let live_users = self.users.len();
        if mode != AuthMode::MultiUser && live_users > 1 {
            self.auth_error = Some(t("settings.security.auth_one_user").into());
            cx.notify();
            return;
        }
        let Some(session) = AppState::session(cx).cloned() else {
            return;
        };
        // Moving between "no password" and password modes moves the lock password
        // into (or out of) the sign-in password; the secret key stays sealed under it.
        let hash = AppState::lock_password_hash(cx);
        if mode != AuthMode::NoPassword && hash.is_none() {
            self.auth_error = Some(t("settings.security.auth_needs_password").into());
            cx.notify();
            return;
        }
        let db = AppState::db(cx);
        let user_id = session.user.id;
        let to_none = mode == AuthMode::NoPassword;
        let from_none = current == AuthMode::NoPassword;
        let multi_only = mode != AuthMode::MultiUser;
        let task = cx.background_spawn(async move {
            // `self.users` loads asynchronously and may still be empty: count accounts
            // from the database before allowing a single-user mode.
            if multi_only && db.list_users()?.len() > 1 {
                return Err(anyhow::anyhow!(t("settings.security.auth_one_user")));
            }
            if to_none {
                db.set_lock_hash(user_id, hash.as_deref())?;
                db.set_password_hash(user_id, None)?;
            } else if from_none {
                lock_to_sign_in(&db, user_id, hash.as_deref())?;
            }
            anyhow::Ok(db.user(user_id)?)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(user) => {
                        AppState::refresh_user(cx, user);
                        this.set_app(cx, |a| a.auth_mode = mode);
                        window.push_notification(
                            Notification::success(t("settings.security.auth_changed")),
                            cx,
                        );
                    }
                    Err(e) => this.auth_error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn users(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let me = AppState::session(cx).map(|s| s.user.id);
        let th = cx.theme();
        let mut list = v_flex().gap(px(4.));
        for user in &self.users {
            let id = user.id;
            let is_me = Some(id) == me;
            list = list.child(
                h_flex()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(th.muted)
                    .child(
                        v_flex()
                            .child(div().child(format!(
                                "{}{}",
                                user.display_name,
                                if user.is_admin {
                                    format!(" · {}", t("settings.users.admin"))
                                } else {
                                    String::new()
                                }
                            )))
                            .child(hint(user.username.clone(), cx)),
                    )
                    .when(!is_me, |d| {
                        d.child(
                            Button::new(SharedString::from(format!("del-{id}")))
                                .fit()
                                .ghost()
                                .danger()
                                .label(t("settings.users.delete"))
                                .on_click(cx.listener(move |v, _, window, cx| {
                                    v.delete_user(id, window, cx)
                                })),
                        )
                    }),
            );
        }
        v_flex()
            .gap(px(8.))
            .child(list)
            .child(group(t("settings.users.add"), None, cx))
            .child(
                side_by_side()
                    .gap(px(8.))
                    .child(share().child(touch::input(&self.new_user)))
                    .child(share().child(touch::input(&self.new_user_pw)))
                    .child(
                        Button::new("add-user")
                            .fit()
                            .primary()
                            .label(t("settings.users.create"))
                            .on_click(cx.listener(|v, _, window, cx| v.add_user(window, cx))),
                    ),
            )
            .child(error(self.user_error.as_ref(), cx))
            .into_any_element()
    }

    fn add_user(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_user.read(cx).value().trim().to_string();
        let pw = self.new_user_pw.read(cx).value().to_string();
        if name.is_empty() || pw.chars().count() < 4 {
            self.user_error = Some(t("settings.users.invalid").into());
            cx.notify();
            return;
        }
        let db = AppState::db(cx);
        let task = cx.background_spawn(async move {
            if db.user_by_username(&name)?.is_some() {
                anyhow::bail!(t("login.error.taken"));
            }
            let hash = notechest_crypto::hash_password(&pw)?;
            db.create_user(&name, &name, Some(&hash), false)?;
            anyhow::Ok(())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        this.user_error = None;
                        this.new_user
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        this.new_user_pw
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        this.load_users(cx);
                    }
                    Err(e) => this.user_error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_user(&mut self, id: UserId, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        crate::dialogs::confirm(
            t("settings.users.delete"),
            t("settings.users.delete_body"),
            t("settings.users.delete"),
            window,
            cx,
            move |_, cx| {
                let db = AppState::db(cx);
                let task = run_db(cx, move |_| db.delete_user(id));
                let view = view.clone();
                cx.spawn(async move |cx| {
                    let _ = task.await;
                    view.update(cx, |v, cx| v.load_users(cx));
                })
                .detach();
            },
        );
    }

    /// Copies of the cards, and the files they are in.
    fn data(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let paths = AppState::get(cx).paths.clone();
        let admin = Self::is_admin(cx);
        let export = group(
            explained(t("settings.data.export"), "export"),
            Some(t("settings.data.export_hint")),
            cx,
        )
        .child(Self::export_buttons());
        let origin = match paths.origin {
            crate::paths::DataOrigin::Portable => t("settings.data.portable"),
            crate::paths::DataOrigin::Moved => t("settings.data.moved"),
            crate::paths::DataOrigin::CommandLine => t("settings.data.command_line"),
            crate::paths::DataOrigin::Standard => t("settings.data.standard"),
        };
        // Apps on a phone keep their data where nobody else can look.
        let place = if touch::PHONE {
            group(
                explained(t("settings.data.where"), "where"),
                Some(t("settings.data.phone")),
                cx,
            )
        } else {
            let mut buttons = vec![
                Button::new("open-folder")
                    .fit()
                    .outline()
                    .label(t("settings.open"))
                    .on_click(self.dispatcher(OpenDataFolder, cx))
                    .into_any_element(),
            ];
            if admin && paths.movable() {
                buttons.push(
                    Button::new("move-data")
                        .fit()
                        .outline()
                        .label(t("data_operations.move_button"))
                        .tooltip(t("data_operations.move_tooltip"))
                        .on_click(|_, window, cx| crate::data_operations::move_data(window, cx))
                        .into_any_element(),
                );
            }
            group(
                explained(t("settings.data.where"), "where"),
                Some(t("settings.data.files")),
                cx,
            )
            .child(setting_wide(
                paths.root.display().to_string(),
                Some(origin),
                buttons,
                cx,
            ))
            .when(admin, |d| {
                d.child(Self::row(
                    explained(t("settings.data.portable_copy"), "portable_copy"),
                    Some(t("settings.data.portable_copy_about")),
                    Button::new("create-portable")
                        .fit()
                        .outline()
                        .label(t("settings.data.portable_copy_make"))
                        .on_click(|_, window, cx| {
                            crate::data_operations::create_portable(window, cx)
                        }),
                    cx,
                ))
            })
        };
        let bin = group(t("nav.recycle_bin"), None, cx).child(Self::row(
            explained(t("recycle.empty"), "empty_bin"),
            Some(t("settings.data.empty_about")),
            Button::new("empty-bin")
                .fit()
                .danger()
                .label(t("settings.data.empty"))
                .on_click(self.dispatcher(EmptyRecycleBin, cx)),
            cx,
        ));
        v_flex()
            .when(admin, |d| d.child(self.backups(cx)))
            .child(export)
            .child(place)
            .child(bin)
            .into_any_element()
    }

    /// Backups of the whole collection: when, where, how many, and going back to one.
    fn backups(&self, cx: &App) -> Div {
        let local = crate::local_config::LocalPreferences::snapshot(cx);
        let usual = local.backup_directory == std::path::Path::new("backups");
        let now = Button::new("backup")
            .fit()
            .outline()
            .label(t("settings.data.backup_make"))
            .on_click(self.dispatcher(BackupNow, cx))
            .into_any_element();
        let save = Button::new("save-backup")
            .fit()
            .outline()
            .label(t("data_operations.save_copy"))
            .on_click(|_, window, cx| crate::data_operations::save_copy(window, cx))
            .into_any_element();
        group(
            t("settings.data.backups"),
            Some(t("settings.data.backups_about")),
            cx,
        )
        .child(Self::row(
            explained(t("data_operations.daily"), "daily"),
            Some(t("settings.data.daily_about")),
            Switch::new("daily-backup")
                .checked(local.daily_backup)
                .on_click(|on, _, cx| {
                    crate::local_config::LocalPreferences::change(cx, |s| s.daily_backup = *on);
                }),
            cx,
        ))
        .when(local.daily_backup, |d| {
            d.child(Self::row(
                explained(t("data_operations.retention"), "retention"),
                None,
                Self::retention_stepper(local.keep_automatic),
                cx,
            ))
        })
        .child(setting_wide(
            explained(t("settings.data.backup_now"), "backup_now"),
            local.last_result,
            std::iter::once(now).chain(touch::PHONE.then_some(save)),
            cx,
        ))
        .child(Self::row(
            explained(t("settings.data.restore"), "restore"),
            Some(t("settings.data.restore_about")),
            Button::new("restore-backup")
                .fit()
                .outline()
                .label(t("settings.data.restore_choose"))
                .on_click(|_, window, cx| crate::data_operations::restore(window, cx)),
            cx,
        ))
        // On a phone they stay with the data: it has no folders to choose.
        .when(!touch::PHONE, |d| {
            d.child(setting_wide(
                explained(t("settings.data.backup_folder"), "backup_folder"),
                Some(if usual {
                    t("settings.data.backup_folder_usual")
                } else {
                    local.backup_directory.display().to_string()
                }),
                Self::backup_folder_buttons(usual),
                cx,
            ))
        })
    }

    /// Where the backups go. `usual`: with the data, as at first.
    fn backup_folder_buttons(usual: bool) -> Vec<AnyElement> {
        let open = Button::new("open-backups")
            .fit()
            .outline()
            .label(t("settings.open"))
            .on_click(|_, window, cx| crate::data_operations::open_backup_folder(window, cx));
        let change = Button::new("backup-directory")
            .fit()
            .outline()
            .label(t("settings.data.change_folder"))
            .on_click(|_, window, cx| crate::data_operations::choose_backup_folder(window, cx));
        let mut buttons = vec![open.into_any_element(), change.into_any_element()];
        if !usual {
            let reset = Button::new("reset-backups")
                .fit()
                .outline()
                .label(t("data_operations.default_backup"))
                .on_click(|_, _, cx| {
                    crate::local_config::LocalPreferences::change(cx, |s| {
                        s.backup_directory = "backups".into()
                    })
                });
            buttons.push(reset.into_any_element());
        }
        buttons
    }

    /// − / count / + for how many automatic backups to keep.
    fn retention_stepper(keep: usize) -> Div {
        h_flex()
            .gap(px(8.))
            .child(
                Button::new("retention-minus")
                    .fit()
                    .outline()
                    .label("−")
                    .on_click(|_, _, cx| {
                        crate::local_config::LocalPreferences::change(cx, |s| {
                            s.keep_automatic = s.keep_automatic.saturating_sub(1).max(1)
                        });
                    }),
            )
            .child(div().child(keep.to_string()))
            .child(
                Button::new("retention-plus")
                    .fit()
                    .outline()
                    .label("+")
                    .on_click(|_, _, cx| {
                        crate::local_config::LocalPreferences::change(cx, |s| {
                            s.keep_automatic = s.keep_automatic.saturating_add(1).min(1000)
                        });
                    }),
            )
    }

    /// One button per export format, each exporting every card.
    fn export_buttons() -> Div {
        h_flex()
            .flex_wrap()
            .gap(px(8.))
            .pt(px(4.))
            .child(
                Button::new("export-md")
                    .fit()
                    .outline()
                    .label(t("export.markdown"))
                    .on_click(|_, window, cx| {
                        export_all(crate::export::Format::Markdown, window, cx)
                    }),
            )
            .child(
                Button::new("export-html")
                    .fit()
                    .outline()
                    .label(t("export.html"))
                    .on_click(|_, window, cx| export_all(crate::export::Format::Html, window, cx)),
            )
            .child(
                Button::new("export-pdf")
                    .fit()
                    .outline()
                    .label(t("export.pdf"))
                    .on_click(|_, window, cx| export_all(crate::export::Format::Pdf, window, cx)),
            )
            .child(
                Button::new("export-json")
                    .fit()
                    .outline()
                    .label(t("export.json"))
                    .on_click(|_, window, cx| export_all(crate::export::Format::Json, window, cx)),
            )
    }
}

fn export_all(format: crate::export::Format, window: &mut Window, cx: &mut App) {
    if let Some(owner) = AppState::session(cx).map(|s| s.user.id) {
        crate::export::export_all(owner, format, window, cx);
    }
}

fn language_name(code: &str) -> String {
    notechest_i18n::language_name(code)
}

/// A titled group of sidebar entries: (section, icon, label).
type NavGroup = (String, Vec<(Tab_, IconName, String)>);

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let multi_admin =
            AppState::get(cx).app.auth_mode == AuthMode::MultiUser && Self::is_admin(cx);
        // Sections grouped in a sidebar, so new settings get a place without crowding.
        let mut groups: Vec<NavGroup> = vec![
            (
                t("settings.group.app"),
                vec![
                    (Tab_::General, IconName::Settings, t("settings.tab.general")),
                    (
                        Tab_::Editor,
                        IconName::NotebookPen,
                        t("settings.tab.editor"),
                    ),
                ],
            ),
            (
                t("settings.group.privacy"),
                vec![(Tab_::Security, IconName::Lock, t("settings.tab.security"))],
            ),
            (
                t("settings.group.ai"),
                vec![
                    (
                        Tab_::AiServices,
                        IconName::Sparkles,
                        t("settings.tab.ai_services"),
                    ),
                    (
                        Tab_::AiAssistant,
                        IconName::Bot,
                        t("settings.tab.ai_assistant"),
                    ),
                ]
                .into_iter()
                // Other programs of the same computer: a phone has none.
                .chain(
                    (!touch::PHONE).then(|| (Tab_::Mcp, IconName::KeyRound, t("settings.tab.mcp"))),
                )
                .collect(),
            ),
            (
                t("settings.group.cards"),
                vec![
                    (Tab_::Sync, IconName::ArrowDownUp, t("settings.tab.sync")),
                    (Tab_::Data, IconName::Inbox, t("settings.tab.backups")),
                ],
            ),
        ];
        if notechest_telemetry::available() {
            groups[1].1.push((
                Tab_::Diagnostics,
                IconName::Info,
                t("settings.tab.diagnostics"),
            ));
        }
        if multi_admin {
            groups[1]
                .1
                .push((Tab_::Users, IconName::Users, t("settings.tab.users")));
        }
        let th = cx.theme();
        let narrow = touch::compact();
        let mut nav = v_flex()
            .id("settings-nav")
            .map(|d| {
                if narrow {
                    d.size_full().px(px(8.)).overflow_y_scroll()
                } else {
                    d.w(px(210.))
                        .flex_shrink_0()
                        .h_full()
                        .pr(px(10.))
                        .border_r_1()
                }
            })
            .py(px(6.))
            .gap(px(2.))
            .border_color(th.border);
        let mut title = String::new();
        for (group, items) in groups {
            nav = nav.child(
                div()
                    .px(px(10.))
                    .pt(px(10.))
                    .pb(px(2.))
                    .text_size(touch::text(11.))
                    .text_color(th.muted_foreground)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(group),
            );
            for (tab, icon, label) in items {
                let active = self.tab == tab;
                if active {
                    title = label.clone();
                }
                nav = nav.child(
                    h_flex()
                        .id(SharedString::from(format!("nav-{label}")))
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .when(touch::touch(), |d| d.min_h(px(touch::TOUCH)))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(if narrow { 15. } else { 13. }))
                        .when(active && !narrow, |d| {
                            d.bg(th.accent).font_weight(gpui_kit::FontWeight::MEDIUM)
                        })
                        .hover(|d| d.bg(th.accent.opacity(0.6)))
                        .child(
                            gpui_kit::component::Icon::new(icon)
                                .size_4()
                                .text_color(th.muted_foreground),
                        )
                        .child(label)
                        .on_click(cx.listener(move |v, _, window, cx| v.select(tab, window, cx))),
                );
            }
        }
        if narrow && !self.inside {
            return screen(t("settings.title"), nav, cx).into_any_element();
        }
        let body = match self.tab {
            Tab_::General => self.general(cx),
            Tab_::Editor => self.editor(cx),
            Tab_::Security => self.security(cx),
            Tab_::Diagnostics => crate::telemetry::settings_section(cx),
            Tab_::Users => self.users(cx),
            Tab_::AiServices | Tab_::AiAssistant | Tab_::Mcp => self.ai.clone().into_any_element(),
            Tab_::Sync => self.sync.clone().into_any_element(),
            Tab_::Data => self.data(cx),
        };
        if narrow {
            let body = div()
                .id("settings-body")
                .track_scroll(&self.scroll)
                .size_full()
                .overflow_y_scroll()
                .px(px(16.))
                .pt(px(8.))
                .pb(px(24.))
                .child(body);
            return screen(title, reveal(&self.scroll, body), cx).into_any_element();
        }
        let height = (window.viewport_size().height * 0.8).clamp(px(420.), px(760.));
        h_flex()
            .h(height)
            .items_start()
            .gap(px(18.))
            .child(nav)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .id("settings-body")
                            .track_scroll(&self.scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pr(px(8.))
                            .child(body),
                    ),
            )
            .into_any_element()
    }
}
