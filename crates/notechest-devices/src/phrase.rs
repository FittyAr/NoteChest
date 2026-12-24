//! Checking that the recovery phrase was written down.

use notechest_sync::RecoveryPhrase;

/// Words of a recovery phrase.
pub const WORDS: usize = 24;
/// How many of them are asked for.
pub const CHECKED: usize = 3;

/// Which words of a new phrase to ask for, one of each third, to see that it was written down.
pub fn words_to_check(random: [u8; CHECKED]) -> [usize; CHECKED] {
    let third = WORDS / CHECKED;
    std::array::from_fn(|i| i * third + usize::from(random[i]) % third)
}

/// Whether `typed` are the words of `phrase` that were asked for.
pub fn matches(phrase: &str, asked: &[usize; CHECKED], typed: &[String; CHECKED]) -> bool {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    asked.iter().zip(typed).all(|(i, w)| {
        words
            .get(*i)
            .is_some_and(|x| *x == RecoveryPhrase::tidy(w).as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_of_each_third_is_checked() {
        for random in [[0, 0, 0], [255, 255, 255], [7, 8, 9]] {
            let asked = words_to_check(random);
            assert!(
                asked.iter().enumerate().all(|(i, w)| w / 8 == i),
                "{asked:?}"
            );
        }
        let phrase: Vec<String> = ('a'..='x').map(|c| format!("w{c}")).collect();
        let phrase = phrase.join(" ");
        let typed = |a: &str, b: &str, c: &str| [a.to_owned(), b.to_owned(), c.to_owned()];
        let asked = [1, 9, 23];
        assert!(matches(&phrase, &asked, &typed(" Wb", "Wj. ", "WX")));
        assert!(!matches(&phrase, &asked, &typed("wb", "wj", "wy")));
        assert!(!matches(&phrase, &asked, &typed("wb", "wj", "")));
    }
}
