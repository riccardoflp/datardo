//! The few rules of JavaScript the ports of this crate need to give exactly what the TypeScript gave: a value as
//! `JSON.stringify` writes it, a text read as `Number(text)` reads it, and a character folded or written into a file
//! name as `normalize` does (with the tables of [`crate::unicode`]).

use crate::unicode::{DIGITS, FOLDS, MARKS, SLUGS};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};

/// A value as `JSON.stringify` writes it: no spaces, numbers as JavaScript writes them.
pub(crate) fn json_text(value: &Json) -> String {
    match value {
        Json::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if number.is_finite() { js_number_text(number) } else { "null".to_owned() }
        }
        Json::String(_) | Json::Null | Json::Bool(_) => serde_json::to_string(value).unwrap_or_default(),
        Json::Array(items) => format!("[{}]", items.iter().map(json_text).collect::<Vec<_>>().join(",")),
        Json::Object(object) => {
            let fields: Vec<String> = js_entries(object)
                .into_iter()
                .map(|(key, item)| format!("{}:{}", serde_json::to_string(key).unwrap_or_default(), json_text(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

/// `JSON.stringify(value)` of a value that may be `undefined`, which gives no text: `undefined` here, a text no JSON
/// is, so that it is told apart from every value as the TypeScript's keys told it apart.
pub(crate) fn json_text_of(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), json_text)
}

/// Serializes an optional JavaScript number as `JSON.stringify` writes it (`3`, not `3.0`); for
/// `#[serde(serialize_with = "...")]` with `skip_serializing_if = "Option::is_none"`.
#[allow(clippy::ref_option)]
pub(crate) fn serialize_opt_js_number<S: serde::Serializer>(
    number: &Option<f64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    match number {
        Some(number) => datardo_shared::json::js_number(*number).serialize(serializer),
        None => serializer.serialize_none(),
    }
}

/// The index a key is when it is an array index (`"0"`, `"12"`, not `"012"`), which JavaScript lists first.
fn array_index(key: &str) -> Option<u64> {
    let bytes = key.as_bytes();
    let first = *bytes.first()?;
    if !bytes.iter().all(u8::is_ascii_digit) || (first == b'0' && bytes.len() > 1) || bytes.len() > 10 {
        return None;
    }
    key.parse::<u64>().ok().filter(|index| *index < 4_294_967_295)
}

/// The entries of an object in the order `Object.entries` gives them: the keys that are array indexes first, in
/// ascending order, then the others in the order they were added.
pub(crate) fn js_entries(object: &JsonObject) -> Vec<(&String, &Json)> {
    let mut indexes: Vec<(u64, (&String, &Json))> =
        object.iter().filter_map(|(key, value)| array_index(key).map(|index| (index, (key, value)))).collect();
    indexes.sort_by_key(|(index, _)| *index);
    indexes
        .into_iter()
        .map(|(_, entry)| entry)
        .chain(object.iter().filter(|(key, _)| array_index(key).is_none()))
        .collect()
}

/// Whether a value is a JSON object: not an array, not `null`.
pub(crate) fn is_record(value: &Json) -> bool {
    value.is_object()
}

/// A text as `Number(text)` reads it: trimmed, empty as 0, a decimal number, `Infinity`, or `0x`, `0o`, `0b` and
/// digits; anything else is `NaN`.
pub(crate) fn number_of_text(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    let lower = trimmed.get(..2).map(str::to_ascii_lowercase);
    let radix = match lower.as_deref() {
        Some("0x") => Some(16),
        Some("0o") => Some(8),
        Some("0b") => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = trimmed.get(2..).unwrap_or_default();
        if digits.is_empty() {
            return f64::NAN;
        }
        let mut value = 0.0_f64;
        for character in digits.chars() {
            let Some(digit) = character.to_digit(radix) else {
                return f64::NAN;
            };
            value = value * f64::from(radix) + f64::from(digit);
        }
        return value;
    }
    let (sign, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if unsigned == "Infinity" {
        return sign * f64::INFINITY;
    }
    if !is_decimal_literal(unsigned) {
        return f64::NAN;
    }
    unsigned.parse::<f64>().map_or(f64::NAN, |value| sign * value)
}

/// `digits [. digits] [e [+-] digits]` or `. digits [e …]`, without a sign.
fn is_decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    let whole = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
    at += whole;
    let mut fraction = 0;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        fraction = bytes.get(at..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count();
        at += fraction;
    }
    if whole == 0 && fraction == 0 {
        return false;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let exponent = bytes.get(at..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count();
        if exponent == 0 {
            return false;
        }
        at += exponent;
    }
    at == bytes.len()
}

/// Whether a text is a whole number of decimal digits, with a `-` before it when `signed`: `/^-?\d+$/`.
pub(crate) fn is_whole_number_text(text: &str, signed: bool) -> bool {
    let digits = if signed { text.strip_prefix('-').unwrap_or(text) } else { text };
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn in_ranges(ranges: &[(u32, u32)], character: char) -> bool {
    let point = u32::from(character);
    ranges
        .binary_search_by(|(from, to)| {
            if *to < point {
                std::cmp::Ordering::Less
            } else if *from > point {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn in_table(table: &'static [(u32, &'static str)], character: char) -> Option<&'static str> {
    let point = u32::from(character);
    table.binary_search_by_key(&point, |(each, _)| *each).ok().and_then(|at| table.get(at)).map(|(_, text)| *text)
}

/// Whether a character is a combining mark, `\p{M}`.
pub(crate) fn is_mark(character: char) -> bool {
    in_ranges(MARKS, character)
}

/// Whether a character is a decimal digit, `\p{Nd}`.
pub(crate) fn is_decimal_digit(character: char) -> bool {
    in_ranges(DIGITS, character)
}

/// A character without its accents and its case, as `character.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()`
/// writes it: `É` is `e`, a mark alone is nothing, a Hangul syllable stays itself.
pub(crate) fn folded_character(character: char) -> String {
    if is_mark(character) {
        return String::new();
    }
    if ('\u{ac00}'..='\u{d7a3}').contains(&character) {
        return character.to_string();
    }
    in_table(FOLDS, character).map_or_else(|| character.to_lowercase().collect(), str::to_owned)
}

/// What a character gives a file name: its letters and digits from `a` to `z` and `0` to `9` once decomposed (NFKD)
/// without the marks U+0300 to U+036F and in lower case, every other character of it written `-`.
pub(crate) fn slug_of_character(character: char) -> String {
    if character.is_ascii() {
        let lower = character.to_ascii_lowercase();
        return if lower.is_ascii_lowercase() || lower.is_ascii_digit() { lower.to_string() } else { "-".to_owned() };
    }
    in_table(SLUGS, character).map_or_else(|| "-".to_owned(), str::to_owned)
}

/// Whether a character is one `\s` of a regular expression matches.
pub(crate) fn is_regex_space(character: char) -> bool {
    is_js_space(character)
}

/// `Math.round`: the nearest whole number, a half rounded up (towards +∞).
pub(crate) fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `value.toFixed(digits)`: the number with `digits` digits after the point, a half rounded away from zero, as
/// JavaScript rounds the exact value of the double; `String(value)` from 10²¹ on, as JavaScript writes it.
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    // The exact decimal expansion of the double: every double has at most 1,074 digits after the point.
    let exact = format!("{:.1100}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let kept = fraction.get(..digits).unwrap_or(fraction);
    let rounds_up = fraction.as_bytes().get(digits).is_some_and(|digit| *digit >= b'5');
    let mut number: Vec<u8> = format!("{whole}{kept}").into_bytes();
    if rounds_up {
        let mut at = number.len();
        loop {
            if at == 0 {
                number.insert(0, b'1');
                break;
            }
            at -= 1;
            if let Some(digit) = number.get_mut(at) {
                if *digit == b'9' {
                    *digit = b'0';
                } else {
                    *digit += 1;
                    break;
                }
            }
        }
    }
    let text = String::from_utf8(number).unwrap_or_default();
    let point = text.len().saturating_sub(digits);
    let (whole_part, fraction_part) = text.split_at(point);
    let sign = if value < 0.0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{whole_part}") } else { format!("{sign}{whole_part}.{fraction_part}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_json_as_json_stringify_does() {
        assert_eq!(
            json_text(&json!({ "a": [1, 2.5, "x\n"], "b": null, "c": 1e21 })),
            r#"{"a":[1,2.5,"x\n"],"b":null,"c":1e+21}"#
        );
        assert_eq!(json_text_of(None), "undefined");
    }

    #[test]
    fn reads_numbers_as_number_does() {
        assert_eq!(number_of_text(" 42 "), 42.0);
        assert_eq!(number_of_text(""), 0.0);
        assert_eq!(number_of_text("-1.5e3"), -1500.0);
        assert_eq!(number_of_text("0x1f"), 31.0);
        assert_eq!(number_of_text(".5"), 0.5);
        assert!(number_of_text("inf").is_nan());
        assert!(number_of_text("1e").is_nan());
        assert!(number_of_text("12px").is_nan());
        assert_eq!(number_of_text("-Infinity"), f64::NEG_INFINITY);
    }

    #[test]
    fn folds_characters_as_normalize_does() {
        assert_eq!(folded_character('É'), "e");
        assert_eq!(folded_character('\u{0301}'), "");
        assert_eq!(folded_character('가'), "가");
        assert_eq!(slug_of_character('é'), "e");
        assert_eq!(slug_of_character('ﬁ'), "fi");
        assert_eq!(slug_of_character('日'), "-");
        assert!(is_decimal_digit('٣'));
        assert!(!is_decimal_digit('½'));
    }

    #[test]
    fn rounds_as_math_round_and_to_fixed_do() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(9.96, 1), "10.0");
        assert_eq!(to_fixed(1.5, 0), "2");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(-0.06, 1), "-0.1");
        assert_eq!(to_fixed(-0.0, 1), "0.0");
    }
}
