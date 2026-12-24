//! One interface for a mouse and for fingers.
//!
//! The views are the same on a computer and on a phone. What changes with the space there
//! is, and with who points at things, is decided here: the size of what can be pressed, and
//! whether a narrow window shows one thing at a time.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{
    ContextMenu, ContextMenuExt, DropdownMenu as _, PopupMenu, PopupMenuItem,
};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::{
    Action, Anchor, App, Context, ElementId, Entity, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, Size as Area, Styled as _, Window, div, px,
};

/// Below this width there is no room for the list beside the card.
const COMPACT_BELOW: f32 = 700.;
/// Below this height the bars of three columns leave no room for the text, however wide the
/// window is: a phone on its side.
const COMPACT_UNDER: f32 = 480.;
/// The least height of what a finger has to hit.
pub const TOUCH: f32 = 44.;
/// Whether this is a phone or a tablet, whose windows have no frame and no mouse.
pub const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// The app has a single main window, so its size can be remembered here and asked for
/// where there is no window at hand (a button deep in a view).
static COMPACT: AtomicBool = AtomicBool::new(PHONE);

/// Remember how large the window is. The root view calls it before drawing anything.
pub fn set_window_size(size: Area<Pixels>) {
    COMPACT.store(is_compact(size), Ordering::Relaxed);
}

fn is_compact(size: Area<Pixels>) -> bool {
    size.width < px(COMPACT_BELOW) || size.height < px(COMPACT_UNDER)
}

/// Whether the window is as small as a phone, upright or on its side.
pub fn compact() -> bool {
    COMPACT.load(Ordering::Relaxed)
}

/// Whether what can be pressed has to be large enough for a finger.
pub fn touch() -> bool {
    PHONE || compact()
}

/// `mouse`, or at least the size of a finger.
pub fn target(mouse: f32) -> Pixels {
    px(if touch() { mouse.max(TOUCH) } else { mouse })
}

/// The size of small text. A phone is read at arm's length and in the street: labels that
/// are fine on a monitor are too small there.
pub fn text(mouse: f32) -> Pixels {
    px(if touch() { mouse + 2. } else { mouse })
}

/// Buttons that grow for fingers.
pub trait Fit: Sized {
    /// Small with a mouse.
    fn fit(self) -> Self {
        self.fit_from(Size::Small)
    }

    /// Extra small with a mouse.
    fn fit_tiny(self) -> Self {
        self.fit_from(Size::XSmall)
    }

    /// `size` with a mouse.
    fn fit_from(self, size: Size) -> Self;
}

impl Fit for Button {
    fn fit_from(self, size: Size) -> Self {
        if touch() {
            self.with_size(Size::Medium)
                .min_h(px(TOUCH))
                .min_w(px(TOUCH))
        } else {
            self.with_size(size)
        }
    }
}

/// A box to tick, tall enough for a finger where fingers point.
pub fn checkbox(id: impl Into<ElementId>) -> Checkbox {
    let check = Checkbox::new(id);
    if touch() {
        check.min_h(px(TOUCH)).items_center()
    } else {
        check
    }
}

/// A text field, tall enough for a finger where fingers point.
pub fn input(state: &Entity<InputState>) -> Input {
    let input = Input::new(state);
    if touch() {
        input.with_size(Size::Large)
    } else {
        input
    }
}

/// An item of a menu, tall enough for a finger where fingers point.
pub fn item(label: impl Into<SharedString>) -> PopupMenuItem {
    let label = label.into();
    if !touch() {
        return PopupMenuItem::new(label);
    }
    PopupMenuItem::element(move |_, _| {
        div()
            .flex()
            .flex_1()
            .items_center()
            .min_h(px(TOUCH))
            .text_size(px(16.))
            .child(label.clone())
    })
}

/// Where a list opened by a touch at `y` goes, between `top` and `bottom`: whether it is over
/// the button instead of under it, and how high it may be.
fn place(y: Pixels, top: Pixels, bottom: Pixels) -> (bool, Pixels) {
    /// From the finger to the edge of the button, and some air.
    const BUTTON: Pixels = px(36.);
    /// Enough to see that there is a list and to move it.
    const ENOUGH: Pixels = px(280.);
    let under = bottom - y - BUTTON;
    let over = y - BUTTON - top;
    let above = under < ENOUGH && over > under;
    let room = if above { over } else { under };
    (above, room.min((bottom - top) * 0.6).max(px(TOUCH)))
}

type BuildMenu = Box<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// A button that opens a list. See [`ListMenu::list_menu`].
#[derive(IntoElement)]
pub struct ListButton {
    id: SharedString,
    button: Button,
    build: BuildMenu,
}

/// Buttons that open lists of any length.
pub trait ListMenu {
    /// A menu for things to choose from, of which there may be many. Where fingers point it
    /// scrolls, and stays clear of the bars of a phone: those are over the window, and what is
    /// under them cannot be touched. `id` has to be unique, like that of the button.
    fn list_menu(
        self,
        id: impl Into<SharedString>,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> ListButton;
}

impl ListMenu for Button {
    fn list_menu(
        self,
        id: impl Into<SharedString>,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> ListButton {
        ListButton {
            id: id.into(),
            button: self,
            build: Box::new(build),
        }
    }
}

impl RenderOnce for ListButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let build = self.build;
        if !touch() {
            return self.button.dropdown_menu(build);
        }
        let above = window.use_keyed_state(
            ElementId::from(SharedString::from(format!("list-above:{}", self.id))),
            cx,
            |_, _| false,
        );
        let anchor = if *above.read(cx) {
            Anchor::BottomLeft
        } else {
            Anchor::TopLeft
        };
        self.button
            .dropdown_menu_with_anchor(anchor, move |menu, window, cx| {
                let bars = window.insets().effective();
                let (over, height) = place(
                    window.mouse_position().y,
                    bars.top,
                    window.viewport_size().height - bars.bottom,
                );
                above.update(cx, |above, cx| {
                    if *above != over {
                        *above = over;
                        cx.notify();
                    }
                });
                build(menu.max_h(height).scrollable(true), window, cx)
            })
    }
}

/// How high a menu opened by a press at `y` may be, and how much of it, at the end, goes under
/// the bars at the bottom of the window: there the menu is moved up only to the window's edge.
fn beside(y: Pixels, top: Pixels, bottom: Pixels, bar: Pixels) -> (Pixels, Pixels) {
    let (above, height) = place(y, top, bottom);
    if above || bottom - y < height {
        (height + bar, bar)
    } else {
        (height, px(0.))
    }
}

/// Menus that a right click or a long press opens.
pub trait TouchMenu: ContextMenuExt + Sized {
    /// Like `context_menu`. Where fingers point the menu scrolls and stays clear of the bars
    /// of a phone, see [`ListMenu::list_menu`].
    fn touch_menu(
        self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> ContextMenu<Self> {
        self.context_menu(move |menu, window, cx| {
            if !touch() {
                return build(menu, window, cx);
            }
            let bars = window.insets().effective();
            let (height, under_bars) = beside(
                window.mouse_position().y,
                bars.top,
                window.viewport_size().height - bars.bottom,
                bars.bottom,
            );
            let menu = build(menu.max_h(height).scrollable(true), window, cx);
            if under_bars > px(0.) {
                menu.item(PopupMenuItem::element(move |_, _| div().h(under_bars)).disabled(true))
            } else {
                menu
            }
        })
    }
}

impl<E: ContextMenuExt> TouchMenu for E {}

/// Menus whose items fit fingers.
pub trait FitMenu: Sized {
    /// Like [`PopupMenu::menu`].
    fn entry(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self;
}

impl FitMenu for PopupMenu {
    fn entry(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.item(item(label).action(action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_compact_upright_and_on_its_side() {
        let size = |w, h| gpui_kit::size(px(w), px(h));
        assert!(is_compact(size(411., 891.)));
        assert!(is_compact(size(891., 411.)));
        assert!(!is_compact(size(1280., 800.)));
        // A tablet on its side.
        assert!(!is_compact(size(1024., 600.)));
    }

    #[test]
    fn the_end_of_a_menu_can_be_reached_over_the_bars() {
        let (top, bottom, bar) = (px(32.), px(800.), px(48.));
        // There is room under the finger.
        assert_eq!(beside(px(100.), top, bottom, bar).1, px(0.));
        // The menu goes down to the edge of the window: its last bit is only filling.
        for y in [500., 600., 780.] {
            let (height, filling) = beside(px(y), top, bottom, bar);
            assert_eq!(filling, bar, "{y}");
            assert!(height < bottom + bar - top, "{y}");
        }
    }

    #[test]
    fn a_list_stays_between_the_bars_and_beside_its_button() {
        let (top, bottom) = (px(32.), px(800.));
        for y in [40., 200., 420., 600., 780.] {
            let y = px(y);
            let (above, height) = place(y, top, bottom);
            if above {
                assert!(y - height > top, "{y:?}");
            } else {
                assert!(y + height < bottom, "{y:?}");
            }
            assert!(height >= px(280.), "{y:?}");
        }
        assert!(!place(px(200.), top, bottom).0);
        assert!(place(px(600.), top, bottom).0);
    }
}
