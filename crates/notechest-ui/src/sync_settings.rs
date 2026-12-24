//! Settings → Sync.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Div, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions,
    Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use notechest_devices::{
    CHECKED, Entered, Net, Phase, WORDS, Where, contact_text, internet_state, matches,
    words_to_check,
};
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::{t, t_args};
use notechest_sync::RecoveryPhrase;
use notechest_transport::Internet;
use zeroize::Zeroizing;

use crate::local_config::LocalPreferences;
use crate::sync;
use crate::sync_lan;
use crate::vpn::WhenOff;
use crate::widgets::{
    error, explained, field, group, hint, relative_time, setting, setting_wide, state,
};

/// Where the user is in setting up.
enum Step {
    None,
    /// Writing down the phrase of a new vault.
    Phrase(RecoveryPhrase),
    /// Entering some of its words (their positions).
    Check(RecoveryPhrase, [usize; CHECKED]),
    Join,
    /// Entering the code another device shows.
    Link,
    /// Saying which server to use, and what for.
    Dav(DavFor),
    /// Saying how to find devices in other networks.
    Internet,
}

enum DavFor {
    /// Starting a vault with this phrase.
    Create(RecoveryPhrase),
    /// Joining the vault of this phrase.
    Join(RecoveryPhrase),
    /// One more place for the vault in use, or changes to it.
    Use,
}

/// Where a new vault goes.
enum Place {
    Folder,
    Server,
    Lan,
}

pub struct SyncSettings {
    step: Step,
    checks: [Entity<InputState>; CHECKED],
    phrase: Entity<InputState>,
    code: Entity<InputState>,
    address: Entity<InputState>,
    server: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    relay: Entity<InputState>,
    token: Entity<InputState>,
    error: Option<SharedString>,
    /// Takes the focus when the field that had it goes away; without it, Escape would not
    /// close Settings.
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

/// Put what is typed in `input` in the form it should have, without moving the cursor.
/// Keyboards of phones add capitals even where they are asked not to. On a computer it is done
/// as it arrives; on a phone when the field is left, because a change in the middle of the
/// typing starts the keyboard over and the next letter is lost.
fn tidy(
    input: &Entity<InputState>,
    form: impl Fn(&str) -> String + 'static,
    window: &mut Window,
    cx: &mut Context<SyncSettings>,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |_, input, ev: &InputEvent, window, cx| {
            let now = if touch::PHONE {
                matches!(ev, InputEvent::Blur)
            } else {
                matches!(ev, InputEvent::Change)
            };
            if !now {
                return;
            }
            input.update(cx, |input, cx| {
                let typed = Zeroizing::new(input.value().to_string());
                let tidied = Zeroizing::new(form(&typed));
                if *typed == *tidied {
                    return;
                }
                let at = input.cursor();
                let at = if at >= typed.len() {
                    tidied.len()
                } else {
                    typed
                        .get(..at)
                        .map_or(0, |t| form(t).len())
                        .min(tidied.len())
                };
                input.set_value(tidied.to_string(), window, cx);
                input.set_selected_range(at..at, cx);
            });
        },
    )
}

/// Codes are shown in capitals. An invitation holds one, but it is not one: it stays.
fn tidy_code(text: &str) -> String {
    let short = text.chars().count() <= 24;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c.is_whitespace();
    if short && text.chars().all(plain) {
        text.to_ascii_uppercase()
    } else {
        text.to_owned()
    }
}

impl SyncSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // None of these is prose: a keyboard should not correct them or add capitals. Some do
        // anyway, so what they bring is also put in the right form (see `tidy`).
        let exact = |window: &mut Window, cx: &mut Context<InputState>| {
            InputState::new(window, cx)
                .autocorrect(false)
                .autocapitalize(gpui_kit::Autocapitalize::None)
        };
        let checks: [_; CHECKED] = std::array::from_fn(|_| cx.new(|cx| exact(window, cx)));
        let phrase = cx.new(|cx| exact(window, cx).placeholder(t("sync.phrase.enter")));
        let code = cx.new(|cx| exact(window, cx).placeholder("XXXX-XXXX-XXXX-XXXX"));
        let mut subs: Vec<_> = checks
            .iter()
            .chain([&phrase])
            .map(|input| tidy(input, |text| text.to_lowercase(), window, cx))
            .collect();
        subs.push(tidy(&code, tidy_code, window, cx));
        Self {
            step: Step::None,
            checks,
            phrase,
            code,
            _subs: subs,
            address: cx.new(|cx| exact(window, cx).placeholder("192.168.1.20")),
            server: cx.new(|cx| exact(window, cx).placeholder("https://cloud.example")),
            user: cx.new(|cx| exact(window, cx)),
            password: cx.new(|cx| InputState::new(window, cx).masked(true)),
            relay: cx.new(|cx| exact(window, cx).placeholder("https://relay.example")),
            token: cx.new(|cx| InputState::new(window, cx).masked(true)),
            error: None,
            focus: cx.focus_handle(),
        }
    }

    fn go(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        self.error = None;
        sync::forget_setup_error(cx);
        for input in self.checks.iter().chain([
            &self.phrase,
            &self.code,
            &self.address,
            &self.server,
            &self.user,
            &self.password,
            &self.relay,
            &self.token,
        ]) {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        match self.step {
            Step::Join => self.phrase.focus_handle(cx).focus(window, cx),
            Step::Link => self.code.focus_handle(cx).focus(window, cx),
            Step::Dav(_) => {
                if let Some((address, user)) = sync::dav(cx) {
                    self.server
                        .update(cx, |s, cx| s.set_value(address, window, cx));
                    self.user.update(cx, |s, cx| s.set_value(user, window, cx));
                    self.password.focus_handle(cx).focus(window, cx);
                } else {
                    self.server.focus_handle(cx).focus(window, cx);
                }
            }
            Step::Internet => {
                if let Some(relay) = sync::relay(cx) {
                    self.relay
                        .update(cx, |s, cx| s.set_value(relay, window, cx));
                }
                self.relay.focus_handle(cx).focus(window, cx);
            }
            Step::Check(..) => self.checks[0].focus_handle(cx).focus(window, cx),
            _ => self.focus.focus(window, cx),
        }
        cx.notify();
    }

    /// Leave the step of the setup that is open; `false` if none is.
    pub(crate) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.step, Step::None) {
            return false;
        }
        self.go(Step::None, window, cx);
        true
    }

    fn set_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match RecoveryPhrase::generate() {
            Ok(phrase) => self.go(Step::Phrase(phrase), window, cx),
            Err(e) => {
                self.error = Some(e.to_string().into());
                cx.notify();
            }
        }
    }

    fn typed_phrase(&mut self, cx: &mut Context<Self>) -> Option<RecoveryPhrase> {
        let typed = Zeroizing::new(self.phrase.read(cx).value().to_string());
        let phrase = RecoveryPhrase::parse(&typed).ok();
        self.error = phrase.is_none().then(|| t("sync.phrase.invalid").into());
        cx.notify();
        phrase
    }

    /// Ask for the folder and start or join with `phrase`.
    fn finish(
        &mut self,
        phrase: RecoveryPhrase,
        join: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().downgrade();
        choose_folder(window, cx, move |path, window, cx| {
            let at = Where::Folder(path);
            let after = move |ok: bool, window: &mut Window, cx: &mut App| {
                if ok {
                    let _ = view.update(cx, |v, cx| v.go(Step::None, window, cx));
                }
            };
            if join {
                sync::join(phrase, at, window, cx, after);
            } else {
                sync::create(phrase, at, window, cx, after);
            }
        });
    }

    /// Go on with the chosen place if the words are right.
    fn check(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Check(phrase, asked) = &self.step else {
            return;
        };
        let typed = std::array::from_fn(|i| self.checks[i].read(cx).value().to_string());
        if phrase.words().is_ok_and(|w| matches(&w, asked, &typed)) {
            self.error = None;
            let phrase = phrase.clone();
            match place {
                Place::Folder => self.finish(phrase, false, window, cx),
                Place::Server => self.go(Step::Dav(DavFor::Create(phrase)), window, cx),
                Place::Lan => {
                    let done = self.done(cx);
                    sync::create_for_lan(phrase, window, cx, done);
                }
            }
        } else {
            self.error = Some(t("sync.phrase.wrong_word").into());
        }
        cx.notify();
    }

    /// Back to the start when a step of the setup ends well.
    fn done(&self, cx: &Context<Self>) -> impl FnOnce(bool, &mut Window, &mut App) + 'static {
        let view = cx.entity().downgrade();
        move |ok, window, cx| {
            if ok {
                let _ = view.update(cx, |v, cx| v.go(Step::None, window, cx));
            }
        }
    }

    fn link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let code = Zeroizing::new(self.code.read(cx).value().to_string());
        match Entered::parse(&code, &self.address.read(cx).value()) {
            Err(text) => self.error = Some(text.into()),
            Ok(entered) => {
                let done = self.done(cx);
                sync_lan::link(entered, window, cx, done);
            }
        }
        cx.notify();
    }

    /// Use the server of the form. Without encryption, only if the user accepts it.
    fn use_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        let address = self.server.read(cx).value().trim().to_owned();
        let empty = |input: &Entity<InputState>| input.read(cx).value().trim().is_empty();
        if address.is_empty() || empty(&self.user) || empty(&self.password) {
            self.error = Some(t("sync.dav.incomplete").into());
            return;
        }
        if !notechest_transport::is_unencrypted(&address) {
            self.connect_server(window, cx);
            return;
        }
        let view = cx.entity().downgrade();
        crate::dialogs::confirm(
            t("sync.dav.unencrypted"),
            t("sync.dav.unencrypted_confirm"),
            t("sync.dav.unencrypted_ok"),
            window,
            cx,
            move |window, cx| {
                let _ = view.update(cx, |v, cx| v.connect_server(window, cx));
            },
        );
    }

    fn connect_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Dav(what) = &self.step else {
            return;
        };
        let at = Where::Dav {
            address: self.server.read(cx).value().trim().to_owned(),
            user: self.user.read(cx).value().trim().to_owned(),
            password: Zeroizing::new(self.password.read(cx).value().to_string()),
        };
        let done = self.done(cx);
        match what {
            DavFor::Create(phrase) => sync::create(phrase.clone(), at, window, cx, done),
            DavFor::Join(phrase) => sync::join(phrase.clone(), at, window, cx, done),
            DavFor::Use => sync::change(at, window, cx, done),
        }
    }

    fn render_server(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(hint(t("sync.dav.body"), cx))
            .child(field(t("sync.dav.address"), touch::input(&self.server), cx))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(field(
                        t("sync.dav.user"),
                        touch::input(&self.user),
                        cx,
                    )))
                    .child(div().flex_1().child(field(
                        t("sync.dav.password"),
                        touch::input(&self.password).mask_toggle(),
                        cx,
                    ))),
            )
            .child(hint(t("sync.dav.password_hint"), cx))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("sync-server-now")
                            .fit()
                            .primary()
                            .loading(busy)
                            .label(t("sync.dav.connect"))
                            .on_click(cx.listener(|v, _, window, cx| v.use_server(window, cx))),
                    )
                    .child(self.cancel(cx).disabled(busy)),
            )
    }

    fn use_internet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        let internet = Internet {
            relay: Some(self.relay.read(cx).value().to_string()),
            token: Some(Zeroizing::new(
                self.token.read(cx).value().trim().to_owned(),
            )),
        };
        let done = self.done(cx);
        sync::use_internet(Some(internet), window, cx, done);
    }

    fn render_internet_form(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(state(
                IconName::TriangleAlert,
                false,
                t("sync.internet.experimental_body"),
                cx,
            ))
            .child(hint(t("sync.internet.body"), cx))
            .child(field(
                explained(t("sync.internet.relay"), "relay"),
                touch::input(&self.relay),
                cx,
            ))
            .child(field(
                explained(t("sync.internet.token"), "relay_key"),
                touch::input(&self.token).mask_toggle(),
                cx,
            ))
            .child(hint(t("sync.internet.no_relay"), cx))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("sync-internet-now")
                            .fit()
                            .primary()
                            .loading(busy)
                            .label(t("sync.internet.connect"))
                            .on_click(cx.listener(|v, _, window, cx| v.use_internet(window, cx))),
                    )
                    .child(self.cancel(cx).disabled(busy)),
            )
    }

    /// Only for a device that already takes part in the local network.
    fn render_internet(net: &Net, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let used = net.is_far();
        let set_up = Button::new("sync-internet")
            .fit()
            .outline()
            .label(t(if used { "sync.change" } else { "sync.use" }))
            .on_click(cx.listener(|v, _, window, cx| v.go(Step::Internet, window, cx)));
        let stop = Button::new("sync-internet-off")
            .fit()
            .outline()
            .disabled(busy)
            .label(t("sync.stop_using"))
            .on_click(|_, window, cx| sync::use_internet(None, window, cx, |_, _, _| {}));
        setting_wide(
            explained(t("sync.internet.title"), "sync_internet").experimental(),
            Some(internet_state(net)),
            std::iter::once(set_up.into_any_element()).chain(used.then(|| stop.into_any_element())),
            cx,
        )
    }

    fn render_link(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(hint(t("sync.lan.link_body"), cx))
            .child(field(t("sync.lan.code"), touch::input(&self.code), cx))
            .child(field(
                t("sync.lan.address"),
                touch::input(&self.address),
                cx,
            ))
            .when(busy, |d| d.child(hint(t("sync.lan.linking"), cx)))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("sync-link-now")
                            .fit()
                            .primary()
                            .loading(busy)
                            .label(t("sync.lan.link_button"))
                            .on_click(cx.listener(|v, _, window, cx| v.link(window, cx))),
                    )
                    .child(self.cancel(cx).disabled(busy)),
            )
    }

    fn link_button(cx: &mut Context<Self>) -> Button {
        Button::new("sync-link")
            .fit()
            .outline()
            .label(t("sync.lan.enter_code"))
            .on_click(cx.listener(|v, _, window, cx| v.go(Step::Link, window, cx)))
    }

    fn cancel(&self, cx: &Context<Self>) -> Button {
        Button::new("sync-cancel")
            .fit()
            .ghost()
            .label(t("common.cancel"))
            .on_click(cx.listener(|v, _, window, cx| v.go(Step::None, window, cx)))
    }

    fn render_phrase(phrase: &RecoveryPhrase, cx: &App) -> Div {
        let words = phrase.words().unwrap_or_default();
        let th = cx.theme();
        let words: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
        let mut grid = h_flex()
            .gap(px(12.))
            .items_start()
            .p(px(12.))
            .rounded(px(6.))
            .bg(th.muted);
        // Four columns of the longest words are wider than a phone.
        let rows = WORDS / if touch::compact() { 3 } else { 4 };
        for (c, column) in words.chunks(rows).enumerate() {
            let mut list = v_flex().flex_1().gap(px(4.));
            for (i, word) in column.iter().enumerate() {
                list = list.child(
                    h_flex()
                        .gap(px(6.))
                        .text_size(touch::text(13.))
                        .child(
                            div()
                                .w(px(20.))
                                .text_color(th.muted_foreground)
                                .child((c * rows + i + 1).to_string()),
                        )
                        .child(word.clone()),
                );
            }
            grid = grid.child(list);
        }
        grid
    }

    fn render_off(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        let row = || h_flex().gap(px(8.)).pt(px(4.)).flex_wrap();
        match &self.step {
            Step::None => v_flex()
                .child(state(IconName::Info, false, t("sync.now_off"), cx))
                .child(
                    group(
                        t("sync.start"),
                        Some(t(if touch::PHONE {
                            "sync.intro_phone"
                        } else {
                            "sync.intro"
                        })),
                        cx,
                    )
                    .child(setting(
                        explained(t("sync.first"), "sync_first"),
                        Some(t("sync.first_about")),
                        Button::new("sync-set-up")
                            .fit()
                            .primary()
                            .label(t("sync.set_up"))
                            .on_click(cx.listener(|v, _, window, cx| v.set_up(window, cx))),
                        cx,
                    ))
                    .child(setting(
                        explained(t("sync.another"), "sync_another"),
                        Some(t("sync.another_about")),
                        Self::link_button(cx),
                        cx,
                    ))
                    .child(setting(
                        explained(t("sync.with_phrase"), "sync_phrase"),
                        Some(t("sync.with_phrase_about")),
                        Button::new("sync-join")
                            .fit()
                            .outline()
                            .label(t("sync.enter_phrase"))
                            .on_click(cx.listener(|v, _, window, cx| v.go(Step::Join, window, cx))),
                        cx,
                    )),
                )
                .child(group(t("sync.what"), Some(t("sync.scope")), cx)),
            Step::Phrase(phrase) => {
                let copied = phrase.clone();
                v_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(touch::text(13.))
                            .child(t("sync.phrase.title")),
                    )
                    .child(hint(t("sync.phrase.body"), cx))
                    .child(Self::render_phrase(phrase, cx))
                    .child(
                        row()
                            .child(
                                Button::new("sync-written")
                                    .fit()
                                    .primary()
                                    .label(t("sync.phrase.written"))
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        if let Step::Phrase(phrase) = &v.step {
                                            let bytes = *uuid::Uuid::now_v7().as_bytes();
                                            let asked =
                                                words_to_check([bytes[13], bytes[14], bytes[15]]);
                                            let step = Step::Check(phrase.clone(), asked);
                                            v.go(step, window, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new("sync-copy")
                                    .fit()
                                    .outline()
                                    .label(t("sync.phrase.copy"))
                                    .on_click(move |_, _, cx| {
                                        if let Ok(words) = copied.words() {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                words.to_string(),
                                            ));
                                        }
                                    }),
                            )
                            .child(self.cancel(cx)),
                    )
            }
            Step::Check(_, asked) => {
                let narrow = touch::compact();
                let mut inputs = if narrow { v_flex() } else { h_flex() }.gap(px(8.));
                for (input, i) in self.checks.iter().zip(asked) {
                    let label = t_args("sync.phrase.word", &[("n", &(i + 1).to_string())]);
                    let part = if narrow {
                        div().w_full()
                    } else {
                        div().flex_1()
                    };
                    inputs = inputs.child(part.child(field(label, touch::input(input), cx)));
                }
                v_flex()
                    .gap(px(8.))
                    .child(hint(t("sync.phrase.check"), cx))
                    .child(inputs)
                    // Next to the words, not after everything else.
                    .child(error(self.error.as_ref(), cx))
                    .child({
                        let place = |id, key: &str, help, place: fn() -> Place| {
                            setting(
                                explained(t(&format!("sync.place.{key}")), help),
                                Some(t(&format!("sync.place.{key}_about"))),
                                Button::new(id)
                                    .fit()
                                    .outline()
                                    .disabled(busy)
                                    .label(t("sync.start_here"))
                                    .on_click(cx.listener(move |v, _, window, cx| {
                                        v.check(place(), window, cx)
                                    })),
                                cx,
                            )
                        };
                        group(t("sync.place.title"), Some(t("sync.place.about")), cx)
                            .child(place("sync-finish-lan", "lan", "sync_devices", || {
                                Place::Lan
                            }))
                            // A phone gives no folders to apps, only files one by one.
                            .when(!touch::PHONE, |d| {
                                d.child(place("sync-finish", "folder", "sync_folder", || {
                                    Place::Folder
                                }))
                            })
                            .child(place("sync-finish-server", "server", "sync_server", || {
                                Place::Server
                            }))
                    })
                    .child(row().child(self.cancel(cx)))
            }
            Step::Link => self.render_link(busy, cx),
            Step::Dav(_) => self.render_server(busy, cx),
            Step::Internet => self.render_internet_form(busy, cx),
            Step::Join => v_flex()
                .gap(px(8.))
                .child(hint(t("sync.join_body"), cx))
                .child(touch::input(&self.phrase))
                .child(
                    row()
                        .when(!touch::PHONE, |d| {
                            d.child(
                                Button::new("sync-join-now")
                                    .fit()
                                    .primary()
                                    .loading(busy)
                                    .label(t("sync.join_button"))
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        if let Some(phrase) = v.typed_phrase(cx) {
                                            v.finish(phrase, true, window, cx);
                                        }
                                    })),
                            )
                        })
                        .child(
                            Button::new("sync-join-server")
                                .fit()
                                .primary()
                                .disabled(busy)
                                .label(t("sync.dav.join"))
                                .on_click(cx.listener(|v, _, window, cx| {
                                    if let Some(phrase) = v.typed_phrase(cx) {
                                        v.go(Step::Dav(DavFor::Join(phrase)), window, cx);
                                    }
                                })),
                        )
                        .child(self.cancel(cx)),
                ),
        }
    }

    fn render_no_key(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(hint(t("sync.need_key"), cx))
            .child(touch::input(&self.phrase))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("sync-unlock")
                            .fit()
                            .primary()
                            .loading(busy)
                            .label(t("sync.unlock"))
                            .on_click(cx.listener(|v, _, window, cx| {
                                if let Some(phrase) = v.typed_phrase(cx) {
                                    let view = cx.entity().downgrade();
                                    sync::unlock(phrase, window, cx, move |ok, window, cx| {
                                        if ok {
                                            let _ = view
                                                .update(cx, |v, cx| v.go(Step::None, window, cx));
                                        }
                                    });
                                }
                            })),
                    )
                    .child(leave_button(busy)),
            )
    }

    fn render_restored(busy: bool, cx: &App) -> Div {
        v_flex()
            .gap(px(6.))
            .child(
                div()
                    .text_size(touch::text(13.))
                    .child(t("sync.restored.body")),
            )
            .child(
                h_flex().child(
                    Button::new("sync-newest")
                        .fit()
                        .primary()
                        .disabled(busy)
                        .label(t("sync.restored.newest"))
                        .on_click(|_, window, cx| sync::continue_restored(false, window, cx)),
                ),
            )
            .child(hint(t("sync.restored.newest_hint"), cx))
            .child(
                h_flex().child(
                    Button::new("sync-backup")
                        .fit()
                        .outline()
                        .disabled(busy)
                        .label(t("sync.restored.backup"))
                        .on_click(|_, window, cx| {
                            crate::dialogs::confirm(
                                t("sync.restored.backup"),
                                t("sync.restored.backup_confirm"),
                                t("sync.restored.backup"),
                                window,
                                cx,
                                |window, cx| sync::continue_restored(true, window, cx),
                            )
                        }),
                ),
            )
            .child(hint(t("sync.restored.backup_hint"), cx))
            .child(h_flex().child(leave_button(busy)))
    }

    fn render_on(&self, phase: Phase, busy: bool, cx: &mut Context<Self>) -> Div {
        match self.step {
            Step::Link => return self.render_link(busy, cx),
            Step::Dav(_) => return self.render_server(busy, cx),
            Step::Internet => return self.render_internet_form(busy, cx),
            _ => {}
        }
        let last = sync::last(cx);
        let report = last.map(|(_, r)| r).unwrap_or_default();
        let status = match last {
            _ if busy => t("sync.working"),
            Some((at, _)) => t_args("sync.last", &[("time", &relative_time(at))]),
            None => t("sync.never"),
        };
        let counts = [
            ("sync.unreadable", report.unreadable),
            ("sync.missing", report.missing),
            ("sync.missing_attachments", report.missing_attachments),
            ("sync.conflicts", sync::conflict_count(cx)),
        ];
        let working = phase == Phase::On;
        let sync_now = Button::new("sync-now")
            .fit()
            .outline()
            .loading(busy)
            .label(t("sync.now"))
            .on_click(|_, window, cx| sync::round_now(window, cx));
        v_flex()
            .map(|d| {
                if working {
                    d.child(state(IconName::ArrowDownUp, last.is_some(), status, cx))
                } else {
                    d.child(state(IconName::Info, false, t("sync.need_place"), cx))
                }
            })
            .children(
                counts
                    .into_iter()
                    .filter(|(_, n)| *n > 0)
                    .map(|(key, n)| hint(t_args(key, &[("n", &n.to_string())]), cx)),
            )
            .when(sync::key_not_kept(cx), |d| {
                d.child(hint(t("sync.key_not_kept"), cx))
            })
            .when(working, |d| d.child(h_flex().pt(px(10.)).child(sync_now)))
            .child(
                group(
                    explained(t("sync.devices"), "sync_devices"),
                    Some(t("sync.lan.intro")),
                    cx,
                )
                .child(Self::render_lan(busy, cx)),
            )
            .child(
                group(t("sync.ways"), Some(t("sync.ways_about")), cx)
                    .when(!touch::PHONE, |d| d.child(Self::render_folder(busy, cx)))
                    .child(self.render_dav(busy, cx))
                    .children(sync::net(cx).map(|net| Self::render_internet(&net, busy, cx))),
            )
            .child(group(t("sync.leave"), None, cx).child(setting(
                explained(t("sync.leave_title"), "sync_leave"),
                Some(t("sync.leave_about")),
                leave_button(busy),
                cx,
            )))
    }

    fn render_folder(busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let folder = sync::folder(cx);
        let used = folder.is_some();
        setting(
            explained(t("sync.folder"), "sync_folder"),
            Some(folder.map_or_else(|| t("sync.folder_about"), |path| path.display().to_string())),
            Button::new("sync-folder")
                .fit()
                .outline()
                .disabled(busy)
                .label(t(if used { "sync.change" } else { "sync.use" }))
                .on_click(|_, window, cx| {
                    choose_folder(window, cx, |path, window, cx| {
                        sync::change(Where::Folder(path), window, cx, |_, _, _| {})
                    })
                }),
            cx,
        )
    }

    fn render_dav(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        let dav = sync::dav(cx);
        let used = dav.is_some();
        let about = match dav {
            Some((address, user)) => {
                t_args("sync.dav.used", &[("address", &address), ("user", &user)])
            }
            None => t("sync.dav.intro"),
        };
        let set_up = Button::new("sync-server")
            .fit()
            .outline()
            .label(t(if used { "sync.change" } else { "sync.use" }))
            .on_click(cx.listener(|v, _, window, cx| v.go(Step::Dav(DavFor::Use), window, cx)));
        let stop = Button::new("sync-server-off")
            .fit()
            .outline()
            .disabled(busy)
            .label(t("sync.stop_using"))
            .on_click(|_, window, cx| sync::forget_dav(window, cx));
        v_flex()
            .child(setting_wide(
                explained(t("sync.dav.title"), "sync_server"),
                Some(about),
                std::iter::once(set_up.into_any_element())
                    .chain((used && sync::can_leave_dav(cx)).then(|| stop.into_any_element())),
                cx,
            ))
            .child(error(sync::dav_error(cx).map(Into::into).as_ref(), cx))
    }

    fn render_lan(busy: bool, cx: &mut Context<Self>) -> Div {
        if !sync::uses_lan(cx) {
            return v_flex().child(setting_wide(
                t("sync.lan.off_title"),
                Some(t("sync.lan.off_about")),
                [
                    Button::new("sync-lan-on")
                        .fit()
                        .outline()
                        .disabled(busy)
                        .label(t("sync.lan.turn_on_here"))
                        .on_click(|_, window, cx| sync::use_lan(true, window, cx))
                        .into_any_element(),
                    Self::link_button(cx).into_any_element(),
                ],
                cx,
            ));
        }
        let Some(net) = sync::net(cx) else {
            // Starting, or its error is shown below.
            return v_flex();
        };
        let devices = net.devices();
        let mut list = v_flex();
        let nobody = devices.is_empty();
        for (i, (peer, contact)) in devices.into_iter().enumerate() {
            let confirm = t_args("sync.lan.remove_confirm", &[("name", &peer.name)]);
            let id = peer.id;
            list = list.child(setting(
                peer.name,
                Some(contact_text(&contact)),
                Button::new(("sync-remove", i))
                    .fit()
                    .ghost()
                    .label(t("sync.lan.remove"))
                    .on_click(move |_, window, cx| {
                        let id = id.clone();
                        crate::dialogs::confirm(
                            t("sync.lan.remove"),
                            confirm.clone(),
                            t("sync.lan.remove"),
                            window,
                            cx,
                            move |window, cx| sync_lan::remove(id.clone(), window, cx),
                        )
                    }),
                cx,
            ));
        }
        if net.uses_vpn() {
            list = list.child(Self::render_tailscale(cx));
        }
        if let Some(name) = net.asking() {
            list = list.child(Self::render_asking(&net, &name, cx));
        } else if let Some(code) = net.code() {
            list = list.child(Self::render_code(&net, &code, cx));
        } else {
            let show = Button::new("sync-show-code")
                .fit()
                .outline()
                .label(t("sync.lan.show_code"))
                .on_click(|_, window, cx| sync_lan::show_code(window, cx));
            let stop = Button::new("sync-lan-off")
                .fit()
                .outline()
                .disabled(busy)
                .label(t("sync.lan.turn_off"))
                .on_click(|_, window, cx| sync::use_lan(false, window, cx));
            let about = t(if nobody {
                "sync.lan.nobody"
            } else {
                "sync.lan.add_about"
            });
            list = list.child(setting_wide(
                t("sync.lan.add"),
                Some(about),
                [
                    show.into_any_element(),
                    Self::link_button(cx).into_any_element(),
                ]
                .into_iter()
                .chain(sync::can_leave_lan(cx).then(|| stop.into_any_element())),
                cx,
            ));
        }
        list
    }

    /// What to do when Tailscale is off, for those who reach their devices through it.
    fn render_tailscale(cx: &App) -> AnyElement {
        let choices = [
            (WhenOff::Ask, "tailscale.ask"),
            (WhenOff::Connect, "tailscale.by_itself"),
            (WhenOff::Nothing, "tailscale.nothing"),
        ];
        setting(
            explained(t("tailscale.when"), "tailscale"),
            Some(t("tailscale.when_hint")),
            crate::settings::SettingsView::choice(
                "when-tailscale-off",
                LocalPreferences::snapshot(cx).when_tailscale_off,
                choices.map(|(c, key)| (c, t(key))).to_vec(),
                |choice, _, cx| {
                    LocalPreferences::change(cx, |c| c.when_tailscale_off = choice);
                    cx.refresh_windows();
                },
            ),
            cx,
        )
    }

    fn render_code(net: &std::sync::Arc<Net>, code: &str, cx: &App) -> Div {
        let addresses: Vec<String> = net.addresses().iter().map(ToString::to_string).collect();
        let shown = net.clone();
        v_flex()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(6.))
            .bg(cx.theme().muted)
            .child(hint(t("sync.lan.code_body"), cx))
            .child(
                div()
                    .text_size(px(22.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(code.to_owned()),
            )
            .when(!addresses.is_empty(), |d| {
                let text = addresses.join(", ");
                d.child(hint(
                    t_args("sync.lan.code_address", &[("address", &text)]),
                    cx,
                ))
            })
            .when(net.is_far(), |d| {
                d.child(hint(t("sync.internet.invite"), cx))
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .when(net.is_far(), |d| {
                        let net = net.clone();
                        d.child(
                            Button::new("sync-invite")
                                .fit()
                                .outline()
                                .label(t("sync.internet.copy_invitation"))
                                .on_click(move |_, _, cx| {
                                    if let Some(text) = net.invitation() {
                                        let text = ClipboardItem::new_string(text.to_string());
                                        cx.write_to_clipboard(text);
                                    }
                                }),
                        )
                    })
                    .child(
                        Button::new("sync-hide-code")
                            .fit()
                            .ghost()
                            .label(t("common.cancel"))
                            .on_click(move |_, _, cx| {
                                shown.hide_code();
                                cx.refresh_windows();
                            }),
                    ),
            )
    }

    fn render_asking(net: &std::sync::Arc<Net>, name: &str, cx: &App) -> Div {
        let answer = |id: &'static str, key: &str, yes: bool| {
            let net = net.clone();
            Button::new(id)
                .fit()
                .label(t(key))
                .on_click(move |_, _, cx| {
                    net.decide(yes);
                    cx.refresh_windows();
                })
        };
        v_flex()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(6.))
            .bg(cx.theme().muted)
            .child(
                div()
                    .text_size(touch::text(13.))
                    .child(t_args("sync.lan.asks", &[("name", name)])),
            )
            .child(hint(t("sync.lan.asks_hint"), cx))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(answer("sync-allow", "sync.lan.allow", true).primary())
                    .child(answer("sync-deny", "sync.lan.deny", false).outline()),
            )
    }
}

fn leave_button(busy: bool) -> Button {
    Button::new("sync-leave")
        .fit()
        .outline()
        .disabled(busy)
        .label(t("sync.leave"))
        .on_click(|_, window, cx| {
            crate::dialogs::confirm(
                t("sync.leave"),
                notechest_devices::leave_text(sync::conflict_count(cx)),
                t("sync.leave"),
                window,
                cx,
                sync::leave,
            )
        })
}

fn choose_folder(
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(std::path::PathBuf, &mut Window, &mut App) + 'static,
) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("sync.choose_folder").into()),
    });
    window
        .spawn(cx, async move |cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = cx.update(|window, cx| then(path, window, cx));
            }
        })
        .detach();
}

impl Render for SyncSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = sync::running(cx);
        let phase = sync::phase(cx);
        let body: AnyElement = match phase {
            Phase::Unknown => div().into_any_element(),
            Phase::Off => self.render_off(busy, cx).into_any_element(),
            Phase::OtherUser => hint(t("sync.other_user"), cx),
            Phase::NoKey => self.render_no_key(busy, cx).into_any_element(),
            Phase::Restored => Self::render_restored(busy, cx).into_any_element(),
            Phase::NoPlace | Phase::On => self.render_on(phase, busy, cx).into_any_element(),
        };
        let checking = matches!(self.step, Step::Check(..)) && self.error.is_some();
        let problem = self
            .error
            .clone()
            .or_else(|| sync::error(cx).map(Into::into));
        v_flex()
            .track_focus(&self.focus)
            // Enter in a field would close the settings.
            .on_action(cx.listener(move |v, _: &Enter, window, cx| match v.step {
                _ if busy => {}
                Step::Link => v.link(window, cx),
                Step::Dav(_) => v.use_server(window, cx),
                Step::Internet => v.use_internet(window, cx),
                _ => {}
            }))
            .gap(px(4.))
            .pt(px(4.))
            .child(body)
            .when(!checking, |d| d.child(error(problem.as_ref(), cx)))
    }
}
