//! Small layout helpers shared by the views.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogFooter};
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Div, IntoElement, ParentElement as _, SharedString, Styled as _, div, px, rems,
};
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::{is_visual, t, t_args, visual_words};

/// A whole narrow window: a bar with the way back and a title, and `body` under it.
pub fn screen(title: impl Into<SharedString>, body: impl IntoElement, cx: &App) -> AnyElement {
    v_flex()
        .size_full()
        .bg(cx.theme().background)
        .child(
            h_flex()
                .w_full()
                .px(px(4.))
                .py(px(6.))
                .gap(px(8.))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(back_button())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(17.))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(title.into()),
                ),
        )
        .child(div().flex_1().min_h_0().child(body))
        .into_any_element()
}

/// Goes back in a narrow window.
pub fn back_button() -> Button {
    Button::new("back")
        .icon(IconName::ArrowLeft)
        .ghost()
        .fit()
        .accessibility_label(t("common.back"))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::keymap::Back), cx))
}

/// Fields side by side, or one below the other in a narrow window.
pub fn side_by_side() -> Div {
    if touch::compact() { v_flex() } else { h_flex() }
}

/// An equal part of the width of [`side_by_side`], which in a column is all of it.
pub fn share() -> Div {
    if touch::compact() {
        div().w_full()
    } else {
        div().flex_1()
    }
}

/// The name of a setting, with what helps to understand it.
pub struct Label {
    text: SharedString,
    help: Option<&'static str>,
    experimental: bool,
}

impl<T: Into<SharedString>> From<T> for Label {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            help: None,
            experimental: false,
        }
    }
}

impl Label {
    /// Say that it may not work for everybody yet.
    pub fn experimental(mut self) -> Self {
        self.experimental = true;
        self
    }

    fn render(self, cx: &App) -> Div {
        let mut line = h_flex()
            .min_w_0()
            .gap(px(6.))
            .child(paragraph(self.text.clone()));
        if self.experimental {
            line = line.child(experimental_mark(cx));
        }
        line.children(self.help.map(|topic| help_button(self.text, topic)))
    }
}

/// A name with a button that explains it: the text is `help.<topic>`.
pub fn explained(text: impl Into<SharedString>, topic: &'static str) -> Label {
    Label {
        help: Some(topic),
        ..Label::from(text)
    }
}

fn experimental_mark(cx: &App) -> Div {
    let color = cx.theme().warning;
    div()
        .flex_shrink_0()
        .px(px(6.))
        .rounded(px(4.))
        .bg(color.opacity(0.15))
        .text_color(color)
        .text_size(touch::text(11.))
        .child(t("sync.internet.experimental"))
}

fn help_button(title: SharedString, topic: &'static str) -> Button {
    let name = t_args("help.about", &[("name", &title)]);
    Button::new(SharedString::from(format!("help-{topic}")))
        .icon(IconName::CircleQuestionMark)
        .ghost()
        .fit_tiny()
        // The finger needs more room than the line of text has.
        .when(touch::touch(), |b| b.my(px(-12.)).ml(px(-10.)))
        .tooltip(name.clone())
        .accessibility_label(name)
        .on_click(move |_, window, cx| {
            let title = title.clone();
            window.open_dialog(cx, move |dialog, _, _| {
                let text = t(&format!("help.{topic}"));
                dialog
                    .title(title.clone())
                    .child(
                        v_flex()
                            .gap(px(10.))
                            .max_w(px(MEASURE))
                            .text_size(touch::text(14.))
                            .children(text.split('\n').map(|p| paragraph(p.to_owned()))),
                    )
                    .footer(
                        DialogFooter::new().child(
                            DialogAction::new()
                                .child(Button::new("help-ok").primary().label(t("help.close"))),
                        ),
                    )
            });
        })
}

/// A heading for a group of settings.
pub fn section(title: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .pt(px(8.))
        .pb(px(2.))
        .text_size(px(13.))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(cx.theme().foreground)
        .child(title.into())
        .into_any_element()
}

/// A labelled form field.
pub fn field(label: impl Into<Label>, input: impl IntoElement, cx: &App) -> AnyElement {
    v_flex()
        .gap(px(4.))
        .child(
            div()
                .text_size(touch::text(13.))
                .text_color(cx.theme().muted_foreground)
                .child(label.into().render(cx)),
        )
        .child(input)
        .into_any_element()
}

/// Settings that answer one question: a title, what it is about, and their rows below.
pub fn group(title: impl Into<Label>, about: Option<String>, cx: &App) -> Div {
    v_flex().w_full().min_w_0().pt(px(22.)).child(
        v_flex()
            .gap(px(3.))
            .pb(px(8.))
            .max_w(px(MEASURE))
            .child(
                div()
                    .text_size(touch::text(15.))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(title.into().render(cx)),
            )
            .children(about.map(|a| hint(a, cx))),
    )
}

/// How wide a text may be and still be easy to read.
const MEASURE: f32 = 560.;

fn setting_text(label: impl Into<Label>, about: Option<String>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .max_w(px(MEASURE))
        .gap(px(2.))
        .child(
            div()
                .text_size(touch::text(14.))
                .child(label.into().render(cx)),
        )
        .children(about.map(|a| hint(a, cx)))
}

fn setting_line(cx: &App) -> Div {
    div()
        .w_full()
        .py(px(10.))
        .border_t_1()
        .border_color(cx.theme().border.opacity(0.6))
}

/// One setting: what it is, and what changes it at the end of the line.
pub fn setting(
    label: impl Into<Label>,
    about: Option<String>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    setting_line(cx)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(setting_text(label, about, cx))
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

/// A setting with several buttons, which in a narrow window go below the text.
pub fn setting_wide(
    label: impl Into<Label>,
    about: Option<String>,
    buttons: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let buttons = h_flex().gap(px(8.)).flex_wrap().children(buttons);
    if touch::compact() {
        setting_line(cx)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(setting_text(label, about, cx).flex_none())
            .child(buttons)
            .into_any_element()
    } else {
        setting(label, about, buttons, cx)
    }
}

/// How things are now, in one sentence, before what changes them.
pub fn state(icon: IconName, good: bool, text: impl Into<SharedString>, cx: &App) -> AnyElement {
    let th = cx.theme();
    let color = if good { th.success } else { th.warning };
    h_flex()
        .w_full()
        .items_start()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(6.))
        .bg(color.opacity(0.12))
        .child(
            div()
                .pt(px(2.))
                .flex_shrink_0()
                .child(Icon::new(icon).size_4().text_color(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(touch::text(14.))
                .child(paragraph(text)),
        )
        .into_any_element()
}

/// A text that may take several lines, for the current size and color.
///
/// GPUI breaks lines from the left, where a text in visual order has its end. In the languages
/// written from right to left every word is placed on its own, so that the first line is the first.
pub fn paragraph(text: impl Into<SharedString>) -> AnyElement {
    let text = text.into();
    if !is_visual(&text) {
        return div().min_w_0().child(text).into_any_element();
    }
    let lines = text.split('\n').map(|line| {
        div()
            .w_full()
            .flex()
            .flex_row_reverse()
            .justify_end()
            .flex_wrap()
            .gap_x(rems(0.25))
            .children(visual_words(line).into_iter().map(|word| div().child(word)))
    });
    v_flex()
        .w_full()
        .min_w_0()
        .children(lines)
        .into_any_element()
}

/// Secondary explanatory text.
pub fn hint(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .min_w_0()
        .whitespace_normal()
        .text_size(touch::text(12.))
        .text_color(cx.theme().muted_foreground)
        .child(paragraph(text))
        .into_any_element()
}

/// An inline error message (renders nothing when `None`).
pub fn error(text: Option<&SharedString>, cx: &App) -> AnyElement {
    match text {
        Some(t) => div()
            .text_size(touch::text(13.))
            .text_color(cx.theme().danger)
            .child(paragraph(t.clone()))
            .into_any_element(),
        None => div().into_any_element(),
    }
}

pub use notechest_i18n::{format_date, relative_time};
