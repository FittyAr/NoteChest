//! Remove anything that could be the user's data from a message before it is stored
//! for sending.
//!
//! Panic and error messages are written by developers, but they often embed values:
//! a `Debug`-formatted error quotes its strings, a string-slicing panic quotes the
//! text it failed on, an I/O error names a path. Those values can be card text, file
//! names or the user's account name, so they are replaced by placeholders. What is
//! left is the shape of the message, which is what groups and explains a bug.

/// Longest message kept, in characters.
const MAX_CHARS: usize = 400;

/// Who is running the app, to blank out their home folder and account name wherever
/// they appear (in paths that slipped past the other rules, for example).
#[derive(Clone, Debug, Default)]
pub struct Identity {
    home: Option<String>,
    user: Option<String>,
}

impl Identity {
    /// The home folder and account name of the current process.
    pub fn current() -> Self {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok()
            .filter(|h| h.len() > 1);
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            // A one- or two-letter name would blank out unrelated words.
            .filter(|u| u.chars().count() >= 3);
        Self { home, user }
    }

    #[cfg(test)]
    pub(crate) fn new(home: &str, user: &str) -> Self {
        Self {
            home: Some(home.to_owned()),
            user: Some(user.to_owned()),
        }
    }
}

/// `message` with quoted values, paths, URLs, e-mail addresses, long numbers and
/// identifiers replaced by placeholders, on one line and at most [`MAX_CHARS`] long.
pub fn scrub(message: &str, who: &Identity) -> String {
    let mut text = message.replace(['\r', '\n', '\t'], " ");
    if let Some(home) = &who.home {
        text = text.replace(home.as_str(), "~");
    }
    if let Some(user) = &who.user {
        text = replace_word(&text, user, "<user>");
    }
    let text = redact_quotes(&text);
    let text = redact_tokens(&text);
    truncate(&text)
}

/// Replace `word` where it is not part of a longer word, case-insensitively.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let needle = word.to_lowercase();
    // Lowercasing can change byte lengths for some scripts; then match exactly.
    if lower.len() != text.len() {
        return text.replace(word, with);
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(found) = lower[pos..].find(&needle) {
        let start = pos + found;
        let end = start + needle.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        out.push_str(&text[pos..start]);
        if boundary(before) && boundary(after) {
            out.push_str(with);
        } else {
            out.push_str(&text[start..end]);
        }
        pos = end;
    }
    out.push_str(&text[pos..]);
    out
}

/// A quoted value that names code, not data: `Result::unwrap()`, `Err`, `None`…
fn is_code_name(s: &str) -> bool {
    const NAMES: &[&str] = &["Ok", "Err", "Some", "None"];
    if NAMES.contains(&s) {
        return true;
    }
    s.len() <= 80
        && (s.contains("::") || s.ends_with("()"))
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_:()<>&[], ".contains(c))
}

/// Replace what is between backticks, double quotes or single quotes. An opening
/// backtick or double quote that is never closed hides the rest of the message.
fn redact_quotes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let is_quote = match c {
            '`' | '"' => true,
            // An apostrophe inside a word ("doesn't") is not a quote.
            '\'' => i == 0 || !chars[i - 1].is_alphanumeric(),
            _ => false,
        };
        if !is_quote {
            out.push(c);
            i += 1;
            continue;
        }
        let close = chars[i + 1..]
            .iter()
            .position(|&x| x == c)
            .map(|p| i + 1 + p);
        match close {
            Some(end) => {
                let inner: String = chars[i + 1..end].iter().collect();
                out.push(c);
                if is_code_name(&inner) || inner.is_empty() {
                    out.push_str(&inner);
                } else {
                    out.push('…');
                }
                out.push(c);
                i = end + 1;
            }
            None if c == '\'' => {
                out.push(c);
                i += 1;
            }
            None => {
                out.push(c);
                out.push('…');
                break;
            }
        }
    }
    out
}

/// Replace whole words that look like paths, URLs, e-mail addresses, identifiers or
/// long numbers.
fn redact_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(' ') {
        let (word, space) = match piece.strip_suffix(' ') {
            Some(w) => (w, " "),
            None => (piece, ""),
        };
        // Keep the punctuation that ends a sentence or a list around the word.
        let core = word.trim_end_matches([',', ';', ')', ']', '}', '.', ':']);
        let tail = &word[core.len()..];
        let core_trimmed = core.trim_start_matches(['(', '[', '{']);
        let head = &core[..core.len() - core_trimmed.len()];
        match classify(core_trimmed) {
            Some(placeholder) => {
                out.push_str(head);
                out.push_str(placeholder);
                out.push_str(tail);
            }
            None => out.push_str(word),
        }
        out.push_str(space);
    }
    out
}

fn classify(word: &str) -> Option<&'static str> {
    if word.is_empty() {
        return None;
    }
    if word.contains("://") || word.starts_with("www.") {
        return Some("<url>");
    }
    if let Some((local, domain)) = word.split_once('@')
        && !local.is_empty()
        && domain.contains('.')
    {
        return Some("<email>");
    }
    if is_path(word) {
        return Some("<path>");
    }
    let hex = word
        .chars()
        .filter(|c| c.is_ascii_hexdigit() && !c.is_ascii_digit())
        .count();
    let id_chars = word.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if id_chars && word.len() >= 16 && hex > 0 {
        return Some("<id>");
    }
    if word.chars().filter(char::is_ascii_digit).count() >= 6 {
        return Some("<n>");
    }
    None
}

fn is_path(word: &str) -> bool {
    let bytes = word.as_bytes();
    // `C:\…` or `C:/…`
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let separators = word.matches(['/', '\\']).count();
    drive
        || word.starts_with("\\\\")
        || (word.starts_with('~') && separators > 0)
        || (word.starts_with('/') && word.len() > 1)
        || separators >= 2
        // `name.ext` with a folder in front: `notes/todo.txt`
        || (separators == 1 && word.rsplit(['/', '\\']).next().is_some_and(|f| f.contains('.')))
}

fn truncate(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= MAX_CHARS {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(MAX_CHARS).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(m: &str) -> String {
        scrub(m, &Identity::new("/home/alice", "alice"))
    }

    #[test]
    fn keeps_the_shape_of_common_panics() {
        assert_eq!(
            s("called `Result::unwrap()` on an `Err` value: NotFound"),
            "called `Result::unwrap()` on an `Err` value: NotFound"
        );
        assert_eq!(
            s("index out of bounds: the len is 3 but the index is 5"),
            "index out of bounds: the len is 3 but the index is 5"
        );
    }

    #[test]
    fn hides_text_quoted_by_a_slicing_panic() {
        let m = "byte index 3 is not a char boundary; it is inside 'é' (bytes 2..4) of `Mi diario secreto`";
        let got = s(m);
        assert!(!got.contains("diario"), "{got}");
        assert!(!got.contains('é'), "{got}");
        assert!(got.starts_with("byte index 3 is not a char boundary"));
    }

    #[test]
    fn hides_debug_formatted_strings() {
        let got = s(
            r#"save card: Database(Unknown, "UNIQUE constraint failed: cards.title = 'Bank PIN 1234'")"#,
        );
        assert!(!got.contains("Bank"), "{got}");
        assert!(
            got.starts_with("save card: Database(Unknown, \"…\")"),
            "{got}"
        );
    }

    #[test]
    fn an_unclosed_quote_hides_the_rest() {
        assert_eq!(s("bad value: \"secret text and more"), "bad value: \"…");
    }

    #[test]
    fn apostrophes_in_words_are_not_quotes() {
        assert_eq!(s("doesn't exist"), "doesn't exist");
    }

    #[test]
    fn hides_paths_urls_emails_and_ids() {
        let got = s(
            "open /home/alice/Notes/diary.db failed, see C:\\Users\\alice\\x.txt or \
             https://example.com/a?b=c, mail bob@example.com, card 0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b, code 12345678",
        );
        for leak in [
            "Notes", "diary", "Users", "example", "bob", "0193a1b2", "12345678",
        ] {
            assert!(!got.contains(leak), "{leak} leaked: {got}");
        }
        assert!(got.contains("<path>") && got.contains("<url>") && got.contains("<email>"));
        assert!(got.contains("<id>") && got.contains("<n>"));
    }

    #[test]
    fn hides_the_account_name() {
        let got = s("cannot lock database held by alice (pid 42)");
        assert_eq!(got, "cannot lock database held by <user> (pid 42)");
        // Not inside other words.
        assert_eq!(s("malice"), "malice");
    }

    #[test]
    fn one_line_and_bounded() {
        let got = s(&format!("a\nb\t{}", "x ".repeat(1000)));
        assert!(!got.contains('\n'));
        assert!(got.chars().count() <= MAX_CHARS + 1);
    }

    #[test]
    fn relative_paths_with_a_file_are_hidden() {
        assert_eq!(s("missing notes/todo.txt"), "missing <path>");
        // A single slash between words is not a path.
        assert_eq!(s("read/write failed"), "read/write failed");
    }
}
