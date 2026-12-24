//! Right-to-left text (Hebrew, Arabic, Persian, …).
//!
//! The platforms shape a line and put its glyphs in visual order, but GPUI wraps and
//! paints from left to right. So a paragraph with right-to-left text is cut into
//! [`rows`] and each one is shaped by itself; [`fix_row`] checks the places of the glyphs
//! against the direction of the whole paragraph. The hit-testing helpers understand the
//! result.
//!
//! For plain labels outside the editor, [`display`] returns a string already in
//! visual order (with Arabic letters reshaped to their presentation forms, so the
//! reversed text still joins correctly).

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::{LineLayout, Pixels, ShapedRun, WrappedLine, WrappedLineLayout, px};
use unicode_bidi::{BidiInfo, Level};

/// Whether `text` contains any right-to-left character.
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(notechest_doc::bidi::is_rtl_char)
}

/// Whether a paragraph's first strong character is right-to-left (it should be
/// aligned to the right).
pub fn is_rtl_paragraph(text: &str) -> bool {
    // Same rule as the exporters, so a card reads the same on screen and on paper.
    notechest_doc::bidi::is_rtl_paragraph(text)
}

/// The paragraph's base level: right-to-left when its first strong character is.
fn base_level(text: &str) -> Level {
    if is_rtl_paragraph(text) {
        Level::rtl()
    } else {
        Level::ltr()
    }
}

/// Embedding level of every byte of `text`.
fn levels(text: &str) -> Vec<Level> {
    BidiInfo::new(text, Some(base_level(text))).levels
}

/// The glyphs of one or more characters that are drawn as a unit: a letter and its marks.
struct Cluster {
    /// Byte offset in the text.
    index: usize,
    left: Pixels,
    right: Pixels,
    rtl: bool,
    /// Run and glyph of each part, in paint order.
    glyphs: Vec<(usize, usize)>,
}

/// The clusters of a line without wrapping, from left to right.
fn clusters(layout: &LineLayout, levels: &[Level]) -> Vec<Cluster> {
    let mut by_index: BTreeMap<usize, Cluster> = BTreeMap::new();
    for (r, run) in layout.runs.iter().enumerate() {
        for (g, glyph) in run.glyphs.iter().enumerate() {
            let x = glyph.position.x;
            let cluster = by_index.entry(glyph.index).or_insert_with(|| Cluster {
                index: glyph.index,
                left: x,
                right: x,
                rtl: levels.get(glyph.index).is_some_and(|l| l.is_rtl()),
                glyphs: Vec::new(),
            });
            // A mark is drawn where its letter wants it, not at the edge of the cluster.
            cluster.left = cluster.left.min(x);
            cluster.glyphs.push((r, g));
        }
    }
    let mut out: Vec<Cluster> = by_index.into_values().collect();
    out.sort_by(|a, b| {
        // Something without width (a zero-width non-joiner) is before its neighbour.
        let same_place = if a.rtl && b.rtl {
            b.index.cmp(&a.index)
        } else {
            a.index.cmp(&b.index)
        };
        f32::from(a.left)
            .total_cmp(&f32::from(b.left))
            .then(same_place)
    });
    let mut right = layout.width;
    for cluster in out.iter_mut().rev() {
        cluster.right = right.max(cluster.left);
        right = cluster.left;
    }
    out
}

/// Where the rows of a paragraph with right-to-left text begin and end. GPUI wraps a line
/// as it paints it, from left to right, so it cannot do it for these.
pub(crate) fn rows(text: &str, layout: &LineLayout, wrap: Option<Pixels>) -> Vec<Range<usize>> {
    let Some(wrap) = wrap.filter(|wrap| layout.width > *wrap) else {
        return std::iter::once(0..text.len()).collect();
    };
    let mut widths: Vec<(usize, Pixels)> = clusters(layout, &levels(text))
        .iter()
        .map(|c| (c.index, c.right - c.left))
        .collect();
    widths.sort_by_key(|(index, _)| *index);
    let mut rows = Vec::new();
    let (mut start, mut row, mut word) = (0, px(0.), px(0.));
    let mut word_start = 0;
    for (index, width) in widths {
        if text[..index].ends_with(' ') && index > word_start {
            word_start = index;
            word = px(0.);
        }
        // A space at the end of a row hangs out of it.
        if row + width > wrap && index > start && !text[index..].starts_with(' ') {
            // A word wider than the row is cut.
            let cut = if word_start > start {
                word_start
            } else {
                index
            };
            rows.push(start..cut);
            row = if cut == index { px(0.) } else { word };
            start = cut;
        }
        row += width;
        word += width;
    }
    rows.push(start..text.len());
    rows
}

/// Lay out one row (`range` of `text`) by the Unicode bidirectional algorithm.
///
/// The platforms already order the text of a line, but each decides on its own which way
/// the line reads, and a row does not know how its paragraph begins. The clusters that are
/// out of place move here. The glyphs are left in the order of the text, which is what GPUI
/// needs to paint each one in its own colour. Returns `None` without right-to-left text.
fn reorder(text: &str, range: Range<usize>, layout: &LineLayout) -> Option<LineLayout> {
    if !has_rtl(text) {
        return None;
    }
    let info = BidiInfo::new(text, Some(base_level(text)));
    let para = info
        .paragraphs
        .iter()
        .find(|p| p.range.contains(&range.start))?;
    let (levels, runs) = info.visual_runs(para, range.clone());
    let placed = clusters(layout, levels.get(range.clone())?);
    let mut order: Vec<&Cluster> = Vec::with_capacity(placed.len());
    for run in runs {
        let from = order.len();
        let rtl = levels.get(run.start).is_some_and(|l| l.is_rtl());
        order.extend(
            placed
                .iter()
                .filter(|c| run.contains(&(range.start + c.index))),
        );
        order[from..].sort_by_key(|c| c.index);
        if rtl {
            order[from..].reverse();
        }
    }
    let ordered = order
        .iter()
        .map(|c| c.index)
        .eq(placed.iter().map(|c| c.index));
    let mut moved: Vec<(&Cluster, Pixels)> = Vec::with_capacity(order.len());
    let mut x = px(0.);
    for cluster in order {
        moved.push((cluster, if ordered { px(0.) } else { x - cluster.left }));
        x += cluster.right - cluster.left;
    }
    moved.sort_by_key(|(cluster, _)| cluster.index);
    let mut runs: Vec<ShapedRun> = Vec::new();
    for (cluster, by) in moved {
        for (r, g) in &cluster.glyphs {
            let font_id = layout.runs[*r].font_id;
            let mut glyph = layout.runs[*r].glyphs[*g].clone();
            glyph.position.x += by;
            match runs.last_mut().filter(|run| run.font_id == font_id) {
                Some(run) => run.glyphs.push(glyph),
                None => runs.push(ShapedRun {
                    font_id,
                    glyphs: std::iter::once(glyph).collect(),
                }),
            }
        }
    }
    Some(LineLayout {
        font_size: layout.font_size,
        width: layout.width,
        ascent: layout.ascent,
        descent: layout.descent,
        runs,
        len: layout.len,
    })
}

/// Put the glyphs of `line` in their places. It is the row `range` of the paragraph `text`,
/// shaped by itself.
pub(crate) fn fix_row(line: &mut WrappedLine, text: &str, range: Range<usize>) {
    let Some(fixed) = reorder(text, range, &line.unwrapped_layout) else {
        return;
    };
    let layout: &mut Arc<WrappedLineLayout> = &mut *line;
    *layout = Arc::new(WrappedLineLayout {
        unwrapped_layout: Arc::new(fixed),
        wrap_boundaries: Default::default(),
        wrap_width: None,
    });
}

fn next_char(text: &str, index: usize) -> usize {
    text[index.min(text.len())..]
        .chars()
        .next()
        .map_or(text.len(), |c| index + c.len_utf8())
}

/// x of the caret before byte `index`, understanding right-to-left runs.
pub fn x_for_index(text: &str, layout: &LineLayout, index: usize) -> Pixels {
    if !has_rtl(text) {
        return layout.x_for_index(index);
    }
    let cells = clusters(layout, &levels(text));
    if let Some(c) = cells.iter().find(|c| c.index == index) {
        return if c.rtl { c.right } else { c.left };
    }
    // End of the line (or inside a cluster): after the logically last glyph.
    match cells
        .iter()
        .filter(|c| c.index < index)
        .max_by_key(|c| c.index)
    {
        Some(c) if c.rtl => c.left,
        Some(c) => c.right,
        None => px(0.),
    }
}

/// The caret offset closest to `x`.
pub fn index_for_x(text: &str, layout: &LineLayout, x: Pixels) -> usize {
    if !has_rtl(text) {
        return layout.closest_index_for_x(x);
    }
    let cells = clusters(layout, &levels(text));
    let Some(cell) = cells.iter().find(|c| x < c.right).or_else(|| cells.last()) else {
        return 0;
    };
    let before = x < (cell.left + cell.right) / 2.;
    // In right-to-left text the logical start of a glyph is its right edge.
    if before != cell.rtl {
        cell.index
    } else {
        next_char(text, cell.index)
    }
}

/// A label in visual order for widgets that lay text out left to right only.
pub fn display(text: &str) -> String {
    notechest_i18n::visual(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(glyphs: &[&[(usize, f32)]], width: f32) -> LineLayout {
        use gpui_kit::{FontId, GlyphId, ShapedGlyph, ShapedRun, point};
        LineLayout {
            font_size: px(14.),
            width: px(width),
            ascent: px(10.),
            descent: px(4.),
            runs: glyphs
                .iter()
                .map(|run| ShapedRun {
                    font_id: FontId(0),
                    glyphs: run
                        .iter()
                        .map(|(index, x)| ShapedGlyph {
                            id: GlyphId(0),
                            position: point(px(*x), px(0.)),
                            index: *index,
                            is_emoji: false,
                        })
                        .collect(),
                })
                .collect(),
            len: 7,
        }
    }

    fn positions(l: &LineLayout) -> Vec<(usize, f32)> {
        let mut v: Vec<(usize, f32)> = l
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(|g| (g.index, f32::from(g.position.x))))
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v
    }

    #[test]
    fn reorders_rtl_paragraph_with_digits() {
        // "אב 12" shaped in logical order: alef, bet, space, then the digits.
        let text = "\u{5d0}\u{5d1} 12";
        let l = layout(
            &[&[(0, 0.), (2, 10.), (4, 20.)], &[(5, 25.), (6, 33.)]],
            41.,
        );
        let fixed = reorder(text, 0..text.len(), &l).unwrap();
        // Visual order, left to right: "12", space, bet, alef.
        assert_eq!(
            positions(&fixed),
            [(5, 0.), (6, 8.), (4, 16.), (2, 21.), (0, 31.)]
        );
        // Hit testing: the caret before alef (offset 0) sits at its right edge.
        assert_eq!(f32::from(x_for_index(text, &fixed, 0)), 41.);
        assert_eq!(index_for_x(text, &fixed, px(40.)), 0);
        assert!(reorder("plain", 0..5, &l).is_none());
    }

    #[test]
    fn ltr_paragraph_keeps_latin_order() {
        // Latin first, so the paragraph stays left to right; only "אב" turns around.
        let text = "ab \u{5d0}\u{5d1}";
        let l = layout(&[&[(0, 0.), (1, 8.), (2, 16.)], &[(3, 21.), (5, 31.)]], 41.);
        let fixed = reorder(text, 0..text.len(), &l).unwrap();
        assert_eq!(
            positions(&fixed),
            [(0, 0.), (1, 8.), (2, 16.), (5, 21.), (3, 31.)]
        );
    }

    #[test]
    fn keeps_what_the_platform_placed() {
        // "אב 12" as the platforms give it: in visual order, painted from right to left.
        let text = "\u{5d0}\u{5d1} 12";
        let visual = [(5, 0.), (6, 8.), (4, 16.), (2, 21.), (0, 31.)];
        let l = layout(&[&[(0, 31.), (2, 21.), (4, 16.)], &[(6, 8.), (5, 0.)]], 41.);
        let fixed = reorder(text, 0..text.len(), &l).unwrap();
        assert_eq!(positions(&fixed), visual);
        // GPUI gives each glyph its style while the offsets grow.
        let painted: Vec<usize> = fixed
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(|g| g.index))
            .collect();
        assert_eq!(painted, [0, 2, 4, 5, 6]);
    }

    #[test]
    fn marks_stay_on_their_letter() {
        // "אָב": the mark under alef has a place of its own, 3 px into the letter.
        let text = "\u{5d0}\u{5b8}\u{5d1}";
        let logical = layout(&[&[(0, 0.), (0, 3.), (4, 10.)]], 18.);
        let fixed = reorder(text, 0..text.len(), &logical).unwrap();
        assert_eq!(positions(&fixed), [(4, 0.), (0, 8.), (0, 11.)]);
        // The caret goes to the edges of the letter, not to the mark.
        assert_eq!(f32::from(x_for_index(text, &fixed, 0)), 18.);
        assert_eq!(f32::from(x_for_index(text, &fixed, 4)), 8.);
        assert_eq!(index_for_x(text, &fixed, px(17.)), 0);
    }

    #[test]
    fn a_row_reads_in_the_direction_of_its_paragraph() {
        // The second row of a Hebrew paragraph begins with "ab": the platform, which only
        // sees the row, puts it to the left of "א".
        let text = "\u{5d1} ab \u{5d0}";
        let l = layout(&[&[(0, 0.), (1, 8.), (2, 16.), (3, 20.)]], 30.);
        let fixed = reorder(text, 3..text.len(), &l).unwrap();
        assert_eq!(positions(&fixed), [(3, 0.), (2, 10.), (0, 14.), (1, 22.)]);
    }

    #[test]
    fn rows_are_cut_in_the_order_of_the_text() {
        // Three words of two letters, 10 px each letter and 5 px each space, painted from
        // right to left.
        let text = "\u{5d0}\u{5d1} \u{5d2}\u{5d3} \u{5d4}\u{5d5}";
        let glyphs = [
            (0, 60.),
            (2, 50.),
            (4, 45.),
            (5, 35.),
            (7, 25.),
            (9, 20.),
            (10, 10.),
            (12, 0.),
        ];
        let l = layout(&[&glyphs], 70.);
        let cut = |wrap: Option<f32>| -> Vec<(usize, usize)> {
            rows(text, &l, wrap.map(px))
                .iter()
                .map(|r| (r.start, r.end))
                .collect()
        };
        assert_eq!(cut(Some(70.)), [(0, 14)]);
        assert_eq!(cut(Some(50.)), [(0, 10), (10, 14)]);
        assert_eq!(cut(Some(26.)), [(0, 5), (5, 10), (10, 14)]);
        // Not even a word fits.
        assert_eq!(
            cut(Some(12.)),
            [(0, 2), (2, 5), (5, 7), (7, 10), (10, 12), (12, 14)]
        );
        assert_eq!(cut(None), [(0, 14)]);
    }

    #[test]
    fn detects_direction() {
        assert!(!has_rtl("hello 你好"));
        assert!(has_rtl("שלום"));
        assert!(is_rtl_paragraph("שלום world"));
        assert!(!is_rtl_paragraph("hello שלום"));
        assert!(is_rtl_paragraph("123 مرحبا"));
    }
}
