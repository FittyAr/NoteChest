//! Keeping the field that is being typed in visible.
//!
//! A field that gets the focus, or whose room shrinks because the keyboard of a phone
//! opened, asks to be scrolled into view (`Window::request_autoscroll`). Of the elements of
//! GPUI only its lists answer; [`reveal`] answers for a plain scrolling `div`.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, ParentElement as _, Pixels, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use notechest_editor::touch;

/// What shows below the field, to hint at the next one.
const AFTER: f32 = 56.;

/// `area`, which scrolls with `scroll`, moving to show what inside asks for it.
pub fn reveal(scroll: &ScrollHandle, area: impl IntoElement) -> Reveal {
    Reveal {
        scroll: scroll.clone(),
        area: area.into_any_element(),
    }
}

/// `card` in the middle of the window, which scrolls when there is not enough height.
pub fn centered(scroll: &ScrollHandle, card: impl IntoElement) -> Reveal {
    reveal(
        scroll,
        div()
            .id("centered")
            .size_full()
            .track_scroll(scroll)
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .min_h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(touch::compact(), |d| d.p(px(12.)))
                    .child(card),
            ),
    )
}

pub struct Reveal {
    scroll: ScrollHandle,
    area: AnyElement,
}

impl IntoElement for Reveal {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Reveal {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.area.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.area.prepaint(window, cx);
        let Some(wanted) = window.take_autoscroll() else {
            return;
        };
        let room = self.scroll.bounds();
        let by = distance(
            (wanted.top().into(), f32::from(wanted.bottom()) + AFTER),
            (room.top().into(), room.bottom().into()),
        );
        if by != 0. {
            let mut offset = self.scroll.offset();
            offset.y += px(by);
            self.scroll.set_offset(offset);
            // This frame was already laid out where it was.
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.area.paint(window, cx);
    }
}

/// How far down to move the content to bring `wanted` (top, bottom) inside `room`. What does
/// not fit shows its top.
fn distance(wanted: (f32, f32), room: (f32, f32)) -> f32 {
    if wanted.0 < room.0 || wanted.1 - wanted.0 > room.1 - room.0 {
        room.0 - wanted.0
    } else if wanted.1 > room.1 {
        room.1 - wanted.1
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::InputState;
    use gpui_kit::{AppContext as _, Context, Entity, Render, TestAppContext, size};

    use super::*;

    #[test]
    fn it_moves_only_what_is_needed() {
        assert_eq!(distance((10., 20.), (0., 100.)), 0.);
        assert_eq!(distance((90., 130.), (0., 100.)), -30.);
        assert_eq!(distance((-40., -10.), (0., 100.)), 40.);
        assert_eq!(distance((50., 250.), (0., 100.)), -50.);
    }

    struct Form {
        scroll: ScrollHandle,
        field: Entity<InputState>,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(centered(
                &self.scroll,
                div()
                    .w_full()
                    .child(div().h(px(500.)))
                    .child(touch::input(&self.field))
                    .child(div().h(px(100.))),
            ))
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_of_a_phone_does_not_cover_the_field(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (form, cx) = cx.add_window_view(|window, cx| Form {
            scroll: ScrollHandle::new(),
            field: cx.new(|cx| InputState::new(window, cx)),
        });
        cx.simulate_resize(size(px(400.), px(800.)));
        cx.update(|window, cx| {
            window.activate_window();
            let field = form.read(cx).field.clone();
            field.update(cx, |f, cx| f.focus(window, cx));
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|window, _| window.refresh());
                cx.run_until_parked();
            }
        };
        draw(cx);
        let offset =
            |cx: &mut gpui_kit::VisualTestContext| form.read_with(cx, |f, _| f.scroll.offset().y);
        assert_eq!(offset(cx), px(0.));
        // The keyboard opens.
        cx.simulate_resize(size(px(400.), px(400.)));
        draw(cx);
        assert!(offset(cx) < px(-100.), "{:?}", offset(cx));
        // Scrolling away by hand is respected.
        form.read_with(cx, |f, _| f.scroll.set_offset(Default::default()));
        draw(cx);
        assert_eq!(offset(cx), px(0.));
    }
}
