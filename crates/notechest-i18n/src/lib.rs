//! Localization for NoteChest.
//!
//! Strings live in `locales/<lang>.yml` at the repository root and are compiled in.
//! English (`en`) is the source language and the fallback for missing keys.

rust_i18n::i18n!("../../locales", fallback = "en");

mod visual;
pub use visual::{has_rtl, is_visual, visual, visual_words};

/// Locales written right to left.
const RTL_LOCALES: &[&str] = &["ar", "fa", "he", "ur"];

/// Whether the current locale is written right to left.
pub fn is_rtl_locale() -> bool {
    let locale = locale();
    let lang = locale.split(['-', '_']).next().unwrap_or_default();
    RTL_LOCALES.contains(&lang)
}

/// Prepare a UI string for display: right-to-left text is put in visual order,
/// because the UI toolkit lays text out left to right only.
fn for_display(s: String) -> String {
    if is_rtl_locale() || has_rtl(&s) {
        visual(&s)
    } else {
        s
    }
}

/// Translate `key` in the current locale, ready to show in the UI.
pub fn t(key: &str) -> String {
    for_display(t_raw(key))
}

/// Translate `key` in logical order, for text that is stored or exported (card
/// titles, the welcome card) rather than shown directly.
pub fn t_raw(key: &str) -> String {
    rust_i18n::t!(key).into_owned()
}

/// [`t_raw`] in a given language.
pub fn t_raw_in(locale: &str, key: &str) -> String {
    rust_i18n::t!(key, locale = locale).into_owned()
}

/// Translate `key`, substitute `%{name}` placeholders and prepare it for display.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    for_display(substitute(&t_raw(key), args))
}

/// Replace every `%{name}` in `template` in a single pass. Values are inserted
/// verbatim: a value that itself contains `%{other}` (a card title, a file name) is
/// never expanded by a later argument.
fn substitute(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("%{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let value = after
            .find('}')
            .and_then(|end| Some((args.iter().find(|(n, _)| *n == &after[..end])?.1, end)));
        match value {
            Some((value, end)) => {
                out.push_str(value);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("%{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Set the UI locale (e.g. `"en"`, `"es"`). Unknown locales fall back to English.
pub fn set_locale(locale: &str) {
    rust_i18n::set_locale(locale);
}

/// The current UI locale code (e.g. `"en"`).
pub fn locale() -> String {
    rust_i18n::locale().to_string()
}

/// What a user who has not chosen a language has: the one of the system.
pub const SYSTEM_LANGUAGE: &str = "";

static SYSTEM_TAGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Say which languages the user of the system prefers, best first, as BCP 47 tags. For
/// phones, where only the system's own interfaces know all of them. The first call counts.
pub fn set_system_languages(tags: Vec<String>) {
    let _ = SYSTEM_TAGS.set(tags);
}

/// The compiled-in locale closest to the operating system's languages, or `"en"`.
pub fn system_locale() -> String {
    let available = available_locales();
    let told = SYSTEM_TAGS.get().into_iter().flatten().cloned();
    told.chain(sys_locale::get_locales())
        .find_map(|tag| best_match(&tag, &available))
        .unwrap_or_else(|| "en".to_owned())
}

/// The locale for the language of a user: the one they chose, or the one of the system if
/// they chose none (or one that this version does not have).
pub fn resolve(language: &str) -> String {
    if language != SYSTEM_LANGUAGE && available_locales().iter().any(|l| l == language) {
        language.to_owned()
    } else {
        system_locale()
    }
}

/// The locale in `available` for a BCP 47 tag such as `es-AR`, `pt_PT` or
/// `zh-Hans-CN`: an exact match first, then the same language in another region.
fn best_match(tag: &str, available: &[String]) -> Option<String> {
    let tag = tag
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-");
    if let Some(exact) = available.iter().find(|l| l.eq_ignore_ascii_case(&tag)) {
        return Some(exact.clone());
    }
    let language = tag
        .split('-')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if language.is_empty() {
        return None;
    }
    available
        .iter()
        .find(|l| {
            l.split('-')
                .next()
                .is_some_and(|p| p.eq_ignore_ascii_case(&language))
        })
        .cloned()
}

/// A locale's name in its own language, ready to show in a language picker
/// (Arabic and Persian names are put in visual order like other UI strings).
pub fn language_name(code: &str) -> String {
    let name = native_name(code);
    if has_rtl(&name) { visual(&name) } else { name }
}

fn native_name(code: &str) -> String {
    match code {
        "en" => "English".into(),
        "es" => "Español".into(),
        "pt-BR" | "pt_BR" => "Português (Brasil)".into(),
        "fr" => "Français".into(),
        "de" => "Deutsch".into(),
        "ru" => "Русский".into(),
        "zh" | "zh-CN" => "中文".into(),
        "hi" => "हिन्दी".into(),
        "ar" => "العربية".into(),
        "bn" => "বাংলা".into(),
        "ja" => "日本語".into(),
        "ko" => "한국어".into(),
        "it" => "Italiano".into(),
        "tr" => "Türkçe".into(),
        "vi" => "Tiếng Việt".into(),
        "id" => "Bahasa Indonesia".into(),
        "pl" => "Polski".into(),
        "uk" => "Українська".into(),
        "nl" => "Nederlands".into(),
        "th" => "ไทย".into(),
        "fa" => "فارسی".into(),
        other => other.to_owned(),
    }
}

/// Locales compiled into the binary.
pub fn available_locales() -> Vec<String> {
    let mut v: Vec<String> = rust_i18n::available_locales!()
        .into_iter()
        .map(|l| l.to_string())
        .collect();
    v.sort();
    v
}

/// Relative time like "5 min ago" for lists.
pub fn relative_time(millis: i64) -> String {
    let now = jiff::Timestamp::now().as_millisecond();
    let secs = (now - millis).max(0) / 1000;
    match secs {
        0..=59 => t("time.just_now"),
        60..=3599 => t_args("time.minutes_ago", &[("n", &(secs / 60).to_string())]),
        3600..=86_399 => t_args("time.hours_ago", &[("n", &(secs / 3600).to_string())]),
        86_400..=604_799 => t_args("time.days_ago", &[("n", &(secs / 86_400).to_string())]),
        _ => format_date(millis),
    }
}

/// `YYYY-MM-DD HH:MM` in local time.
pub fn format_date(millis: i64) -> String {
    jiff::Timestamp::from_millisecond(millis)
        .map(|ts| {
            ts.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_and_substitutes() {
        set_locale("en");
        assert_eq!(t("app.name"), "NoteChest");
        assert_eq!(t_args("test.greeting", &[("name", "Ada")]), "Hello, Ada!");
        assert!(available_locales().contains(&"en".to_owned()));
        assert!(!is_rtl_locale());
    }

    #[test]
    fn system_tags_map_to_compiled_locales() {
        let available: Vec<String> = ["en", "es", "pt-BR", "zh"]
            .into_iter()
            .map(String::from)
            .collect();
        let m = |tag: &str| best_match(tag, &available);
        assert_eq!(m("es-AR").as_deref(), Some("es"));
        assert_eq!(m("es_ES.UTF-8").as_deref(), Some("es"));
        assert_eq!(m("pt-BR").as_deref(), Some("pt-BR"));
        assert_eq!(m("pt-PT").as_deref(), Some("pt-BR"));
        assert_eq!(m("zh-Hans-CN").as_deref(), Some("zh"));
        assert_eq!(m("EN-us").as_deref(), Some("en"));
        assert_eq!(m("sw-KE"), None);
        assert_eq!(m(""), None);
        // Every compiled locale has a display name of its own.
        for code in available_locales() {
            assert_ne!(native_name(&code), code, "{code}");
        }
    }

    #[test]
    fn a_chosen_language_wins_over_the_one_of_the_system() {
        set_system_languages(vec!["sw-KE".into(), "fr-CA".into(), "de".into()]);
        // The first one that there is a translation for.
        assert_eq!(system_locale(), "fr");
        assert_eq!(resolve(SYSTEM_LANGUAGE), "fr");
        assert_eq!(resolve("es"), "es");
        assert_eq!(resolve("en"), "en");
        assert_eq!(resolve("xx"), "fr");
    }

    #[test]
    fn substitution_is_single_pass() {
        let args = [("title", "%{count} cards"), ("count", "3")];
        assert_eq!(substitute("%{title}: %{count}", &args), "%{count} cards: 3");
        // Unknown and unterminated placeholders stay as they are.
        assert_eq!(substitute("%{nope} %{count", &args), "%{nope} %{count");
        assert_eq!(substitute("100%{count}%", &args), "1003%");
    }

    /// The names between `%{` and `}`, sorted.
    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<&str> = text
            .split("%{")
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn every_language_has_every_text() {
        let messages = |locale: &str| -> std::collections::BTreeMap<String, String> {
            _rust_i18n_backend()
                .messages_for_locale(locale)
                .unwrap_or_default()
                .into_iter()
                .map(|(key, text)| (key.into_owned(), text.into_owned()))
                .collect()
        };
        let english = messages("en");
        assert!(english.len() > 500);
        let mut wrong = Vec::new();
        for locale in available_locales() {
            let texts = messages(&locale);
            for (key, text) in &english {
                match texts.get(key) {
                    None => wrong.push(format!("{locale}: {key} is missing")),
                    Some(own) if placeholders(own) != placeholders(text) => {
                        wrong.push(format!("{locale}: {key} has other placeholders"));
                    }
                    Some(_) => {}
                }
            }
            for key in texts.keys().filter(|key| !english.contains_key(*key)) {
                wrong.push(format!("{locale}: {key} is not in English"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
