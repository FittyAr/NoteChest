//! Unlocking with a fingerprint, a face or Windows Hello, in place of typing the password.
//!
//! The password is still what protects everything: this only gives it back. On Android and
//! Windows it is kept sealed, with a key that the hardware lets out for the right finger or
//! face. The readers of Linux have no such key, so there it is only kept in memory. It never
//! leaves this device: neither sync nor the backups of the database have it.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod os;

use std::collections::BTreeMap;

use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{WindowExt as _, notification::Notification, v_flex};
use gpui_kit::{
    App, AppContext as _, Focusable as _, Global, ParentElement as _, Styled as _, Task, Window,
    div, px,
};
use notechest_core::{AuthMode, User};
use notechest_editor::touch;
use notechest_i18n::{t, t_args};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::local_config::LocalPreferences;
use crate::state::AppState;

/// Why the system did not give the password back.
#[derive(Debug)]
pub enum Refusal {
    /// The user went for the password.
    Cancelled,
    /// The key is gone: the fingerprints or faces of the device changed.
    Changed,
    /// Too many wrong fingers.
    NoMatch,
    /// Something else, for the log.
    Failed(String),
}

/// What a password is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    SignIn,
    /// Private and encrypted cards. Usually the same password.
    Cards,
}

/// A user who unlocks this way on this device.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Enrolled {
    /// The name to sign in with.
    pub name: String,
    /// The passwords, sealed by the system. Empty where only the memory has them.
    pub sealed: String,
    /// It stopped working, and nothing is kept any more. Said when signing in, until the user
    /// turns it on again.
    pub lost: bool,
}

impl Enrolled {
    fn lose(&mut self) {
        self.sealed.clear();
        self.lost = true;
    }
}

/// The one to sign in with: `locked` if a session is locked, or whoever is called `typed`, or
/// without a name the only one there is.
fn find<'a>(
    all: &'a BTreeMap<String, Enrolled>,
    locked: Option<&str>,
    typed: &str,
) -> Option<(&'a String, &'a Enrolled)> {
    match locked {
        Some(id) => all.get_key_value(id),
        None if typed.is_empty() && all.len() == 1 => all.iter().next(),
        None => all.iter().find(|(_, e)| e.name == typed),
    }
}

#[derive(Default)]
struct Passwords {
    sign_in: Option<Zeroizing<String>>,
    cards: Option<Zeroizing<String>>,
}

impl Passwords {
    fn text(&self) -> Zeroizing<String> {
        let as_str = |p: &Option<Zeroizing<String>>| p.as_ref().map(|p| p.to_string());
        let (sign_in, cards) = (
            as_str(&self.sign_in).map(Zeroizing::new),
            as_str(&self.cards).map(Zeroizing::new),
        );
        let both = (sign_in.as_deref(), cards.as_deref());
        // Two strings always become JSON.
        Zeroizing::new(serde_json::to_string(&both).unwrap_or_default())
    }

    fn parse(text: &str) -> Option<Self> {
        let (sign_in, cards): (Option<String>, Option<String>) = serde_json::from_str(text).ok()?;
        Some(Self {
            sign_in: sign_in.map(Zeroizing::new),
            cards: cards.map(Zeroizing::new),
        })
    }

    #[cfg(any(target_os = "linux", test))]
    fn get(&self, need: Need) -> Option<&Zeroizing<String>> {
        match need {
            Need::SignIn => self.sign_in.as_ref(),
            Need::Cards => self.cards.as_ref(),
        }
    }

    /// The one for `need`, and then the other. They trade places when the user changes whether
    /// NoteChest asks for a password to open: that of the cards becomes the one to sign in with.
    fn for_need(self, need: Need) -> Vec<Zeroizing<String>> {
        let (first, second) = match need {
            Need::SignIn => (self.sign_in, self.cards),
            Need::Cards => (self.cards, self.sign_in),
        };
        let mut all: Vec<_> = first.into_iter().chain(second).collect();
        all.dedup();
        all
    }

    /// `password` was right for `need`.
    fn set(&mut self, need: Need, password: &Zeroizing<String>, separate: bool) {
        if need == Need::SignIn || !separate {
            self.sign_in = Some(password.clone());
        }
        if need == Need::Cards || !separate {
            self.cards = Some(password.clone());
        }
    }
}

/// Whether this device can do it, as far as is known.
#[derive(Default)]
struct Available(bool);

impl Global for Available {}

pub(crate) fn available(cx: &App) -> bool {
    cx.try_global::<Available>().is_some_and(|a| a.0)
}

/// Ask the system whether it can be done: readers and fingers come and go.
pub(crate) fn look(cx: &mut App) -> Task<bool> {
    let task = cx.background_spawn(async { os::available() });
    cx.spawn(async move |cx| {
        let on = task.await;
        cx.update(|cx| {
            if available(cx) != on {
                cx.set_global(Available(on));
                cx.refresh_windows();
            }
        });
        on
    })
}

/// What the system calls it.
pub(crate) fn name() -> String {
    t(if cfg!(target_os = "android") {
        "biometric.name.phone"
    } else if cfg!(windows) {
        "biometric.name.windows"
    } else {
        "biometric.name.linux"
    })
}

/// The text of the button that asks for it.
pub(crate) fn button(asking: bool) -> String {
    if asking && cfg!(target_os = "linux") {
        t("biometric.touch")
    } else {
        t_args("biometric.use", &[("name", &name())])
    }
}

fn enrolled(id: &str, cx: &App) -> Option<Enrolled> {
    LocalPreferences::snapshot(cx).biometric.get(id).cloned()
}

pub(crate) fn is_on(user: &User, cx: &App) -> bool {
    enrolled(&user.id.to_string(), cx).is_some_and(|e| !e.lost)
}

/// Whether the app opens without asking for anything.
fn opens_freely(cx: &App) -> bool {
    AppState::get(cx).app.auth_mode == AuthMode::NoPassword
}

/// Whether the cards have a password of their own. Without one to sign in, theirs is the only
/// one, and it becomes the one to sign in with if the user asks for that later.
fn separate(user: &User, cx: &App) -> bool {
    user.lock_hash.is_some() && !opens_freely(cx)
}

/// Whether the password for `need` can come back without typing it.
fn usable(id: &str, need: Need) -> bool {
    #[cfg(target_os = "linux")]
    return os::kept(id)
        .and_then(|text| Passwords::parse(&text))
        .is_some_and(|p| p.get(need).is_some());
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (id, need);
        true
    }
}

/// Whether to offer it to a user now.
pub(crate) fn offers(user: &User, need: Need, cx: &App) -> bool {
    available(cx) && is_on(user, cx) && usable(&user.id.to_string(), need)
}

/// Who may sign in this way. Returns the id and the name.
pub(crate) fn who(locked: Option<&User>, typed: &str, cx: &App) -> Option<(String, String)> {
    let all = LocalPreferences::snapshot(cx).biometric;
    let locked = locked.map(|user| user.id.to_string());
    let (id, enrolled) = find(&all, locked.as_deref(), typed)?;
    (!enrolled.lost && available(cx) && usable(id, Need::SignIn))
        .then(|| (id.clone(), enrolled.name.clone()))
}

/// Whether whoever signs in is likely to do it this way.
pub(crate) fn expected(locked: Option<&User>, typed: &str, cx: &App) -> bool {
    let all = LocalPreferences::snapshot(cx).biometric;
    let locked = locked.map(|user| user.id.to_string());
    find(&all, locked.as_deref(), typed).is_some_and(|(_, e)| !e.lost)
}

/// What to tell who signs in and used to do it this way, until it stopped working.
pub(crate) fn lost(locked: Option<&User>, typed: &str, cx: &App) -> Option<String> {
    let all = LocalPreferences::snapshot(cx).biometric;
    let locked = locked.map(|user| user.id.to_string());
    let (_, enrolled) = find(&all, locked.as_deref(), typed)?;
    enrolled.lost.then(changed)
}

fn changed() -> String {
    t_args("biometric.changed", &[("name", &name())])
}

/// Ask for the finger or the face, and get the passwords to try back, the likely one first.
pub(crate) fn ask(
    id: String,
    need: Need,
    cx: &App,
) -> Task<Result<Vec<Zeroizing<String>>, Refusal>> {
    let sealed = enrolled(&id, cx).unwrap_or_default().sealed;
    cx.background_spawn(async move {
        let text = os::open(&id, &sealed)?;
        let passwords = Passwords::parse(&text).ok_or(Refusal::Changed)?;
        Ok(passwords.for_need(need))
    })
}

/// The first of `passwords` that `hash` is of. Slow, so never call it on the UI thread.
pub(crate) fn right(passwords: Vec<Zeroizing<String>>, hash: &str) -> Option<Zeroizing<String>> {
    passwords
        .into_iter()
        .find(|p| notechest_crypto::verify_password(hash, p))
}

/// Stop waiting for a finger: the password was typed, or nobody is there any more.
pub(crate) fn cancel() {
    os::cancel();
}

/// What to tell the user, if anything. What does not work any more is turned off.
pub(crate) fn refused(id: &str, refusal: &Refusal, cx: &mut App) -> Option<String> {
    match refusal {
        Refusal::Cancelled => None,
        Refusal::NoMatch => Some(t("biometric.no_match")),
        Refusal::Changed => {
            LocalPreferences::change(cx, |c| {
                if let Some(enrolled) = c.biometric.get_mut(id) {
                    enrolled.lose();
                }
            });
            forget(id, cx);
            Some(changed())
        }
        Refusal::Failed(e) => {
            tracing::warn!("biometric unlock: {e}");
            Some(t("biometric.failed"))
        }
    }
}

/// The user typed the right password. Where only the memory has it, this is the moment.
pub(crate) fn typed(user: &User, need: Need, password: &Zeroizing<String>, cx: &App) {
    #[cfg(target_os = "linux")]
    if is_on(user, cx) {
        let id = user.id.to_string();
        let mut all = os::kept(&id)
            .and_then(|text| Passwords::parse(&text))
            .unwrap_or_default();
        all.set(need, password, separate(user, cx));
        os::keep(&id, &all.text());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (user, need, password, cx);
}

pub(crate) fn turn_off(id: &str, cx: &mut App) {
    let user = id.to_owned();
    LocalPreferences::change(cx, |c| {
        c.biometric.remove(&user);
    });
    forget(id, cx);
}

fn forget(id: &str, cx: &mut App) {
    let user = id.to_owned();
    cx.background_spawn(async move { os::forget(&user) })
        .detach();
    cx.refresh_windows();
}

/// Turn it on for the user who is signed in, who has to know the passwords.
pub(crate) fn turn_on(window: &mut Window, cx: &mut App) {
    let Some(user) = AppState::session(cx).map(|s| s.user.clone()) else {
        return;
    };
    let free = opens_freely(cx);
    let mut asked = Vec::new();
    if !free && let Some(hash) = &user.password_hash {
        asked.push((Need::SignIn, hash.clone(), t("login.password")));
    }
    if (asked.is_empty() || user.lock_hash.is_some())
        && let Some(hash) = user.effective_lock_hash()
    {
        let label = t("settings.security.cards_password");
        asked.push((Need::Cards, hash.to_owned(), label));
    }
    let fields: Vec<_> = asked
        .into_iter()
        .map(|(need, hash, label)| {
            let input = cx.new(|cx| InputState::new(window, cx).masked(true));
            (need, hash, label, input)
        })
        .collect();
    let Some(first) = fields.first().map(|(.., input)| input.focus_handle(cx)) else {
        return;
    };
    let error = cx.new(|_| None::<String>);
    // Who turns this on expects NoteChest to be closed for others. Say it if it is not.
    let at_start = cx.new(|_| free);
    window.open_dialog(cx, move |dialog, _, cx| {
        let mut form = v_flex()
            .gap(px(8.))
            .w_full()
            .max_w(px(360.))
            .child(crate::widgets::paragraph(t("biometric.turn_on_body")));
        for (_, _, label, input) in &fields {
            form = form.child(crate::widgets::field(
                label.clone(),
                touch::input(input).mask_toggle(),
                cx,
            ));
        }
        if free {
            let toggled = at_start.clone();
            form = form.child(
                touch::checkbox("biometric-at-start")
                    .label(t("biometric.at_start"))
                    .checked(*at_start.read(cx))
                    .on_click(move |on: &bool, _, cx| {
                        let on = *on;
                        toggled.update(cx, |a, cx| {
                            *a = on;
                            cx.notify();
                        });
                    }),
            );
        }
        let (fields, user, error) = (fields.clone(), user.clone(), error.clone());
        let at_start = at_start.clone();
        dialog
            .title(t_args("biometric.unlock", &[("name", &name())]))
            .child(
                form.children(
                    error
                        .read(cx)
                        .clone()
                        .map(|e| div().text_color(gpui_kit::red()).child(e)),
                ),
            )
            .button_props(
                DialogButtonProps::default()
                    .ok_text(t("biometric.turn_on"))
                    .cancel_text(t("common.cancel"))
                    .show_cancel(true),
            )
            .footer(crate::dialogs::footer(t("biometric.turn_on"), false))
            .on_ok(move |_, window, cx| {
                let typed: Vec<_> = fields
                    .iter()
                    .map(|(need, hash, _, input)| {
                        let password = Zeroizing::new(input.read(cx).value().to_string());
                        (*need, hash.clone(), password)
                    })
                    .collect();
                let separate = separate(&user, cx);
                let at_start = *at_start.read(cx);
                let check = cx.background_spawn(async move {
                    let mut all = Passwords::default();
                    for (need, hash, password) in &typed {
                        if !notechest_crypto::verify_password(hash, password) {
                            return None;
                        }
                        all.set(*need, password, separate);
                    }
                    Some(all)
                });
                let (user, error) = (user.clone(), error.clone());
                window
                    .spawn(cx, async move |cx| {
                        let all = check.await;
                        let _ = cx.update(|window, cx| match all {
                            Some(all) => {
                                window.close_dialog(cx);
                                enroll(user, all, at_start, window, cx);
                            }
                            None => error.update(cx, |e, cx| {
                                *e = Some(t("card.unlock.wrong"));
                                cx.notify();
                            }),
                        });
                    })
                    .detach();
                false
            })
    });
    // After opening: the dialog takes the focus for itself.
    first.focus(window, cx);
}

/// `at_start`: ask for the password to open NoteChest from now on, which it did not.
fn enroll(user: User, passwords: Passwords, at_start: bool, window: &mut Window, cx: &mut App) {
    if cfg!(target_os = "linux") {
        window.push_notification(Notification::info(t("biometric.touch")), cx);
    }
    let id = user.id.to_string();
    let task = {
        let id = id.clone();
        cx.background_spawn(async move { os::seal(&id, &passwords.text()) })
    };
    window
        .spawn(cx, async move |cx| {
            let sealed = task.await;
            let _ = cx.update(|window, cx| {
                let note = match sealed {
                    Ok(sealed) => {
                        let name = user.username.clone();
                        LocalPreferences::change(cx, |c| {
                            let lost = false;
                            c.biometric.insert(id, Enrolled { name, sealed, lost });
                        });
                        if at_start {
                            crate::settings::ask_to_open(&user, window, cx);
                        }
                        Some(Notification::success(t("biometric.done")))
                    }
                    Err(e) => refused(&id, &e, cx).map(Notification::error),
                };
                if let Some(note) = note {
                    window.push_notification(note, cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password(text: &str) -> Zeroizing<String> {
        Zeroizing::new(text.to_owned())
    }

    #[test]
    fn one_password_is_good_for_both_unless_there_are_two() {
        let mut one = Passwords::default();
        one.set(Need::SignIn, &password("a\"ñ"), false);
        let one = Passwords::parse(&one.text()).unwrap();
        assert_eq!(**one.get(Need::Cards).unwrap(), "a\"ñ");
        assert_eq!(**one.get(Need::SignIn).unwrap(), "a\"ñ");

        let mut two = Passwords::default();
        two.set(Need::SignIn, &password("in"), true);
        assert!(two.get(Need::Cards).is_none());
        two.set(Need::Cards, &password("cards"), true);
        let two = Passwords::parse(&two.text()).unwrap();
        assert_eq!(**two.get(Need::SignIn).unwrap(), "in");
        assert_eq!(**two.get(Need::Cards).unwrap(), "cards");
    }

    #[test]
    fn what_stopped_working_is_remembered_without_the_password() {
        // As earlier versions wrote it.
        let old = r#"{"id":{"name":"ana","sealed":"secret"}}"#;
        let mut all: BTreeMap<String, Enrolled> = serde_json::from_str(old).unwrap();
        assert!(!find(&all, None, "").unwrap().1.lost);

        all.get_mut("id").unwrap().lose();
        let text = serde_json::to_string(&all).unwrap();
        assert!(!text.contains("secret"));
        let all: BTreeMap<String, Enrolled> = serde_json::from_str(&text).unwrap();
        assert!(find(&all, None, "").unwrap().1.lost);
        assert!(find(&all, None, "ana").unwrap().1.lost);
        assert!(find(&all, Some("id"), "").unwrap().1.lost);
        assert!(find(&all, None, "luis").is_none());
        assert!(find(&all, Some("other"), "").is_none());
    }

    #[test]
    fn the_password_of_the_cards_opens_notechest_after_it_became_the_one_to_sign_in_with() {
        let hash = notechest_crypto::hash_password("cards").unwrap();

        // Turned on while NoteChest opened freely.
        let mut only_cards = Passwords::default();
        only_cards.set(Need::Cards, &password("cards"), true);
        let found = right(only_cards.for_need(Need::SignIn), &hash);
        assert_eq!(found, Some(password("cards")));

        // There were two, and the one to sign in with is gone.
        let mut two = Passwords::default();
        two.set(Need::SignIn, &password("in"), true);
        two.set(Need::Cards, &password("cards"), true);
        let passwords = two.for_need(Need::SignIn);
        assert_eq!(passwords, [password("in"), password("cards")]);
        assert_eq!(right(passwords, &hash), Some(password("cards")));

        // Changed for real.
        let mut old = Passwords::default();
        old.set(Need::SignIn, &password("old"), false);
        let passwords = old.for_need(Need::SignIn);
        assert_eq!(passwords.len(), 1);
        assert_eq!(right(passwords, &hash), None);
    }
}
