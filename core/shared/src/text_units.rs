//! Text cut for showing without splitting what must stay whole: an escape (`\xNN`, `\"`) or a character of several
//! bytes. Used by `runner.step-text` for long values, and for the numbers the cards write with thousands separators.
//! Ported from `src/shared/text-units.ts`.

use serde::{Deserialize, Serialize};

// The rules of JavaScript's texts are in `crate::js`; these names stay here for the imports written before it.
pub use crate::js::{is_js_space, js_number_text, js_slice, js_trim};

/// A text cut to its first units, and what says how much was left out (empty when nothing was).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct CutText {
    /// The units kept, joined.
    pub text: String,
    /// `… (1,804 more)`, or empty.
    pub more: String,
}

/// The first `most` units, and `… (1,804 more)` when there were more.
#[must_use]
pub fn cut_units<T: AsRef<str>>(units: &[T], most: usize) -> CutText {
    if units.len() <= most {
        return CutText { text: joined(units), more: String::new() };
    }
    let left_out = units.len() - most;
    #[allow(clippy::cast_precision_loss)]
    let more = format!("… ({} more)", group_thousands(left_out as f64));
    CutText { text: joined(units.get(..most).unwrap_or_default()), more }
}

fn joined<T: AsRef<str>>(units: &[T]) -> String {
    units.iter().map(AsRef::as_ref).collect()
}

/// A whole number with a comma every three digits, as the cards write it: `52,310`. A fraction is dropped.
#[must_use]
pub fn group_thousands(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let digits = js_number_text(value.abs().trunc());
    format!("{sign}{}", with_commas(&digits))
}

/// A comma before every group of three digits that ends a run of digits, where the run does not start: what the
/// pattern `\B(?=(\d{3})+(?!\d))` of the TypeScript finds.
fn with_commas(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut written = String::with_capacity(text.len() + text.len() / 3);
    for (index, character) in characters.iter().enumerate() {
        if index > 0 && is_word(characters.get(index - 1)) {
            let run =
                characters.get(index..).unwrap_or_default().iter().take_while(|each| each.is_ascii_digit()).count();
            if run > 0 && run.is_multiple_of(3) {
                written.push(',');
            }
        }
        written.push(*character);
    }
    written
}

fn is_word(character: Option<&char>) -> bool {
    character.is_some_and(|each| each.is_ascii_alphanumeric() || *each == '_')
}

/// The characters of a text, a character of several code units staying whole.
#[must_use]
pub fn characters(text: &str) -> Vec<String> {
    text.chars().map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_the_thousands_of_a_whole_number() {
        assert_eq!(group_thousands(52_310.0), "52,310");
        assert_eq!(group_thousands(999.0), "999");
        assert_eq!(group_thousands(1_000_000.0), "1,000,000");
        assert_eq!(group_thousands(-1804.7), "-1,804");
        assert_eq!(group_thousands(0.0), "0");
    }

    #[test]
    fn cuts_units_and_says_how_many_were_left_out() {
        let units = characters(&"a".repeat(2004));
        let cut = cut_units(&units, 200);
        assert_eq!(cut.text, "a".repeat(200));
        assert_eq!(cut.more, "… (1,804 more)");
        assert_eq!(cut_units(&["a", "b"], 2), CutText { text: "ab".into(), more: String::new() });
        assert_eq!(characters("é😀"), vec!["é".to_owned(), "😀".to_owned()]);
    }

    #[test]
    fn groups_the_thousands_of_a_number_written_with_an_exponent() {
        assert_eq!(group_thousands(1e21), "1e+21");
    }
}
