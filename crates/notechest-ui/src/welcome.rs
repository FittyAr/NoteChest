//! The card created on first run.

use notechest_doc::Document;
use notechest_editor::touch;

/// What it says with a keyboard and with fingers.
const BODIES: [&str; 2] = ["welcome.body", "welcome.body_phone"];

pub fn welcome_document() -> Document {
    notechest_doc::from_markdown(&notechest_i18n::t_raw(BODIES[usize::from(touch::PHONE)]))
}

/// Whether `content` is the welcome card as it was created, in any language.
pub fn is_welcome(content: &str) -> bool {
    notechest_i18n::available_locales().iter().any(|locale| {
        BODIES.iter().any(|key| {
            let body = notechest_i18n::t_raw_in(locale, key);
            notechest_doc::from_markdown(&body).to_json() == content
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_untouched_welcome_card_is_recognised() {
        let mut body = notechest_i18n::t_raw_in("es", "welcome.body");
        let json = notechest_doc::from_markdown(&body).to_json();
        assert!(is_welcome(&json));
        let phone = notechest_i18n::t_raw_in("en", "welcome.body_phone");
        assert!(is_welcome(&notechest_doc::from_markdown(&phone).to_json()));
        body.push_str("\nmine");
        assert!(!is_welcome(&notechest_doc::from_markdown(&body).to_json()));
    }
}
