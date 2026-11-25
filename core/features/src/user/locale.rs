//! JavaScript's `a.localeCompare(b, 'en')`, which the user area sorts its users and roles by: the collation of ICU's
//! root, as Node.js and Chromium have it, for the names MongoDB allows. A helper of the port, which belongs in
//! `shared` once another area needs it.
//!
//! The order is that of ICU's root for ASCII: white space, then the punctuation and the symbols in ICU's order, then
//! the digits, then the letters, a lower-case letter before its capital only when nothing else differs (the third
//! level, compared from the left). A character beyond ASCII comes after them all, by its lower case, then its code
//! point: ICU puts an accented letter beside its letter, which this does not.

use std::cmp::Ordering;

/// The ASCII characters that are not ignored, in the order of ICU's root, a letter standing for its capital too.
const ORDER: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789abcdefghijklmnopqrstuvwxyz";

/// The weight of a character at the first level: its place in [`ORDER`], white space first, beyond ASCII after.
fn primary(character: char) -> u32 {
    let lower = character.to_ascii_lowercase();
    if let Some(at) = ORDER.find(lower) {
        return u32::try_from(at).unwrap_or(u32::MAX) + 10;
    }
    if character.is_ascii() {
        // Tab, line feed and the other white space before the space; the other control characters with it.
        return u32::from(character).min(9);
    }
    let lower = character.to_lowercase().next().unwrap_or(character);
    1_000 + u32::from(lower)
}

/// Compares two texts as `localeCompare(…, 'en')` does.
#[must_use]
pub fn locale_compare(first: &str, second: &str) -> Ordering {
    let weights = |text: &str| text.chars().map(primary).collect::<Vec<_>>();
    let cases = |text: &str| text.chars().map(char::is_uppercase).collect::<Vec<_>>();
    weights(first).cmp(&weights(second)).then_with(|| cases(first).cmp(&cases(second))).then_with(|| first.cmp(second))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn sorts_as_node_sorts_with_locale_compare_en() {
        // The order Node.js 24 gives these texts.
        let mut texts = vec![
            "a", "A", "ab", "Ab", "aB", "a-b", "ab-", "a_b", "a1", "a10", "a2", "B", "b", "e", "f", "E", "eb", "admin",
            "Admin", "a b", "ab", "test", "test1", "Test", "t-e",
        ];
        texts.sort_by(|one, other| locale_compare(one, other));
        assert_eq!(
            texts,
            vec![
                "a", "A", "a b", "a_b", "a-b", "a1", "a10", "a2", "ab", "ab", "aB", "Ab", "ab-", "admin", "Admin", "b",
                "B", "e", "E", "eb", "f", "t-e", "test", "Test", "test1",
            ]
        );
        let mut ascii: Vec<char> = (32u8..127).map(char::from).collect();
        ascii.sort_by(|one, other| locale_compare(&one.to_string(), &other.to_string()));
        assert_eq!(
            ascii.into_iter().collect::<String>(),
            " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789aAbBcCdDeEfFgGhHiIjJkKlLmMnNoOpPqQrRsStTuUvVwWxXyYzZ"
        );
    }
}
