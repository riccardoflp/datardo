//! The few rules of JavaScript the ported features need to give the same text as TypeScript did: percent-encoding as
//! `encodeURIComponent` and `decodeURIComponent` do it, `Number(text)` and `parseInt`, `toFixed`, the dates of `Date`,
//! base64 as `btoa` and `atob`, and an approximation of `localeCompare`. Not a port of a TypeScript file: what the
//! TypeScript took from the language.

use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};
use std::cmp::Ordering;

/// The characters `encodeURIComponent` leaves as they are, besides letters and digits.
const UNRESERVED_MARKS: &str = "-_.!~*'()";

/// A text percent-encoded as `encodeURIComponent` does: every byte of UTF-8 but the letters, the digits and
/// `-_.!~*'()` as `%XX`, in upper case.
#[must_use]
pub fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || UNRESERVED_MARKS.contains(character) {
            encoded.push(character);
        } else {
            let mut buffer = [0; 4];
            for byte in character.encode_utf8(&mut buffer).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    encoded
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The byte of `%XX` at `at`, when the text has one there.
fn escaped_byte(bytes: &[u8], at: usize) -> Option<u8> {
    if bytes.get(at) != Some(&b'%') {
        return None;
    }
    let high = hex_value(*bytes.get(at + 1)?)?;
    let low = hex_value(*bytes.get(at + 2)?)?;
    Some(high * 16 + low)
}

/// A text percent-decoded as `decodeURIComponent` does; `None` where it throws a `URIError`: a `%` not followed by two
/// hexadecimal digits, or escapes that are not a character in UTF-8.
#[must_use]
pub fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte != b'%' {
            decoded.push(byte);
            at += 1;
            continue;
        }
        let first = escaped_byte(bytes, at)?;
        at += 3;
        let count = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return None,
        };
        let mut octets = vec![first];
        for _ in 1..count {
            let next = escaped_byte(bytes, at)?;
            if next & 0xC0 != 0x80 {
                return None;
            }
            octets.push(next);
            at += 3;
        }
        // A valid UTF-8 encoding of one code point: no overlong form, no surrogate, nothing beyond U+10FFFF.
        std::str::from_utf8(&octets).ok()?;
        decoded.extend_from_slice(&octets);
    }
    String::from_utf8(decoded).ok()
}

fn all_digits(text: &str, radix: u32) -> bool {
    !text.is_empty() && text.chars().all(|character| character.is_digit(radix))
}

fn whole_in_radix(digits: &str, radix: u32) -> f64 {
    digits
        .chars()
        .filter_map(|character| character.to_digit(radix))
        .fold(0.0, |value, digit| value * f64::from(radix) + f64::from(digit))
}

/// Whether a text is a decimal literal of `Number(text)`: `[+-]` digits, a point, digits, an exponent.
fn is_decimal_literal(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (unsigned.get(..at).unwrap_or(""), Some(unsigned.get(at + 1..).unwrap_or(""))),
        None => (unsigned, None),
    };
    if let Some(exponent) = exponent {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if !all_digits(digits, 10) {
            return false;
        }
    }
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.chars().all(|character| character.is_ascii_digit());
    digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty())
}

/// A text as `Number(text)` reads it: blank is `0`, `0x`, `0o` and `0b` numbers, `Infinity`, a decimal literal with
/// white space around; anything else is `NaN`.
#[must_use]
pub fn number_of_text(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = trimmed.strip_prefix(prefix) {
            return if all_digits(digits, radix) { whole_in_radix(digits, radix) } else { f64::NAN };
        }
    }
    match trimmed {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if !is_decimal_literal(trimmed) {
        return f64::NAN;
    }
    // Rust reads `1.`, `.5` and `+1` as JavaScript does; a leading point needs a zero before the sign is handled.
    let normalized = trimmed.replacen("-.", "-0.", 1).replacen("+.", "0.", 1);
    let normalized = if normalized.starts_with('.') { format!("0{normalized}") } else { normalized };
    normalized.parse::<f64>().unwrap_or(f64::NAN)
}

/// A value of JSON as `Number(value)` reads it: a number as it is, a text as [`number_of_text`], `true` 1, `false`
/// and `null` 0, anything else `NaN` (an object or a list of more than one item, as JavaScript gives for most).
#[must_use]
pub fn number_of_json(value: Option<&serde_json::Value>) -> f64 {
    match value {
        None => f64::NAN,
        Some(serde_json::Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(serde_json::Value::String(text)) => number_of_text(text),
        Some(serde_json::Value::Bool(flag)) => f64::from(u8::from(*flag)),
        Some(serde_json::Value::Null) => 0.0,
        Some(serde_json::Value::Array(items)) => match items.as_slice() {
            [] => 0.0,
            [one] => match one {
                serde_json::Value::Object(_) => f64::NAN,
                serde_json::Value::Array(_) => number_of_json(Some(one)),
                serde_json::Value::Null => 0.0,
                other => number_of_text(&json_text(other)),
            },
            _ => f64::NAN,
        },
        Some(serde_json::Value::Object(_)) => f64::NAN,
    }
}

/// A value of JSON as `String(value)` writes it, for a number, a text, a boolean or `null`.
#[must_use]
pub fn json_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Null => "null".to_owned(),
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { json_text(item) })
            .collect::<Vec<_>>()
            .join(","),
        serde_json::Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// A text as `Number.parseInt(text, 10)` reads it: white space, a sign and the digits that start it; `NaN` with none.
#[must_use]
pub fn parse_int(text: &str) -> f64 {
    let trimmed = text.trim_start_matches(is_js_space);
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let digits: String = unsigned.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = digits.parse::<f64>().unwrap_or(f64::NAN);
    if negative { -value } else { value }
}

/// Whether a number is whole, as `Number.isInteger` says.
#[must_use]
pub fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

/// `Math.round`: the nearest whole number, a half rounded up.
#[must_use]
pub fn math_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// A number as `value.toFixed(digits)` writes it, for `digits` up to 20: the exact value rounded, a tie up, as
/// JavaScript does (Rust's formatting rounds a tie to even).
#[must_use]
pub fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    // The exact decimal value of the double: no double has more than 1,074 digits after the point.
    let exact = format!("{:.1100}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let kept = fraction.get(..digits).unwrap_or("");
    let round_up = fraction.as_bytes().get(digits).is_some_and(|digit| *digit >= b'5');
    let mut number: Vec<u8> = whole.bytes().chain(kept.bytes()).collect();
    if round_up {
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
    let point = text.len() - digits;
    let (whole, fraction) = text.split_at(point);
    let sign = if value < 0.0 && text.bytes().any(|digit| digit != b'0') { "-" } else { "" };
    if digits == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") }
}

/// The parts of a time as the UTC getters of `Date` give them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DateParts {
    /// The year, `getUTCFullYear`.
    pub year: i64,
    /// The month, from 1 (`getUTCMonth() + 1`).
    pub month: u32,
    /// The day of the month, `getUTCDate`.
    pub day: u32,
    /// `getUTCHours`.
    pub hours: u32,
    /// `getUTCMinutes`.
    pub minutes: u32,
    /// `getUTCSeconds`.
    pub seconds: u32,
    /// `getUTCMilliseconds`.
    pub milliseconds: u32,
}

/// The largest time a `Date` holds, in milliseconds from 1970.
const LARGEST_TIME: f64 = 8.64e15;

/// The parts of a time in milliseconds since 1970, UTC, as `new Date(milliseconds)` has them; `None` for an invalid
/// date (not finite, or beyond ±8.64e15).
#[must_use]
pub fn date_parts(milliseconds: f64) -> Option<DateParts> {
    if !milliseconds.is_finite() || milliseconds.abs() > LARGEST_TIME {
        return None;
    }
    // `Date` keeps whole milliseconds, cut toward zero.
    #[allow(clippy::cast_possible_truncation)]
    let time = milliseconds.trunc() as i64;
    let days = time.div_euclid(86_400_000);
    let in_day = time.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let part = |value: i64| u32::try_from(value).unwrap_or(0);
    Some(DateParts {
        year,
        month,
        day,
        hours: part(in_day / 3_600_000),
        minutes: part(in_day / 60_000 % 60),
        seconds: part(in_day / 1000 % 60),
        milliseconds: part(in_day % 1000),
    })
}

/// The date of a day counted from 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
}

/// A time as `new Date(milliseconds).toISOString()` writes it: `2026-11-18T13:05:09.042Z`, a year beyond 0 to 9999
/// as `+YYYYYY` or `-YYYYYY`; `None` where JavaScript throws a `RangeError`.
#[must_use]
pub fn iso_string(milliseconds: f64) -> Option<String> {
    let parts = date_parts(milliseconds)?;
    let year = if (0..=9999).contains(&parts.year) {
        format!("{:04}", parts.year)
    } else if parts.year < 0 {
        format!("-{:06}", -parts.year)
    } else {
        format!("+{:06}", parts.year)
    };
    Some(format!(
        "{year}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        parts.month, parts.day, parts.hours, parts.minutes, parts.seconds, parts.milliseconds
    ))
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes in base64 with padding, as `btoa` writes the bytes of a binary string.
#[must_use]
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let letter = |index: u32| char::from(*BASE64.get(usize::try_from(index & 63).unwrap_or(0)).unwrap_or(&b'A'));
    for chunk in bytes.chunks(3) {
        let [first, second, third] = [0, 1, 2].map(|at| u32::from(chunk.get(at).copied().unwrap_or(0)));
        let group = (first << 16) | (second << 8) | third;
        text.push(letter(group >> 18));
        text.push(letter(group >> 12));
        text.push(if chunk.len() > 1 { letter(group >> 6) } else { '=' });
        text.push(if chunk.len() > 2 { letter(group) } else { '=' });
    }
    text
}

/// The bytes of base64 as `atob` reads it (the forgiving base64 of the HTML standard): ASCII white space removed, the
/// padding optional; `None` where `atob` throws.
#[must_use]
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut letters: Vec<u8> =
        text.bytes().filter(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r')).collect();
    if letters.len().is_multiple_of(4) {
        if letters.ends_with(b"==") {
            letters.truncate(letters.len() - 2);
        } else if letters.ends_with(b"=") {
            letters.truncate(letters.len() - 1);
        }
    }
    if letters.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(letters.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for letter in letters {
        let value = BASE64.iter().position(|each| *each == letter)?;
        buffer = (buffer << 6) | u32::try_from(value).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xFF).ok()?);
        }
    }
    Some(bytes)
}

/// The weight of a character in [`locale_compare`]: white space and punctuation, then symbols, digits, letters.
fn class_of(character: char) -> u8 {
    if character.is_whitespace() {
        0
    } else if character.is_ascii_punctuation()
        && !matches!(character, '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~')
    {
        1
    } else if character.is_ascii_punctuation() {
        2
    } else if character.is_numeric() {
        3
    } else if character.is_alphabetic() {
        4
    } else {
        2
    }
}

fn primary_key(text: &str) -> Vec<(u8, char)> {
    text.chars().flat_map(char::to_lowercase).map(|character| (class_of(character), character)).collect()
}

/// An approximation of `a.localeCompare(b)` of the root locale, which TypeScript sorted names with: white space and
/// punctuation first, then symbols, digits and letters, the case left out first; then a lower case letter before its
/// upper case; then the code units. The accents are not left out as the root collation does.
#[must_use]
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    primary_key(a)
        .cmp(&primary_key(b))
        .then_with(|| {
            for (one, other) in a.chars().zip(b.chars()) {
                if one != other {
                    match (one.is_lowercase(), other.is_lowercase()) {
                        (true, false) => return Ordering::Less,
                        (false, true) => return Ordering::Greater,
                        _ => {}
                    }
                }
            }
            Ordering::Equal
        })
        .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

/// The length of a text in UTF-16 code units, as `text.length` counts it.
#[must_use]
pub fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The fields of a JSON object in the order `Object.keys` gives them: the keys that are indexes of an array
/// (`"0"`, `"12"`) first, ascending, then the others in the order they were written.
#[must_use]
pub fn js_keys(object: &serde_json::Map<String, serde_json::Value>) -> Vec<&String> {
    let mut indexes: Vec<(u32, &String)> =
        object.keys().filter_map(|key| array_index(key).map(|index| (index, key))).collect();
    indexes.sort_by_key(|(index, _)| *index);
    indexes.into_iter().map(|(_, key)| key).chain(object.keys().filter(|key| array_index(key).is_none())).collect()
}

/// The index a key names when it is one of an array: digits without a leading zero, below 2³² − 1.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_and_decodes_as_javascript() {
        assert_eq!(encode_uri_component("p@s:s/ é!"), "p%40s%3As%2F%20%C3%A9!");
        assert_eq!(decode_uri_component("p%40ss%C3%A9+"), Some("p@ssé+".to_owned()));
        assert_eq!(decode_uri_component("%zz"), None);
        assert_eq!(decode_uri_component("%C3"), None);
        assert_eq!(decode_uri_component("%ED%A0%80"), None);
        assert_eq!(decode_uri_component("%"), None);
    }

    #[test]
    fn reads_numbers_as_javascript() {
        assert_eq!(number_of_text(" 12 "), 12.0);
        assert_eq!(number_of_text(""), 0.0);
        assert_eq!(number_of_text("0x10"), 16.0);
        assert_eq!(number_of_text("1e3"), 1000.0);
        assert_eq!(number_of_text(".5"), 0.5);
        assert_eq!(number_of_text("-.5"), -0.5);
        assert_eq!(number_of_text("5."), 5.0);
        assert!(number_of_text("inf").is_nan());
        assert!(number_of_text("12px").is_nan());
        assert!(number_of_text("-0x1").is_nan());
        assert_eq!(parse_int(" 6abc"), 6.0);
        assert!(parse_int("x6").is_nan());
    }

    #[test]
    fn rounds_a_tie_up_as_to_fixed_does() {
        assert_eq!(to_fixed(3.25, 1), "3.3");
        assert_eq!(to_fixed(0.05, 1), "0.1");
        assert_eq!(to_fixed(12.0, 1), "12.0");
        assert_eq!(to_fixed(9.96, 1), "10.0");
        assert_eq!(to_fixed(-1.25, 1), "-1.3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
    }

    #[test]
    fn writes_dates_as_javascript() {
        assert_eq!(iso_string(1_763_471_109_042.0).as_deref(), Some("2025-11-18T13:05:09.042Z"));
        assert_eq!(iso_string(-1.0).as_deref(), Some("1969-12-31T23:59:59.999Z"));
        assert_eq!(iso_string(f64::NAN), None);
    }

    #[test]
    fn reads_and_writes_base64_as_atob_and_btoa() {
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_decode("YW I"), Some(b"ab".to_vec()));
        assert_eq!(base64_decode("YWI="), Some(b"ab".to_vec()));
        assert_eq!(base64_decode("Y"), None);
        assert_eq!(base64_decode("Y$=="), None);
    }

    #[test]
    fn sorts_names_as_the_root_locale_mostly_does() {
        let mut names = vec!["beta", "Alpha", "alpha", "_x", "10", "9"];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(names, vec!["_x", "10", "9", "alpha", "Alpha", "beta"]);
    }

    #[test]
    fn gives_the_keys_in_the_order_of_object_keys() {
        let object: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"b":1,"2":1,"a":1,"01":1,"1":1}"#).unwrap_or_default();
        assert_eq!(js_keys(&object), vec!["1", "2", "b", "a", "01"]);
    }
}
