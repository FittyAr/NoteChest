//! Sign-in, registration and session unlock.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, img, px,
};
use notechest_core::{AuthMode, User};
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::{t, t_args};

use zeroize::Zeroizing;

use crate::biometric::{self, Need, Refusal};
use crate::reveal::centered;
use crate::state::{AppState, Session};
use crate::widgets::{error, field};

pub enum LoginEvent {
    SignedIn(Session),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    SignIn,
    Register,
}

pub struct LoginView {
    mode: Mode,
    /// Set when unlocking a locked session: only the password is asked.
    locked_user: Option<User>,
    username: Entity<InputState>,
    display_name: Entity<InputState>,
    password: Entity<InputState>,
    confirm: Entity<InputState>,
    error: Option<SharedString>,
    scroll: gpui_kit::ScrollHandle,
    busy: bool,
    /// The system waits for a finger or a face.
    asking: bool,
    /// Which time it is asked: the answer to an earlier one does not count.
    question: usize,
    /// It was asked for without the user saying so. Once is enough.
    offered: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<LoginEvent> for LoginView {}

impl LoginView {
    pub fn new(locked_user: Option<User>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let make =
            |placeholder: String, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .masked(masked)
                })
            };
        let username = make(t("login.username"), false, window, cx);
        let display_name = make(t("login.display_name"), false, window, cx);
        let password = make(t("login.password"), true, window, cx);
        let confirm = make(t("login.confirm"), true, window, cx);
        let mut subs = Vec::new();
        for input in [&username, &password, &confirm] {
            subs.push(cx.subscribe_in(
                input,
                window,
                |this, input, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        let password = this.password.read(cx);
                        if *input == this.username && password.value().is_empty() {
                            password.focus_handle(cx).focus(window, cx);
                            return;
                        }
                        this.submit(window, cx);
                    }
                },
            ));
        }
        let multi = AppState::get(cx).app.auth_mode == AuthMode::MultiUser;
        let focus = if multi && locked_user.is_none() {
            username.focus_handle(cx)
        } else {
            password.focus_handle(cx)
        };
        // The keyboard of a phone would cover the button that asks for the finger again.
        if crate::host::get().is_none() || !biometric::expected(locked_user.as_ref(), "", cx) {
            focus.focus(window, cx);
        }
        let mut this = Self {
            mode: Mode::SignIn,
            locked_user,
            username,
            display_name,
            password,
            confirm,
            error: None,
            scroll: gpui_kit::ScrollHandle::new(),
            busy: false,
            asking: false,
            question: 0,
            offered: false,
            _subs: subs,
        };
        biometric::look(cx).detach();
        if window.is_window_active() {
            this.offer(cx);
        }
        this
    }

    /// Who may use a fingerprint or a face now.
    fn who(&self, cx: &App) -> Option<(String, String)> {
        (self.mode == Mode::SignIn)
            .then(|| biometric::who(self.locked_user.as_ref(), &self.typed_name(cx), cx))
            .flatten()
    }

    /// Why a fingerprint or a face is not asked for any more.
    fn lost(&self, cx: &App) -> Option<SharedString> {
        (self.mode == Mode::SignIn)
            .then(|| biometric::lost(self.locked_user.as_ref(), &self.typed_name(cx), cx))
            .flatten()
            .map(Into::into)
    }

    /// Empty where no name is asked for.
    fn typed_name(&self, cx: &App) -> String {
        if AppState::get(cx).app.auth_mode == AuthMode::MultiUser {
            self.username.read(cx).value().trim().to_owned()
        } else {
            String::new()
        }
    }

    /// On a phone, ask for the finger right away. A computer may have nobody in front.
    pub fn offer(&mut self, cx: &mut Context<Self>) {
        if crate::host::get().is_none() || self.offered || self.asking {
            return;
        }
        let ready = biometric::look(cx);
        cx.spawn(async move |this, cx| {
            ready.await;
            let _ = this.update(cx, |this, cx| {
                if !this.offered && this.who(cx).is_some() {
                    this.offered = true;
                    this.ask(cx);
                }
            });
        })
        .detach();
    }

    /// Sign in with a fingerprint or a face. On a phone it can be asked again while it is being
    /// asked: the button can only be reached if the dialog of the system is gone.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let waits = self.asking && crate::host::get().is_none();
        let Some((id, name)) = self.who(cx).filter(|_| !waits && !self.busy) else {
            return;
        };
        self.asking = true;
        self.question += 1;
        let question = self.question;
        self.error = None;
        cx.notify();
        let task = biometric::ask(id.clone(), Need::SignIn, cx);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.question != question {
                    return;
                }
                this.asking = false;
                match result {
                    Ok(passwords) => this.check(name, passwords, Some(id), cx),
                    Err(e) => this.error = biometric::refused(&id, &e, cx).map(Into::into),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let username = self.username.read(cx).value().trim().to_string();
        let password = Zeroizing::new(self.password.read(cx).value().to_string());
        let confirm = Zeroizing::new(self.confirm.read(cx).value().to_string());
        if self.mode == Mode::Register {
            if username.is_empty() {
                self.error = Some(t("wizard.error.username").into());
                cx.notify();
                return;
            }
            if password.chars().count() < 4 {
                self.error = Some(t("wizard.error.password_short").into());
                cx.notify();
                return;
            }
            if *password != *confirm {
                self.error = Some(t("wizard.error.password_mismatch").into());
                cx.notify();
                return;
            }
        }
        self.check(username, vec![password], None, cx);
    }

    /// Sign in with the first of these passwords that is right. `biometric` is the id of the user
    /// they were kept for, if the system gave them back.
    fn check(
        &mut self,
        username: String,
        passwords: Vec<Zeroizing<String>>,
        biometric: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let db = AppState::db(cx);
        let auth = AppState::get(cx).app.auth_mode;
        let display = self.display_name.read(cx).value().trim().to_string();
        let mode = self.mode;
        let locked = self.locked_user.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        let settings_db = db.clone();
        let task = cx.background_spawn(async move {
            let authenticate = move || -> anyhow::Result<Option<(User, Zeroizing<String>)>> {
                let user = match (mode, locked) {
                    (_, Some(user)) => Some(user),
                    (Mode::Register, None) => {
                        if db.user_by_username(&username)?.is_some() {
                            return Err(anyhow::anyhow!(t("login.error.taken")));
                        }
                        let password = passwords.into_iter().next().unwrap_or_default();
                        let hash = notechest_crypto::hash_password(&password)?;
                        let display = if display.is_empty() {
                            username.clone()
                        } else {
                            display
                        };
                        let user = db.create_user(&username, &display, Some(&hash), false)?;
                        return Ok(Some((user, password)));
                    }
                    (Mode::SignIn, None) if auth == AuthMode::MultiUser => {
                        db.user_by_username(&username)?
                    }
                    // Single-user: the only account.
                    (Mode::SignIn, None) => db.list_users()?.into_iter().next(),
                };
                let Some(user) = user else {
                    return Ok(None);
                };
                let right = match &user.password_hash {
                    Some(hash) => biometric::right(passwords, hash),
                    None => Some(passwords.into_iter().next().unwrap_or_default()),
                };
                Ok(right.map(|password| (user, password)))
            };
            // Settings are read here too, so the UI thread never touches the database.
            let Some((mut user, password)) = authenticate()? else {
                return anyhow::Ok(None);
            };
            // When locks use the sign-in password, this is the moment to give users
            // from older versions a key pair (needed to receive shared encrypted cards).
            if user.lock_hash.is_none()
                && user.password_hash.is_some()
                && let Ok(Some(updated)) = crate::locks::ensure_keys(&settings_db, &user, &password)
            {
                user = updated;
            }
            let settings = settings_db.user_settings(user.id)?;
            Ok(Some((Session { user, settings }, password)))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Some((session, password))) => {
                        biometric::cancel();
                        biometric::typed(&session.user, Need::SignIn, &password, cx);
                        cx.emit(LoginEvent::SignedIn(session));
                    }
                    // The password was changed, here or on another device.
                    Ok(None) if let Some(id) = &biometric => {
                        this.error = biometric::refused(id, &Refusal::Changed, cx).map(Into::into);
                    }
                    Ok(None) => this.error = Some(t("login.error.invalid").into()),
                    Err(e) => this.error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for LoginView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app = AppState::get(cx).app.clone();
        let multi = app.auth_mode == AuthMode::MultiUser;
        let registering = self.mode == Mode::Register;
        let problem = self.error.clone().or_else(|| self.lost(cx));
        let th = cx.theme();
        let title = match (&self.locked_user, registering) {
            (Some(u), _) => t_args("login.locked_title", &[("name", &u.display_name)]),
            (None, true) => t("login.register_title"),
            (None, false) => t("login.title"),
        };
        let mut form = v_flex().gap(px(12.)).w_full();
        if multi && self.locked_user.is_none() {
            form = form.child(field(t("login.username"), touch::input(&self.username), cx));
        }
        if registering {
            form = form.child(field(
                t("login.display_name"),
                touch::input(&self.display_name),
                cx,
            ));
        }
        form = form.child(field(
            t("login.password"),
            touch::input(&self.password).mask_toggle(),
            cx,
        ));
        if registering {
            form = form.child(field(
                t("login.confirm"),
                touch::input(&self.confirm).mask_toggle(),
                cx,
            ));
        }
        div()
            .size_full()
            .bg(th.background)
            .text_color(th.foreground)
            .child(centered(
                &self.scroll,
                v_flex()
                    .w(px(360.))
                    .max_w_full()
                    .gap(px(16.))
                    .items_center()
                    .p(px(28.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(th.border)
                    .bg(th.popover)
                    .child(img("notechest/logo.png").size(px(84.)))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(form)
                    .child(error(problem.as_ref(), cx))
                    .child(
                        Button::new("login-submit")
                            .fit_from(Size::Medium)
                            .w_full()
                            .primary()
                            .loading(self.busy)
                            .label(if registering {
                                t("login.create")
                            } else if self.locked_user.is_some() {
                                t("login.unlock")
                            } else {
                                t("login.sign_in")
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    )
                    .when(self.who(cx).is_some(), |d| {
                        d.child(
                            Button::new("login-biometric")
                                .fit_from(Size::Medium)
                                .w_full()
                                .outline()
                                .icon(IconName::FingerprintPattern)
                                .loading(self.asking && crate::host::get().is_none())
                                .label(biometric::button(self.asking))
                                .on_click(cx.listener(|this, _, _, cx| this.ask(cx))),
                        )
                    })
                    .when(
                        multi && app.allow_registration && self.locked_user.is_none(),
                        |d| {
                            d.child(
                                h_flex().child(
                                    Button::new("login-toggle")
                                        .fit_from(Size::Medium)
                                        .ghost()
                                        .label(if registering {
                                            t("login.have_account")
                                        } else {
                                            t("login.need_account")
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mode = if this.mode == Mode::SignIn {
                                                Mode::Register
                                            } else {
                                                Mode::SignIn
                                            };
                                            this.error = None;
                                            cx.notify();
                                        })),
                                ),
                            )
                        },
                    ),
            ))
    }
}
