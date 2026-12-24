//! Visual ordering of right-to-left text for widgets without bidi support.

use unicode_bidi::BidiInfo;

/// Whether `text` contains any right-to-left character (Hebrew, Arabic, …).
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
    })
}

/// Left-to-right mark and override, before text that is already in visual order. Without them the
/// platforms that order the text themselves (all but Windows) would turn it round again.
const ORDERED: &str = "\u{200E}\u{202D}";
/// The end of the override.
const END: char = '\u{202C}';

fn is_mark(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{202D}' | END)
}

/// Whether `text` comes out of [`visual`] as text to be read from right to left.
pub fn is_visual(text: &str) -> bool {
    text.contains(ORDERED)
}

/// The words of a text in visual order ([`is_visual`]), in the order they are read. A line of
/// them that breaks has to break between these: the end of the string is the start of the text.
pub fn visual_words(text: &str) -> Vec<String> {
    let bare: String = text.chars().filter(|c| !is_mark(*c)).collect();
    bare.split(' ')
        .rev()
        .filter(|word| !word.is_empty())
        .map(|word| {
            if has_rtl(word) {
                format!("{ORDERED}{word}{END}")
            } else {
                word.to_owned()
            }
        })
        .collect()
}

/// A label in visual order for widgets that lay text out left to right only.
pub fn visual(text: &str) -> String {
    if !has_rtl(text) {
        return text.to_owned();
    }
    // Line by line: the end of a line must not be turned round with its text.
    text.split('\n')
        .map(visual_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn visual_line(text: &str) -> String {
    let shaped = ar_reshaper::reshape_line(text);
    let info = BidiInfo::new(&shaped, None);
    let mut out = String::with_capacity(shaped.len() + 9);
    for para in &info.paragraphs {
        let line = para.range.clone();
        let (levels, runs) = info.visual_runs(para, line);
        let ordered = runs.iter().any(|run| levels[run.start].is_rtl());
        if ordered {
            out.push_str(ORDERED);
        }
        for run in runs {
            let piece = &shaped[run.clone()];
            if levels[run.start].is_rtl() {
                let letters = piece.chars().rev().filter(|c| !is_mark(*c));
                out.extend(letters.map(mirror_bracket));
            } else {
                // A name put into the text may be in visual order already.
                out.extend(piece.chars().filter(|c| !is_mark(*c)));
            }
        }
        if ordered {
            out.push(END);
        }
    }
    out
}

fn mirror_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(s: &str) -> String {
        let out = visual(s);
        assert_eq!(is_visual(&out), has_rtl(s));
        out.chars().filter(|c| !is_mark(*c)).collect()
    }

    #[test]
    fn display_reorders_hebrew() {
        assert_eq!(display("abc"), "abc");
        // Hebrew has no joining forms: plain reversal of the RTL run.
        assert_eq!(display("שלום"), "םולש");
        assert_eq!(display("a שלום b"), "a םולש b");
        // Digits keep their order inside right-to-left text.
        assert_eq!(display("שלום 12"), "12 םולש");
    }

    #[test]
    fn display_reshapes_arabic() {
        let out = display("لا");
        // Lam-alef becomes a single presentation-form ligature.
        assert_eq!(out.chars().count(), 1);
        assert!(out.chars().all(|c| ('\u{FB50}'..='\u{FEFF}').contains(&c)));
    }

    #[test]
    fn a_name_in_visual_order_is_not_turned_round_again() {
        let name = visual("שלום");
        assert_eq!(display(&format!("אבג {name}")), display("אבג שלום"));
    }

    #[test]
    fn lines_stay_in_their_order() {
        assert_eq!(display("שלום\nאבג\nabc"), "םולש\nגבא\nabc");
    }

    #[test]
    fn words_come_in_the_order_they_are_read() {
        let words = |s: &str| -> Vec<String> {
            visual_words(&visual(s))
                .iter()
                .map(|w| w.chars().filter(|c| !is_mark(*c)).collect())
                .collect()
        };
        assert_eq!(words("שלום אבג"), ["םולש", "גבא"]);
        // Placed from right to left, these read "NoteChest 2" from left to right.
        assert_eq!(words("אבג NoteChest 2"), ["גבא", "2", "NoteChest"]);
    }
}
