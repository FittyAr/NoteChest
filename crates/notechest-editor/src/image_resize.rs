//! Resizing images with handles: the corner keeps the aspect ratio, the right and
//! bottom edges stretch freely. The new size is previewed while dragging and
//! committed as one undoable edit when the button or the finger goes up.
//!
//! A picture nobody resized has no size of its own in the card: it is drawn as large as
//! fits in the window at hand, so one added on a phone is not small on a computer.

use gpui_kit::{Bounds, Context, Pixels, Point, TouchPhase, px};
use notechest_doc::{Block, BlockKind};

use crate::editor::RichEditor;
use crate::history::EditKind;

/// Which handle is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Bottom-right corner: width changes, height follows the aspect ratio.
    Corner,
    /// Right edge: width only.
    Right,
    /// Bottom edge: height only.
    Bottom,
}

#[derive(Clone, Debug)]
pub struct ImageDrag {
    pub block: usize,
    pub handle: Handle,
    start: Point<Pixels>,
    start_w: f32,
    start_h: f32,
    /// Live size shown while dragging.
    pub width: f32,
    pub height: Option<f32>,
}

/// How much of the window's height a picture takes at most until someone resizes it.
/// Measured on the window and not on the card, which shrinks when a keyboard opens.
const VISIBLE: f32 = 0.6;

/// The size to draw a picture of `own` pixels nobody resized: all of it in sight, never
/// larger than it is.
pub fn visible_size((w, h): (f32, f32), window_height: Pixels) -> (f32, f32) {
    let scale = (f32::from(window_height) * VISIBLE / h.max(1.)).min(1.);
    (w * scale, h * scale)
}

const MIN: f32 = 24.;
const MAX: f32 = 4000.;

/// The width/height the image block shows, honouring a resize in progress.
pub fn preview_size(drag: Option<&ImageDrag>, block: usize) -> Option<(f32, Option<f32>)> {
    drag.filter(|d| d.block == block)
        .map(|d| (d.width, d.height))
}

impl RichEditor {
    /// Start dragging `handle` of the image in `block`.
    pub(crate) fn start_image_drag(
        &mut self,
        block: usize,
        handle: Handle,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        let Some(bounds): Option<Bounds<Pixels>> = self.image_bounds.borrow().get(&block).copied()
        else {
            return;
        };
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let stretched = matches!(
            self.model.doc.blocks.get(block),
            Some(Block { kind: BlockKind::Image(img), .. }) if img.height.is_some()
        );
        self.image_drag = Some(ImageDrag {
            block,
            handle,
            start: at,
            start_w: w,
            start_h: h,
            width: w,
            height: (stretched || handle != Handle::Corner).then_some(h),
        });
        cx.notify();
    }

    pub(crate) fn update_image_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.image_drag.as_mut() else {
            return;
        };
        let dx = f32::from(at.x - drag.start.x);
        let dy = f32::from(at.y - drag.start.y);
        match drag.handle {
            Handle::Corner => {
                drag.width = (drag.start_w + dx).clamp(MIN, MAX);
                // Corner keeps proportions: drop any stretch.
                drag.height = None;
            }
            Handle::Right => {
                drag.width = (drag.start_w + dx).clamp(MIN, MAX);
                drag.height = Some(drag.start_h);
            }
            Handle::Bottom => {
                drag.width = drag.start_w;
                drag.height = Some((drag.start_h + dy).clamp(MIN, MAX));
            }
        }
        cx.notify();
    }

    pub(crate) fn finish_image_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.image_drag.take() else {
            return;
        };
        self.edit(EditKind::Other, cx, |m| {
            if let Some(Block {
                kind: BlockKind::Image(img),
                ..
            }) = m.doc.blocks.get_mut(drag.block)
            {
                img.width = Some(drag.width.round());
                img.height = drag.height.map(f32::round);
            }
        });
        cx.notify();
    }
}

impl RichEditor {
    /// A finger that went down on `handle` and everything it does until it goes up.
    /// Returns whether the touch is this handle's, so that it does not scroll the card.
    pub(crate) fn touch_image_handle(
        &mut self,
        block: usize,
        handle: Handle,
        phase: TouchPhase,
        from: Point<Pixels>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if phase == TouchPhase::Started {
            self.start_image_drag(block, handle, from, cx);
        }
        if !self
            .image_drag
            .as_ref()
            .is_some_and(|d| d.block == block && d.handle == handle)
        {
            return false;
        }
        match phase {
            TouchPhase::Started => {}
            TouchPhase::Moved => self.update_image_drag(at, cx),
            TouchPhase::Ended => {
                self.update_image_drag(at, cx);
                self.finish_image_drag(cx);
            }
            TouchPhase::Cancelled => {
                self.image_drag = None;
                cx.notify();
            }
        }
        true
    }

    /// Make the selected picture `factor` times as large as it looks now.
    pub(crate) fn scale_image(&mut self, factor: f32, cx: &mut Context<Self>) {
        let block = self.model.caret().slot.block;
        let Some(shown) = self.image_bounds.borrow().get(&block).map(|b| b.size) else {
            return;
        };
        let scaled = |side: Pixels| (f32::from(side) * factor).clamp(MIN, MAX).round();
        self.edit(EditKind::Other, cx, |m| {
            if let Some(Block {
                kind: BlockKind::Image(img),
                ..
            }) = m.doc.blocks.get_mut(block)
            {
                img.width = Some(scaled(shown.width));
                img.height = img.height.map(|_| scaled(shown.height));
            }
        });
    }
}

/// Size of the square drawn for a handle.
pub const HANDLE: Pixels = px(10.);

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{Entity, TestAppContext, TouchDragEvent, VisualTestContext, point, size};
    use notechest_doc::{Document, Image};

    use super::*;
    use crate::editor::BlobStore;

    /// One picture, whatever is asked.
    struct Picture(Vec<u8>);

    impl BlobStore for Picture {
        fn put(&self, _: &[u8], _: &str, _: Option<&str>) -> Option<String> {
            None
        }
        fn get(&self, _: &str) -> Option<(String, Vec<u8>)> {
            Some(("image/png".into(), self.0.clone()))
        }
    }

    /// A card with one picture of `own` pixels in a window `window` wide and 700 tall.
    fn open(
        own: (u32, u32),
        window: f32,
        chosen: (Option<f32>, Option<f32>),
        cx: &mut TestAppContext,
    ) -> (Entity<RichEditor>, &mut VisualTestContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::init(cx);
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(own.0, own.1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let doc = Document {
            blocks: vec![Block::new(
                BlockKind::Image(Image {
                    blob: "a".into(),
                    mime: "image/png".into(),
                    width: chosen.0,
                    height: chosen.1,
                    alt: String::new(),
                }),
                "",
            )],
            ..Default::default()
        };
        let (editor, cx) = cx.add_window_view(|_, cx| {
            let mut editor = RichEditor::new(doc, cx);
            editor.set_blob_store(Arc::new(Picture(png.into_inner())));
            editor
        });
        cx.simulate_resize(size(px(window), px(700.)));
        settle(&editor, cx);
        (editor, cx)
    }

    /// Let the picture load and the card be drawn with it.
    fn settle(editor: &Entity<RichEditor>, cx: &mut VisualTestContext) {
        for _ in 0..5 {
            cx.run_until_parked();
            editor.update(cx, |_, cx| cx.notify());
        }
        cx.run_until_parked();
    }

    fn bounds(editor: &Entity<RichEditor>, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        editor.read_with(cx, |e, _| e.image_bounds.borrow()[&0])
    }

    /// The painted size of an 800x400 picture in a window `window` wide.
    fn painted(
        window: f32,
        chosen: (Option<f32>, Option<f32>),
        cx: &mut TestAppContext,
    ) -> (f32, f32) {
        let (editor, cx) = open((800, 400), window, chosen, cx);
        let size = bounds(&editor, cx).size;
        (size.width.into(), size.height.into())
    }

    /// The size stored in the card.
    fn chosen(
        editor: &Entity<RichEditor>,
        cx: &mut VisualTestContext,
    ) -> (Option<f32>, Option<f32>) {
        editor.read_with(cx, |e, _| match &e.document().blocks[0].kind {
            BlockKind::Image(image) => (image.width, image.height),
            _ => panic!("not a picture"),
        })
    }

    /// Half as tall as wide, but for the 2 px of the frame at each side.
    fn assert_shape((w, h): (f32, f32)) {
        assert!((h - w / 2.).abs() <= 3., "{w}x{h}");
    }

    #[gpui_kit::test]
    fn a_picture_wider_than_the_card_shrinks(cx: &mut TestAppContext) {
        let own = painted(400., (None, None), cx);
        assert!(own.0 > 300. && own.0 <= 400., "{own:?}");
        assert_shape(own);
        let chosen = painted(400., (Some(600.), None), cx);
        assert!(chosen.0 <= 400., "{chosen:?}");
        assert_shape(chosen);
        // Stretched by hand to a square, it stays one.
        let (w, h) = painted(400., (Some(600.), Some(600.)), cx);
        assert!(w <= 400. && (w - h).abs() <= 1., "{w}x{h}");
    }

    #[gpui_kit::test]
    fn a_tall_picture_is_whole_in_sight(cx: &mut TestAppContext) {
        let (editor, cx) = open((3000, 4000), 400., (None, None), cx);
        let size = bounds(&editor, cx).size;
        assert!(size.height <= px(700. * VISIBLE + 4.), "{size:?}");
        assert!((size.width / size.height - 0.75).abs() < 0.02, "{size:?}");
        // The window at hand decides, so the card does not remember it.
        assert_eq!(chosen(&editor, cx), (None, None));
    }

    #[gpui_kit::test]
    fn a_finger_on_the_corner_resizes_it(cx: &mut TestAppContext) {
        let (editor, cx) = open((800, 400), 1200., (Some(400.), None), cx);
        editor.update_in(cx, |e, window, cx| e.select_atom(0, window, cx));
        settle(&editor, cx);
        let from = bounds(&editor, cx).bottom_right();
        let mut touch = |phase, by: f32| {
            cx.simulate_event(TouchDragEvent {
                phase,
                start_position: from,
                position: from + point(px(by), px(0.)),
            });
            cx.run_until_parked();
        };
        touch(TouchPhase::Started, 0.);
        touch(TouchPhase::Moved, -60.);
        touch(TouchPhase::Ended, -100.);
        assert_eq!(chosen(&editor, cx), (Some(300.), None));

        // Taken away by the system: as it was.
        let from = bounds(&editor, cx).bottom_right();
        for (phase, by) in [
            (TouchPhase::Started, 0.),
            (TouchPhase::Moved, -80.),
            (TouchPhase::Cancelled, -80.),
        ] {
            cx.simulate_event(TouchDragEvent {
                phase,
                start_position: from,
                position: from + point(px(by), px(0.)),
            });
            cx.run_until_parked();
        }
        assert_eq!(chosen(&editor, cx), (Some(300.), None));
    }

    #[gpui_kit::test]
    fn the_menu_removes_it(cx: &mut TestAppContext) {
        let (editor, cx) = open((800, 400), 400., (None, None), cx);
        editor.update_in(cx, |e, window, cx| e.select_atom(0, window, cx));
        settle(&editor, cx);
        cx.dispatch_action(crate::editor::Backspace);
        editor.read_with(cx, |e, _| {
            let blocks = &e.document().blocks;
            assert!(!blocks.iter().any(|b| matches!(b.kind, BlockKind::Image(_))));
        });
    }

    #[gpui_kit::test]
    fn smaller_starts_from_what_is_seen(cx: &mut TestAppContext) {
        let (editor, cx) = open((800, 400), 400., (None, None), cx);
        editor.update_in(cx, |e, window, cx| e.select_atom(0, window, cx));
        settle(&editor, cx);
        let before = f32::from(bounds(&editor, cx).size.width);
        editor.update(cx, |e, cx| e.scale_image(0.8, cx));
        settle(&editor, cx);
        let after = f32::from(bounds(&editor, cx).size.width);
        assert!((after - before * 0.8).abs() <= 2., "{before} {after}");
    }

    #[gpui_kit::test]
    fn with_room_it_has_its_own_size_or_the_chosen_one(cx: &mut TestAppContext) {
        let (w, h) = painted(1200., (None, None), cx);
        assert!((w - 800.).abs() <= 4. && (h - 400.).abs() <= 4., "{w}x{h}");
        let (w, h) = painted(1200., (Some(300.), None), cx);
        assert!((w - 300.).abs() <= 4. && (h - 150.).abs() <= 4., "{w}x{h}");
    }
}
