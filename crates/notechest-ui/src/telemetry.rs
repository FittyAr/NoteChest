//! Opt-in diagnostics: the one-time question, the settings section and the daily
//! ping. What is sent, and what never is, is decided in `notechest-telemetry`.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogClose, DialogFooter};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement, ParentElement as _, Styled as _,
    Window, div, px,
};
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::t;
use notechest_telemetry::Consent;

use crate::widgets::{group, hint, setting};

/// The privacy policy, which lists exactly what is sent.
const PRIVACY_URL: &str = "https://github.com/FittyAr/NoteChest/blob/main/docs/PRIVACY.md";

/// After sign-in: tell the telemetry thread how NoteChest was installed, send
/// today's ping if allowed, and ask the question if it was never answered. Runs
/// once per process (sign-in also runs after every unlock).
pub fn on_sign_in(window: &mut Window, cx: &mut App) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !notechest_telemetry::available() || DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let language = notechest_i18n::locale();
    cx.background_spawn(async move {
        // Detecting the install kind touches the file system.
        notechest_telemetry::set_channel(crate::updater::channel_name());
        notechest_telemetry::ping(&language);
    })
    .detach();
    if notechest_telemetry::consent().is_none() {
        ask(window, cx);
    }
}

fn explanation(cx: &App) -> impl IntoElement {
    v_flex()
        .gap(px(6.))
        .child(hint(t("telemetry.what_crash"), cx))
        .child(hint(t("telemetry.what_usage"), cx))
        .child(hint(t("telemetry.never"), cx))
}

/// Ask once whether to send crash reports and the daily ping. Both start unchecked;
/// closing the dialog in any way other than "Save" sends nothing and does not ask
/// again (the choice stays available in Settings).
fn ask(window: &mut Window, cx: &mut App) {
    let choice = cx.new(|_| Consent::default());
    window.open_dialog(cx, move |dialog, _, cx| {
        let current = *choice.read(cx);
        let crash = choice.clone();
        let usage = choice.clone();
        let save = choice.clone();
        dialog
            .title(t("telemetry.ask_title"))
            .w(px(520.))
            .overlay_closable(false)
            .child(
                v_flex()
                    .gap(px(10.))
                    .child(crate::widgets::paragraph(t("telemetry.ask_body")))
                    .child(
                        touch::checkbox("telemetry-crash")
                            .label(t("telemetry.crash_reports"))
                            .checked(current.crash_reports)
                            .on_click(move |on: &bool, _, cx| {
                                let on = *on;
                                crash.update(cx, |c, cx| {
                                    c.crash_reports = on;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        touch::checkbox("telemetry-usage")
                            .label(t("telemetry.usage_stats"))
                            .checked(current.usage_stats)
                            .on_click(move |on: &bool, _, cx| {
                                let on = *on;
                                usage.update(cx, |c, cx| {
                                    c.usage_stats = on;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(explanation(cx))
                    .child(hint(t("telemetry.change_later"), cx))
                    .child(
                        Button::new("telemetry-policy")
                            .link()
                            .fit()
                            .label(t("telemetry.policy"))
                            .on_click(|_, _, cx| cx.open_url(PRIVACY_URL)),
                    ),
            )
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|b| b.label(t("telemetry.dont_send"))))
                    .child(
                        DialogAction::new().child(
                            Button::new("telemetry-save")
                                .primary()
                                .label(t("common.save")),
                        ),
                    ),
            )
            .on_ok(move |_, _, cx| {
                notechest_telemetry::set_consent(*save.read(cx));
                // Queued after the save: today's ping goes out now if just allowed.
                notechest_telemetry::ping(&notechest_i18n::locale());
                true
            })
            .on_close(|_, _, _| {
                // "Don't send", Escape or the close button: record "nothing".
                if notechest_telemetry::consent().is_none() {
                    notechest_telemetry::set_consent(Consent::default());
                }
            })
    });
}

/// The *Diagnostics* settings section.
pub fn settings_section<V: 'static>(cx: &mut Context<V>) -> AnyElement {
    let consent = notechest_telemetry::consent().unwrap_or_default();
    let row = |label: String, control: AnyElement| setting(label, None, control, cx);
    v_flex()
        .gap(px(6.))
        .child(hint(t("telemetry.settings_intro"), cx))
        .child(row(
            t("telemetry.crash_reports"),
            gpui_kit::component::switch::Switch::new("telemetry-crash-switch")
                .checked(consent.crash_reports)
                .on_click(cx.listener(|_, on: &bool, _, cx| {
                    let mut c = notechest_telemetry::consent().unwrap_or_default();
                    c.crash_reports = *on;
                    notechest_telemetry::set_consent(c);
                    cx.notify();
                }))
                .into_any_element(),
        ))
        .child(row(
            t("telemetry.usage_stats"),
            gpui_kit::component::switch::Switch::new("telemetry-usage-switch")
                .checked(consent.usage_stats)
                .on_click(cx.listener(|_, on: &bool, _, cx| {
                    let mut c = notechest_telemetry::consent().unwrap_or_default();
                    c.usage_stats = *on;
                    notechest_telemetry::set_consent(c);
                    cx.notify();
                }))
                .into_any_element(),
        ))
        .child(group(t("telemetry.what_title"), None, cx))
        .child(explanation(cx))
        .child(
            div().child(
                Button::new("telemetry-policy-settings")
                    .link()
                    .fit()
                    .label(t("telemetry.policy"))
                    .on_click(|_, _, cx| cx.open_url(PRIVACY_URL)),
            ),
        )
        .into_any_element()
}
