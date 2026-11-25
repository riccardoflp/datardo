//! Text cut for showing without splitting what must stay whole: an escape (`\xNN`, `\"`) or a character of several
//! bytes. Used by `runner.step-text` for long values, and for the numbers the cards write with thousands separators.
//! Ported from `src/shared/text-units.ts`, with the few rules of JavaScript's texts the ports of `shared` need to
//! write and read text exactly as TypeScript did.

use serde::{Deserialize, Serialize};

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

/// Whether a character is one that JavaScript's `String.prototype.trim` removes: its white space and its line
/// terminators.
#[must_use]
pub fn is_js_space(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// A text without the white space at its ends, as JavaScript's `trim` cuts it.
#[must_use]
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// The first `most` UTF-16 code units of a text, as JavaScript's `slice(0, most)` cuts it; a character that would be
/// split in two is left out whole.
#[must_use]
pub fn js_slice(text: &str, most: usize) -> &str {
    let mut units = 0;
    for (index, character) in text.char_indices() {
        units += character.len_utf16();
        if units > most {
            return text.get(..index).unwrap_or(text);
        }
    }
    text
}

/// A number as JavaScript's `String(number)` writes it: `3`, `1.5`, `1e+21`, `5e-7`, `NaN`, `Infinity`.
#[must_use]
pub fn js_number_text(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value < 0.0 {
        return format!("-{}", js_number_text(-value));
    }
    if value.is_infinite() {
        return "Infinity".to_owned();
    }
    // The shortest digits that read back to the same number, and the exponent of the first: `1.2345e-7`.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific.as_str(), "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = exponent.parse::<i64>().unwrap_or(0) + 1;
    let count = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let zeros = |how_many: i64| "0".repeat(usize::try_from(how_many).unwrap_or(0));
    if count <= point && point <= 21 {
        return format!("{digits}{}", zeros(point - count));
    }
    if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(usize::try_from(point).unwrap_or(0));
        return format!("{whole}.{fraction}");
    }
    if -6 < point && point <= 0 {
        return format!("0.{}{digits}", zeros(-point));
    }
    let (first, rest) = digits.split_at(1);
    let fraction = if rest.is_empty() { String::new() } else { format!(".{rest}") };
    let shift = point - 1;
    let sign = if shift < 0 { '-' } else { '+' };
    format!("{first}{fraction}e{sign}{}", shift.abs())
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
    fn writes_numbers_as_javascript_does() {
        assert_eq!(js_number_text(3.0), "3");
        assert_eq!(js_number_text(1.5), "1.5");
        assert_eq!(js_number_text(-0.0), "0");
        assert_eq!(js_number_text(1e21), "1e+21");
        assert_eq!(js_number_text(1e20), "100000000000000000000");
        assert_eq!(js_number_text(1_152_921_504_606_846_976.0), "1152921504606847000");
        assert_eq!(js_number_text(0.000_001), "0.000001");
        assert_eq!(js_number_text(0.000_000_5), "5e-7");
        assert_eq!(js_number_text(1.25e-7), "1.25e-7");
        assert_eq!(js_number_text(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(js_number_text(f64::NAN), "NaN");
        assert_eq!(group_thousands(1e21), "1e+21");
    }

    #[test]
    fn trims_and_slices_as_javascript_does() {
        assert_eq!(js_trim("\u{FEFF} red\u{2028}"), "red");
        assert_eq!(js_trim("\u{0085}red"), "\u{0085}red");
        assert_eq!(js_slice("abc", 2), "ab");
        assert_eq!(js_slice("a😀b", 2), "a");
        assert_eq!(js_slice("a😀b", 3), "a😀");
    }
}
