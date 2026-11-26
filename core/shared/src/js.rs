//! The rules of JavaScript the core needs to give exactly what the TypeScript gave: a number as `String(number)`,
//! `toFixed`, `toPrecision` and `toExponential` write it, a text as `Number(text)` and `parseInt` read it, a value as
//! `JSON.stringify` writes it and the order of an object's keys, the dates of `Date` (`Date.parse`, `toISOString`,
//! `Date.UTC`), texts counted, cut and compared by UTF-16 code units, `localeCompare`, `TextDecoder`,
//! `encodeURIComponent` and `decodeURIComponent`, `btoa` and `atob`, and characters folded as `normalize` folds them.
//! Not a port of a TypeScript file: what the TypeScript took from the language. Every part of the core uses these and
//! writes none of its own.

mod date_parser;
mod unicode;

use crate::json::{Json, JsonObject, js_number, json_bytes};
use serde::{Serialize, Serializer};
use std::cmp::Ordering;
use unicode::{DIGITS, FOLDS, MARKS, SLUGS};

// ---------------------------------------------------------------------------------------------------------------
// Numbers written.
// ---------------------------------------------------------------------------------------------------------------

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

/// Serializes an optional JavaScript number as `JSON.stringify` writes it (`3`, not `3.0`); for
/// `#[serde(serialize_with = "...")]` with `skip_serializing_if = "Option::is_none"`.
///
/// # Errors
/// The serializer's.
#[allow(clippy::ref_option)]
pub fn serialize_opt_js_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match number {
        Some(number) => js_number(*number).serialize(serializer),
        None => serializer.serialize_none(),
    }
}

/// The decimal digits of a finite number above 0 and the power of ten of the first: `1.5` is `([1, 5], 0)`.
struct Digits {
    digits: Vec<u8>,
    exponent: i32,
}

/// The digits of a scientific text of Rust (`1.2345e-7`), without the zeros that end them.
fn digits_of(scientific: &str) -> Digits {
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific, "0"));
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|byte| byte - b'0').collect();
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    Digits { digits, exponent: exponent.parse().unwrap_or(0) }
}

/// Every digit of a number above 0, exactly: what JavaScript rounds by its `toPrecision`, `toFixed` and
/// `toExponential` (the n "for which n / 10^f - x is as close to zero as possible", the larger of two).
fn exact_digits(value: f64) -> Digits {
    digits_of(&format!("{value:.1100e}"))
}

/// The shortest digits that read back to a number above 0: what `Intl.NumberFormat` rounds.
fn shortest_digits(value: f64) -> Digits {
    digits_of(&format!("{value:e}"))
}

/// The digits rounded to `count` (at least 1), a half away from zero, with zeros after them to make `count`.
fn rounded(number: &Digits, count: usize) -> Digits {
    let mut exponent = number.exponent;
    let mut kept: Vec<u8> = number.digits.iter().copied().take(count).collect();
    kept.resize(count, 0);
    if number.digits.get(count).is_some_and(|digit| *digit >= 5) {
        let mut carried = true;
        for digit in kept.iter_mut().rev() {
            if *digit == 9 {
                *digit = 0;
            } else {
                *digit += 1;
                carried = false;
                break;
            }
        }
        if carried {
            kept.insert(0, 1);
            kept.truncate(count);
            exponent += 1;
        }
    }
    Digits { digits: kept, exponent }
}

fn digit_text(digits: &[u8]) -> String {
    digits.iter().map(|digit| char::from(b'0' + digit)).collect()
}

fn zeros(count: i64) -> String {
    "0".repeat(usize::try_from(count).unwrap_or(0))
}

fn sign_of(value: f64) -> &'static str {
    if value < 0.0 { "-" } else { "" }
}

/// `value.toFixed(digits)`: the number with `digits` digits after the point, a half rounded away from zero, as
/// JavaScript rounds the exact value of the double (Rust's formatting rounds a tie to even); `String(value)` from
/// 10²¹ on, as JavaScript writes it. `-0.04` is `-0.0`, `-0` is `0.0`.
#[must_use]
pub fn to_fixed(value: f64, digits: usize) -> String {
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
    let sign = sign_of(value);
    if digits == 0 { format!("{sign}{whole_part}") } else { format!("{sign}{whole_part}.{fraction_part}") }
}

/// `value.toPrecision(precision)`.
#[must_use]
pub fn to_precision(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return js_number_text(value);
    }
    if value == 0.0 {
        return if precision <= 1 { "0".to_owned() } else { format!("0.{}", "0".repeat(precision - 1)) };
    }
    let number = rounded(&exact_digits(value.abs()), precision.max(1));
    let text = digit_text(&number.digits);
    let exponent = i64::from(number.exponent);
    let most = i64::try_from(precision).unwrap_or(i64::MAX);
    let body = if exponent < -6 || exponent >= most {
        let (first, rest) = text.split_at(1);
        let fraction = if rest.is_empty() { String::new() } else { format!(".{rest}") };
        format!("{first}{fraction}e{}{}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
    } else if exponent >= 0 {
        let (whole, fraction) = text.split_at(usize::try_from(exponent + 1).unwrap_or(0).min(text.len()));
        if fraction.is_empty() { whole.to_owned() } else { format!("{whole}.{fraction}") }
    } else {
        format!("0.{}{text}", zeros(-exponent - 1))
    };
    format!("{}{body}", sign_of(value))
}

/// `value.toExponential(fraction)`.
#[must_use]
pub fn to_exponential(value: f64, fraction: usize) -> String {
    if !value.is_finite() {
        return js_number_text(value);
    }
    let (text, exponent) = if value == 0.0 {
        ("0".repeat(fraction + 1), 0)
    } else {
        let number = rounded(&exact_digits(value.abs()), fraction + 1);
        (digit_text(&number.digits), number.exponent)
    };
    let (first, rest) = text.split_at(1);
    let decimals = if rest.is_empty() { String::new() } else { format!(".{rest}") };
    format!("{}{first}{decimals}e{}{}", sign_of(value), if exponent < 0 { '-' } else { '+' }, exponent.abs())
}

/// `value.toLocaleString('en-US', { maximumSignificantDigits: most })`: rounded a half away from zero, without the
/// zeros that end it, a comma between the thousands.
#[must_use]
pub fn locale_significant(value: f64, most: usize) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value.is_infinite() {
        return format!("{sign}∞");
    }
    if value == 0.0 {
        return format!("{sign}0");
    }
    let number = rounded(&shortest_digits(value.abs()), most.max(1));
    let mut digits = number.digits;
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    let text = digit_text(&digits);
    let exponent = i64::from(number.exponent);
    let (integer, fraction) = if exponent >= 0 {
        let length = usize::try_from(exponent + 1).unwrap_or(0);
        if text.len() <= length {
            (format!("{text}{}", "0".repeat(length - text.len())), String::new())
        } else {
            let (integer, fraction) = text.split_at(length);
            (integer.to_owned(), fraction.to_owned())
        }
    } else {
        ("0".to_owned(), format!("{}{text}", zeros(-exponent - 1)))
    };
    let grouped = with_commas(&integer);
    if fraction.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{fraction}") }
}

/// A comma before every group of three digits of a whole number, from the right.
fn with_commas(digits: &str) -> String {
    let mut written = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            written.push(',');
        }
        written.push(character);
    }
    written
}

// ---------------------------------------------------------------------------------------------------------------
// Numbers computed.
// ---------------------------------------------------------------------------------------------------------------

/// `Math.round`: the nearest whole number, a half rounded up (towards +∞): `2.5` is `3`, `-2.5` is `-2`.
#[must_use]
pub fn math_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `Math.min` of two numbers: `NaN` when either is.
#[must_use]
pub fn math_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

/// `Math.max` of two numbers: `NaN` when either is.
#[must_use]
pub fn math_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// Whether a number is whole, as `Number.isInteger` says.
#[must_use]
pub fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

/// A number as `ToUint32` makes it (`n >>> 0`): whole, modulo 2³², 0 for what is not finite.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    value.trunc().rem_euclid(4_294_967_296.0) as u32
}

// ---------------------------------------------------------------------------------------------------------------
// Numbers read.
// ---------------------------------------------------------------------------------------------------------------

/// A text as `Number(text)` reads it: white space at the ends ignored, empty as 0, `0x…`, `0o…` and `0b…` without a
/// sign (rounded to the nearest double as JavaScript rounds them), `Infinity` with one, decimal numbers; `NaN` for
/// anything else.
#[must_use]
pub fn string_to_number(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    let bytes = text.as_bytes();
    if bytes.len() > 2 && bytes.first() == Some(&b'0') {
        let bits = match bytes.get(1) {
            Some(b'x' | b'X') => Some(4),
            Some(b'o' | b'O') => Some(3),
            Some(b'b' | b'B') => Some(1),
            _ => None,
        };
        if let Some(bits) = bits {
            return radix_to_f64(text.get(2..).unwrap_or_default(), bits).unwrap_or(f64::NAN);
        }
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if !is_decimal_literal(text) {
        return f64::NAN;
    }
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// Whether a text is `[+-]? (digits [. digits?] | . digits) ([eE] [+-]? digits)?`, a decimal number of JavaScript.
fn is_decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |from: usize| bytes.get(from..).unwrap_or_default().iter().take_while(|b| b.is_ascii_digit()).count();
    let whole = digits(at);
    at += whole;
    let mut fraction = 0;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        fraction = digits(at);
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
        let exponent = digits(at);
        if exponent == 0 {
            return false;
        }
        at += exponent;
    }
    at == bytes.len()
}

/// The number digits of a power-of-two base stand for (`bits` a digit: 1, 3 or 4), rounded to the nearest double as
/// JavaScript rounds them; `None` when a digit is not one of the base or there is none.
#[must_use]
pub fn radix_to_f64(digits: &str, bits: u32) -> Option<f64> {
    if digits.is_empty() {
        return None;
    }
    let radix = 1u32 << bits;
    let mut top: u128 = 0;
    let mut exponent: i32 = 0;
    let mut sticky = false;
    let mut overflowed = false;
    for character in digits.chars() {
        let digit = character.to_digit(radix)?;
        if !overflowed && top.leading_zeros() > bits + 8 {
            top = (top << bits) | u128::from(digit);
        } else {
            overflowed = true;
            exponent = exponent.saturating_add(i32::try_from(bits).unwrap_or(4));
            sticky |= digit != 0;
        }
    }
    let length = 128 - top.leading_zeros();
    if length > 64 {
        let shift = length - 64;
        sticky |= top & ((1u128 << shift) - 1) != 0;
        top >>= shift;
        exponent = exponent.saturating_add(i32::try_from(shift).unwrap_or(0));
    }
    let mantissa = u64::try_from(top).unwrap_or(u64::MAX) | u64::from(sticky);
    #[allow(clippy::cast_precision_loss)]
    let value = mantissa as f64;
    Some(if exponent == 0 { value } else { value * 2f64.powi(exponent) })
}

/// A value as `Number(value)` reads it: a number as it is, a text as [`string_to_number`], `true` 1, `false` and
/// `null` 0, an array as the text [`string_of`] writes of it; `None` (`undefined`) and an object are `NaN`.
#[must_use]
pub fn json_to_number(value: Option<&Json>) -> f64 {
    match value {
        None | Some(Json::Object(_)) => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(flag)) => f64::from(u8::from(*flag)),
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Json::String(text)) => string_to_number(text),
        Some(array @ Json::Array(_)) => string_to_number(&string_of(Some(array))),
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

/// A text as `parseInt(text, 16)` reads it: white space and a sign first, an optional `0x`, then as many hexadecimal
/// digits as there are; `NaN` when there is none.
#[must_use]
pub fn parse_int_hex(text: &str) -> f64 {
    let text = text.trim_start_matches(is_js_space);
    let negative = text.starts_with('-');
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    let digits: String = text.chars().take_while(char::is_ascii_hexdigit).collect();
    let Some(value) = radix_to_f64(&digits, 4) else {
        return f64::NAN;
    };
    if negative { -value } else { value }
}

/// Whether a text is a whole number of decimal digits, with a `-` before it when `signed`: `/^-?\d+$/`.
#[must_use]
pub fn is_whole_number_text(text: &str, signed: bool) -> bool {
    let digits = if signed { text.strip_prefix('-').unwrap_or(text) } else { text };
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

// ---------------------------------------------------------------------------------------------------------------
// Texts.
// ---------------------------------------------------------------------------------------------------------------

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

/// The length of a text as JavaScript's `length` counts it: in UTF-16 code units.
#[must_use]
pub fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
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

/// The text between two offsets in UTF-16 code units, as JavaScript's `slice(from, to)` gives it (an offset is clamped
/// to the text; a negative one counts from its end; `slice(from)` is `to` = `f64::INFINITY`). A character split by an
/// offset becomes U+FFFD.
#[must_use]
pub fn utf16_slice(text: &str, from: f64, to: f64) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let length = units.len();
    let clamp = |offset: f64| -> usize {
        let whole = if offset.is_nan() { 0.0 } else { offset.trunc() };
        #[allow(clippy::cast_precision_loss)]
        let at = if whole < 0.0 { (length as f64 + whole).max(0.0) } else { whole.min(length as f64) };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = at as usize;
        at
    };
    let (from, to) = (clamp(from), clamp(to));
    units.get(from..to.max(from)).map(String::from_utf16_lossy).unwrap_or_default()
}

/// Two texts compared as JavaScript's `<` compares them: by their UTF-16 code units.
#[must_use]
pub fn utf16_cmp(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

/// The index, in UTF-16 code units, of the last `needle` at or before `from`, as JavaScript's
/// `lastIndexOf(needle, from)` finds a character of one unit; `None` for `-1`.
#[must_use]
pub fn utf16_last_index_of(text: &str, needle: char, from: usize) -> Option<usize> {
    let mut units = 0;
    let mut found = None;
    for character in text.chars() {
        if units > from {
            break;
        }
        if character == needle {
            found = Some(units);
        }
        units += character.len_utf16();
    }
    found
}

/// Bytes read as text as `new TextDecoder().decode(bytes)` reads them: UTF-8 without its byte order mark, a byte that
/// starts no character read as U+FFFD.
#[must_use]
pub fn text_decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).into_owned()
}

/// A value written as JavaScript's `String(value)` writes it: `None` is `undefined`, an array its items joined with
/// commas (`null` as nothing), an object `[object Object]`, bytes as a `Uint8Array` writes them (`1,2,3`).
#[must_use]
pub fn string_of(value: Option<&Json>) -> String {
    let Some(value) = value else {
        return "undefined".to_owned();
    };
    if let Some(bytes) = json_bytes(value) {
        return bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    }
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => number.as_f64().map_or_else(|| number.to_string(), js_number_text),
        Json::String(text) => text.clone(),
        Json::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { string_of(Some(item)) })
            .collect::<Vec<_>>()
            .join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    }
}

/// The ASCII characters that are not ignorable, in the order of the root collation of Unicode (CLDR) that
/// `localeCompare` follows; a letter and its capital share a place after them, the small one first.
const ASCII_ORDER: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";

/// The weights of a text at the three levels of the collation: its places, its accents, its case.
#[derive(Default)]
struct Collation {
    places: Vec<u32>,
    accents: Vec<u32>,
    cases: Vec<u8>,
}

impl Collation {
    fn push(&mut self, place: u32, accent: u32, capital: bool) {
        self.places.push(place);
        self.accents.push(accent);
        self.cases.push(u8::from(capital));
    }

    /// The place of a character of ASCII that is a letter, a digit, a mark of punctuation or white space.
    fn ascii_place(character: char) -> Option<u32> {
        if let Some(place) = ASCII_ORDER.chars().position(|each| each == character) {
            return u32::try_from(place).ok();
        }
        let base = u32::try_from(ASCII_ORDER.chars().count()).unwrap_or(u32::MAX);
        let lower = character.to_ascii_lowercase();
        lower.is_ascii_lowercase().then(|| base + u32::from(lower) - u32::from('a'))
    }

    fn of(text: &str) -> Self {
        let mut collation = Self::default();
        let after_ascii = u32::try_from(ASCII_ORDER.chars().count()).unwrap_or(u32::MAX) + 26;
        for character in text.chars() {
            let code = u32::from(character);
            // The control characters are ignored.
            if matches!(code, 0..=8 | 14..=31 | 127) {
                continue;
            }
            if let Some(place) = Self::ascii_place(character) {
                collation.push(place, 0, character.is_ascii_uppercase());
                continue;
            }
            // A combining mark is an accent of what comes before it.
            if is_mark(character) {
                collation.accents.push(code);
                continue;
            }
            // A letter with an accent sorts with its letter, then after it: `e`, `E`, `é`, `É`, `f`.
            let folded = folded_character(character);
            let letters: Option<Vec<u32>> = if folded.is_empty() {
                None
            } else {
                folded
                    .chars()
                    .map(|each| each.is_ascii_alphanumeric().then(|| Self::ascii_place(each)).flatten())
                    .collect()
            };
            let lower = character.to_lowercase().next().unwrap_or(character);
            if let Some(letters) = letters {
                for (index, place) in letters.into_iter().enumerate() {
                    collation.push(place, if index == 0 { u32::from(lower) } else { 0 }, character.is_uppercase());
                }
                continue;
            }
            collation.push(after_ascii + u32::from(lower), 0, character.is_uppercase());
        }
        collation
    }
}

/// An approximation of `one.localeCompare(other)` (and of `localeCompare(…, 'en')`, the same order), the root
/// collation of ICU as Node.js and Chromium have it: exact for ASCII (white space, then the punctuation and the
/// symbols in ICU's order, the digits, the letters, the control characters ignored); then by the accents, a letter
/// with one sorting with its letter and after it; then by the case, a small letter before its capital, compared from
/// the left. A character beyond ASCII that is not a Latin letter with accents comes after every letter of ASCII, by
/// its lower case. Texts the collation does not tell apart are `Equal`, as `localeCompare` gives 0.
#[must_use]
pub fn locale_compare(one: &str, other: &str) -> Ordering {
    let (one, other) = (Collation::of(one), Collation::of(other));
    one.places
        .cmp(&other.places)
        .then_with(|| one.accents.cmp(&other.accents))
        .then_with(|| one.cases.cmp(&other.cases))
}

// ---------------------------------------------------------------------------------------------------------------
// JSON and objects.
// ---------------------------------------------------------------------------------------------------------------

/// A value as `JSON.stringify` writes it: no spaces, numbers as JavaScript writes them, the keys of an object in the
/// order of [`js_entries`].
#[must_use]
pub fn json_text(value: &Json) -> String {
    match value {
        Json::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if number.is_finite() { js_number_text(number) } else { "null".to_owned() }
        }
        Json::String(text) => json_quoted(text),
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Array(items) => format!("[{}]", items.iter().map(json_text).collect::<Vec<_>>().join(",")),
        Json::Object(object) => {
            let fields: Vec<String> = js_entries(object)
                .into_iter()
                .map(|(key, item)| format!("{}:{}", json_quoted(key), json_text(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

/// A value as `JSON.stringify(value, null, 2)` writes it: two spaces a level, `[]` and `{}` for an empty array and
/// object, the keys of an object in the order of [`js_entries`].
#[must_use]
pub fn json_text_indented(value: &Json) -> String {
    indented_at(value, 0)
}

fn indented_at(value: &Json, depth: usize) -> String {
    let inside = "  ".repeat(depth + 1);
    let closing = "  ".repeat(depth);
    match value {
        Json::Array(items) if !items.is_empty() => {
            let written: Vec<String> =
                items.iter().map(|item| format!("{inside}{}", indented_at(item, depth + 1))).collect();
            format!("[\n{}\n{closing}]", written.join(",\n"))
        }
        Json::Object(fields) if !fields.is_empty() => {
            let written: Vec<String> = js_entries(fields)
                .into_iter()
                .map(|(key, item)| format!("{inside}{}: {}", json_quoted(key), indented_at(item, depth + 1)))
                .collect();
            format!("{{\n{}\n{closing}}}", written.join(",\n"))
        }
        _ => json_text(value),
    }
}

/// `JSON.stringify(value)` of a value that may be `undefined`, which gives no text: `undefined` here, a text no JSON
/// is, so that it is told apart from every value as the TypeScript's keys told it apart.
#[must_use]
pub fn json_text_of(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), json_text)
}

/// A text in double quotes with JSON's escapes, as `JSON.stringify` writes a string.
#[must_use]
pub fn json_quoted(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    json_quoted_units(&units)
}

/// [`json_quoted`] of UTF-16 code units: a half of a surrogate pair alone is written `\udXXX`, as `JSON.stringify`
/// writes it.
#[must_use]
pub fn json_quoted_units(units: &[u16]) -> String {
    let mut written = String::with_capacity(units.len() + 2);
    written.push('"');
    for item in char::decode_utf16(units.iter().copied()) {
        match item {
            Ok('"') => written.push_str("\\\""),
            Ok('\\') => written.push_str("\\\\"),
            Ok('\u{8}') => written.push_str("\\b"),
            Ok('\u{c}') => written.push_str("\\f"),
            Ok('\n') => written.push_str("\\n"),
            Ok('\r') => written.push_str("\\r"),
            Ok('\t') => written.push_str("\\t"),
            Ok(character) if u32::from(character) < 0x20 => {
                written.push_str(&format!("\\u{:04x}", u32::from(character)));
            }
            Ok(character) => written.push(character),
            Err(lone) => written.push_str(&format!("\\u{:04x}", lone.unpaired_surrogate())),
        }
    }
    written.push('"');
    written
}

/// The index a key is when it is an array index (`"0"`, `"12"`, not `"012"`, below 2³² − 1), which JavaScript lists
/// before the other keys of an object.
#[must_use]
pub fn array_index(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    let first = *bytes.first()?;
    if !bytes.iter().all(u8::is_ascii_digit) || (first == b'0' && bytes.len() > 1) || bytes.len() > 10 {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// The entries of an object in the order `Object.entries` gives them: the keys that are array indexes first, in
/// ascending order, then the others in the order they were added.
#[must_use]
pub fn js_entries(object: &JsonObject) -> Vec<(&String, &Json)> {
    let mut indexes: Vec<(u32, (&String, &Json))> =
        object.iter().filter_map(|(key, value)| array_index(key).map(|index| (index, (key, value)))).collect();
    indexes.sort_by_key(|(index, _)| *index);
    indexes
        .into_iter()
        .map(|(_, entry)| entry)
        .chain(object.iter().filter(|(key, _)| array_index(key).is_none()))
        .collect()
}

/// The keys of an object in the order `Object.keys` gives them: see [`js_entries`].
#[must_use]
pub fn js_keys(object: &JsonObject) -> Vec<&String> {
    js_entries(object).into_iter().map(|(key, _)| key).collect()
}

/// An object made as `Object.fromEntries` makes it, or as a JavaScript object holds it: its keys in the order of
/// [`js_entries`].
#[must_use]
pub fn js_ordered(object: JsonObject) -> JsonObject {
    if !object.keys().any(|key| array_index(key).is_some()) {
        return object;
    }
    js_entries(&object).into_iter().map(|(key, value)| (key.clone(), value.clone())).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Dates.
// ---------------------------------------------------------------------------------------------------------------

/// The milliseconds of a day.
const DAY: f64 = 86_400_000.0;

/// The milliseconds JavaScript's `Date` holds at most, either side of 1970.
pub const LAST_TIME: f64 = 8.64e15;

/// JavaScript's `TimeClip`: a time beyond what a `Date` holds is `NaN`, a fraction is dropped.
#[must_use]
pub fn time_clip(time: f64) -> f64 {
    if !time.is_finite() || time.abs() > LAST_TIME { f64::NAN } else { time.trunc() + 0.0 }
}

/// The days from 1970-01-01 to a day of the proleptic Gregorian calendar, its month from 1 to 12; a day beyond the
/// month's last runs into the next month, as JavaScript's dates do.
#[must_use]
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month (1 to 12) and day of a count of days since 1970-01-01, in the proleptic Gregorian calendar (Howard
/// Hinnant's algorithm).
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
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

/// The parts of a time in milliseconds since 1970, UTC, as `new Date(milliseconds)` has them; `None` for an invalid
/// date (not finite, or beyond ±8.64e15).
#[must_use]
pub fn date_parts(milliseconds: f64) -> Option<DateParts> {
    let time = time_clip(milliseconds);
    if time.is_nan() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let time = time as i64;
    let days = time.div_euclid(86_400_000);
    let in_day = time.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let part = |value: i64| u32::try_from(value).unwrap_or(0);
    Some(DateParts {
        year,
        month: part(month),
        day: part(day),
        hours: part(in_day / 3_600_000),
        minutes: part(in_day / 60_000 % 60),
        seconds: part(in_day / 1000 % 60),
        milliseconds: part(in_day % 1000),
    })
}

/// A time as `new Date(time).toISOString()` writes it: `2026-11-18T13:05:09.042Z`, a year beyond 0 to 9999 with its
/// sign and six digits; `None` where JavaScript throws a `RangeError` (a time a `Date` does not hold).
#[must_use]
pub fn iso_string(time: f64) -> Option<String> {
    let parts = date_parts(time)?;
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

/// JavaScript's `Date.UTC(year, month, day, hours)`, the month from 0 and any of them beyond its range carried over.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn date_utc(year: i64, month: i64, day: i64, hours: i64) -> f64 {
    let year = year + month.div_euclid(12);
    let month = month.rem_euclid(12) + 1;
    let days = days_from_civil(year, month, 1) + day - 1;
    time_clip(days as f64 * DAY + hours as f64 * 3_600_000.0)
}

/// The year and the month (from 0) of a time, in UTC, as `getUTCFullYear` and `getUTCMonth` give them.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn utc_year_month(time: f64) -> (i64, i64) {
    let (year, month, _) = civil_from_days((time / DAY).floor() as i64);
    (year, month - 1)
}

/// The time `Date.parse(text)` (and `new Date(text).getTime()`) gives, `NaN` when JavaScript cannot read the date:
/// V8's reader, ISO 8601 and the forms browsers have always read (`Mar 15 2024 10:30 GMT+0100`). A date and time
/// without an offset is local time in JavaScript; here it is UTC.
#[must_use]
pub fn date_parse(text: &str) -> f64 {
    let units: Vec<u16> = text.encode_utf16().collect();
    let Some(parts) = date_parser::parse(&units) else {
        return f64::NAN;
    };
    let day = make_day(parts.year, parts.month, parts.day);
    let time = parts.hour * 3_600_000.0 + parts.minute * 60_000.0 + parts.second * 1000.0 + parts.millisecond;
    let date = day * DAY + time;
    let date = match parts.offset_seconds {
        None => {
            // Local time: V8 refuses it beyond the range of dates and ten days, then takes the zone away.
            if !(-LAST_TIME - 864e6..=LAST_TIME + 864e6).contains(&date) {
                return f64::NAN;
            }
            date
        }
        Some(offset) => {
            let date = date - offset * 1000.0;
            if !(-LAST_TIME..=LAST_TIME).contains(&date) {
                return f64::NAN;
            }
            date
        }
    };
    time_clip(date)
}

/// The day of a year, a month from 0 and a day of the month, counted from 1970-01-01, as V8's `MakeDay` counts it.
fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !(-1_000_000.0..=1_000_000.0).contains(&year) || !(-10_000_000.0..=10_000_000.0).contains(&month) {
        return f64::NAN;
    }
    #[allow(clippy::cast_possible_truncation)]
    let (mut y, mut m) = (year as i64, month as i64);
    y += m / 12;
    m %= 12;
    if m < 0 {
        m += 12;
        y -= 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let days = days_from_civil(y, m + 1, 1) as f64;
    days + date.trunc() - 1.0
}

// ---------------------------------------------------------------------------------------------------------------
// Percent-encoding and base64.
// ---------------------------------------------------------------------------------------------------------------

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
/// padding optional, bits left over at the end dropped; `None` where `atob` throws.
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

// ---------------------------------------------------------------------------------------------------------------
// Characters folded as `normalize` folds them, with the tables of `unicode`.
// ---------------------------------------------------------------------------------------------------------------

fn in_ranges(ranges: &[(u32, u32)], character: char) -> bool {
    let point = u32::from(character);
    ranges
        .binary_search_by(|(from, to)| {
            if *to < point {
                Ordering::Less
            } else if *from > point {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

fn in_table(table: &'static [(u32, &'static str)], character: char) -> Option<&'static str> {
    let point = u32::from(character);
    table.binary_search_by_key(&point, |(each, _)| *each).ok().and_then(|at| table.get(at)).map(|(_, text)| *text)
}

/// Whether a character is a combining mark, `\p{M}`.
#[must_use]
pub fn is_mark(character: char) -> bool {
    in_ranges(MARKS, character)
}

/// Whether a character is a decimal digit, `\p{Nd}`.
#[must_use]
pub fn is_decimal_digit(character: char) -> bool {
    in_ranges(DIGITS, character)
}

/// A character without its accents and its case, as `character.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()`
/// writes it: `É` is `e`, a mark alone is nothing, a Hangul syllable stays itself.
#[must_use]
pub fn folded_character(character: char) -> String {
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
#[must_use]
pub fn slug_of_character(character: char) -> String {
    if character.is_ascii() {
        let lower = character.to_ascii_lowercase();
        return if lower.is_ascii_lowercase() || lower.is_ascii_digit() { lower.to_string() } else { "-".to_owned() };
    }
    in_table(SLUGS, character).map_or_else(|| "-".to_owned(), str::to_owned)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn indents_json_as_json_stringify_with_two_spaces_does() {
        let value = json!({"b": [1, {"c": []}], "2": {}, "a": "x\n", "1": 2.5});
        assert_eq!(
            json_text_indented(&value),
            "{\n  \"1\": 2.5,\n  \"2\": {},\n  \"b\": [\n    1,\n    {\n      \"c\": []\n    }\n  ],\n  \"a\": \"x\\n\"\n}"
        );
        assert_eq!(json_text_indented(&json!(3.0)), "3");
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
    }

    #[test]
    fn writes_numbers_with_to_precision_to_fixed_and_to_exponential() {
        assert_eq!(to_precision(0.1 + 0.2, 12), "0.300000000000");
        assert_eq!(to_precision(5.0, 12), "5.00000000000");
        assert_eq!(to_precision(1e21, 12), "1.00000000000e+21");
        assert_eq!(to_precision(1.5e-7, 2), "1.5e-7");
        assert_eq!(to_precision(-123.456, 4), "-123.5");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(12.25, 1), "12.3");
        assert_eq!(to_fixed(0.05, 1), "0.1");
        assert_eq!(to_fixed(9.94, 1), "9.9");
        assert_eq!(to_fixed(0.0, 1), "0.0");
        assert_eq!(to_fixed(0.04, 1), "0.0");
        assert_eq!(to_fixed(69.696_969, 1), "69.7");
        assert_eq!(to_exponential(1_234_567_890.0, 2), "1.23e+9");
        assert_eq!(to_exponential(0.0001, 2), "1.00e-4");
        assert_eq!(to_exponential(0.0, 2), "0.00e+0");
        assert_eq!(to_exponential(9.996, 2), "1.00e+1");
        assert_eq!(locale_significant(1234.5, 4), "1,235");
        assert_eq!(locale_significant(0.0, 4), "0");
        assert_eq!(locale_significant(25.0, 4), "25");
        assert_eq!(locale_significant(0.001_234_56, 4), "0.001235");
        assert_eq!(locale_significant(999_950_000.0, 4), "1,000,000,000");
        assert_eq!(locale_significant(-12.5, 4), "-12.5");
    }

    #[test]
    fn rounds_as_math_round_and_to_fixed_do() {
        assert_eq!(math_round(2.5), 3.0);
        assert_eq!(math_round(-2.5), -2.0);
        assert_eq!(math_round(0.499_999_999_999_999_94), 0.0);
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(0.35, 1), "0.3");
        assert_eq!(to_fixed(3.25, 1), "3.3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(9.95, 1), "9.9");
        assert_eq!(to_fixed(9.96, 1), "10.0");
        assert_eq!(to_fixed(9.995, 2), "9.99");
        assert_eq!(to_fixed(99.96, 1), "100.0");
        assert_eq!(to_fixed(12.0, 1), "12.0");
        assert_eq!(to_fixed(1.5, 0), "2");
        assert_eq!(to_fixed(-1.25, 1), "-1.3");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(-0.06, 1), "-0.1");
        assert_eq!(to_fixed(-0.0, 1), "0.0");
        assert_eq!(math_min(1.0, f64::NAN).to_bits(), f64::NAN.to_bits());
        assert_eq!(math_max(1.0, 2.0), 2.0);
        assert_eq!(to_uint32(-1.0), 4_294_967_295);
        assert_eq!(to_uint32(f64::INFINITY), 0);
        assert_eq!(to_uint32(4_294_967_296.5), 0);
    }

    #[test]
    fn reads_numbers_as_number_and_parse_int_do() {
        assert_eq!(string_to_number(" 42 "), 42.0);
        assert_eq!(string_to_number(""), 0.0);
        assert_eq!(string_to_number("-1.5e3"), -1500.0);
        assert_eq!(string_to_number("1e3"), 1000.0);
        assert_eq!(string_to_number("1.5E+3"), 1500.0);
        assert_eq!(string_to_number("0x1f"), 31.0);
        assert_eq!(string_to_number("0x10"), 16.0);
        assert_eq!(string_to_number(".5"), 0.5);
        assert_eq!(string_to_number("-.5"), -0.5);
        assert_eq!(string_to_number("5."), 5.0);
        assert_eq!(string_to_number("-Infinity"), f64::NEG_INFINITY);
        assert!(string_to_number("inf").is_nan());
        assert!(string_to_number("1e").is_nan());
        assert!(string_to_number("12px").is_nan());
        assert!(string_to_number("1.2.3").is_nan());
        assert!(string_to_number("-0x1").is_nan());
        assert_eq!(string_to_number("0x20000000000001"), 9_007_199_254_740_992.0);
        assert_eq!(json_to_number(Some(&json!(["7"]))), 7.0);
        assert_eq!(json_to_number(Some(&json!([null]))), 0.0);
        assert!(json_to_number(Some(&json!({}))).is_nan());
        assert!(json_to_number(None).is_nan());
        assert_eq!(parse_int(" 6abc"), 6.0);
        assert!(parse_int("x6").is_nan());
        assert_eq!(parse_int_hex(" -0x1f!"), -31.0);
        assert!(parse_int_hex("g").is_nan());
        assert!(is_whole_number_text("-12", true));
        assert!(!is_whole_number_text("-12", false));
    }

    #[test]
    fn counts_slices_and_compares_texts_by_utf16_code_units() {
        assert_eq!(js_trim("\u{FEFF} red\u{2028}"), "red");
        assert_eq!(js_trim("\u{0085}red"), "\u{0085}red");
        assert_eq!(js_slice("abc", 2), "ab");
        assert_eq!(js_slice("a😀b", 2), "a");
        assert_eq!(js_slice("a😀b", 3), "a😀");
        assert_eq!(utf16_length("a😀"), 3);
        assert_eq!(utf16_slice("a😀b", 1.0, 3.0), "😀");
        assert_eq!(utf16_slice("a😀b", -1.0, f64::INFINITY), "b");
        assert_eq!(utf16_slice("a😀b", 2.0, 1.0), "");
        assert_eq!(utf16_cmp("\u{ff61}", "😀"), Ordering::Greater);
        assert_eq!(utf16_last_index_of("a.b.c", '.', 2), Some(1));
        assert_eq!(utf16_last_index_of("abc", '.', 2), None);
        assert_eq!(text_decode(b"\xEF\xBB\xBFhi\xFF"), "hi\u{FFFD}");
        assert_eq!(string_of(None), "undefined");
        assert_eq!(string_of(Some(&json!([1, null, "a", [2, 3]]))), "1,,a,2,3");
        assert_eq!(string_of(Some(&json!({ "a": 1 }))), "[object Object]");
        assert_eq!(string_of(Some(&crate::json::bytes_json(&[1, 2]))), "1,2");
    }

    #[test]
    fn compares_texts_by_their_utf16_code_units() {
        assert_eq!(utf16_cmp("a", "b"), Ordering::Less);
        assert_eq!(utf16_cmp("b", "B"), Ordering::Greater);
        assert_eq!(utf16_cmp("same", "same"), Ordering::Equal);
        // U+FF5E is one code unit above the first of a surrogate pair, though its code point is below.
        assert_eq!(utf16_cmp("\u{FF5E}", "😀"), Ordering::Greater);
    }
    #[test]
    fn sorts_as_locale_compare_does() {
        let mut names = vec!["beta", "Alpha", "alpha", "_x", "10", "9"];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(names, vec!["_x", "10", "9", "alpha", "Alpha", "beta"]);
        assert_eq!(locale_compare("apple", "Banana"), Ordering::Less);
        assert_eq!(locale_compare("a", "A"), Ordering::Less);
        assert_eq!(locale_compare("a\u{1}b", "ab"), Ordering::Equal);
        // The order Node.js 24 gives these texts with `localeCompare`.
        let mut texts =
            vec!["e", "E", "é", "É", "f", "ea", "éa", "eb", "Éb", "a", "ä", "b", "ω", "Ω", "中", "日", "ñ", "n"];
        texts.sort_by(|one, other| locale_compare(one, other));
        assert_eq!(
            texts,
            vec!["a", "ä", "b", "e", "E", "é", "É", "ea", "éa", "eb", "Éb", "f", "n", "ñ", "ω", "Ω", "中", "日"]
        );
    }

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

    #[test]
    fn writes_json_as_json_stringify_does() {
        assert_eq!(
            json_text(&json!({ "a": [1, 2.5, "x\n"], "b": null, "c": 1e21 })),
            r#"{"a":[1,2.5,"x\n"],"b":null,"c":1e+21}"#
        );
        assert_eq!(json_text(&json!({ "b": 1, "2": 2, "1": 3 })), r#"{"1":3,"2":2,"b":1}"#);
        assert_eq!(json_text_of(None), "undefined");
        assert_eq!(json_quoted("a\"b\\\u{1}\u{7f}\u{2028}é"), "\"a\\\"b\\\\\\u0001\u{7f}\u{2028}é\"");
        assert_eq!(json_quoted_units(&[0xD83D]), "\"\\ud83d\"");
        assert_eq!(json_quoted_units(&[0xD83D, 0xDE00]), "\"😀\"");
    }

    #[test]
    fn orders_keys_as_javascript_does() {
        let object: JsonObject =
            serde_json::from_str(r#"{"b":1,"2":2,"1":3,"01":4,"4294967295":5,"4294967294":6}"#).unwrap();
        assert_eq!(js_keys(&object), vec!["1", "2", "4294967294", "b", "01", "4294967295"]);
        let ordered = js_ordered(object);
        let object: JsonObject = serde_json::from_str(r#"{"b":1,"2":1,"a":1,"01":1,"1":1}"#).unwrap();
        assert_eq!(js_keys(&object), vec!["1", "2", "b", "a", "01"]);
        assert_eq!(ordered.keys().next().map(String::as_str), Some("1"));
    }

    #[test]
    fn reads_and_writes_dates_as_javascript_does() {
        assert_eq!(iso_string(1_763_471_109_042.0).as_deref(), Some("2025-11-18T13:05:09.042Z"));
        assert_eq!(iso_string(-1.0).as_deref(), Some("1969-12-31T23:59:59.999Z"));
        assert_eq!(iso_string(0.0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(iso_string(f64::NAN), None);
        assert_eq!(iso_string(9e15), None);
        assert_eq!(date_parse("2024-01-01T00:00:00Z"), 1_704_067_200_000.0);
        assert_eq!(date_parse("2024-01-01"), 1_704_067_200_000.0);
        assert_eq!(date_parse("2024-01-01T01:00:00.5+01:00"), 1_704_067_200_500.0);
        assert_eq!(date_parse("January 1, 2024"), 1_704_067_200_000.0);
        assert_eq!(date_parse("2026-11-17T14:00:10Z"), 1_794_924_010_000.0);
        assert_eq!(date_parse("2026-11-17T14:00:10+01:00"), 1_794_920_410_000.0);
        assert_eq!(date_parse("2026-11-17T14:00:10.1234Z"), 1_794_924_010_123.0);
        assert_eq!(date_parse("2026-02-30"), 1_772_409_600_000.0);
        assert_eq!(date_parse("2026-11"), 1_793_491_200_000.0);
        assert!(date_parse("2026-11-17T14:00:10.Z").is_nan());
        assert_eq!(date_utc(2024, 12, 1, 0), date_parse("2025-01-01"));
        assert_eq!(date_utc(2024, 2, 1, 10), date_parse("2024-03-01T10:00Z"));
        assert_eq!(utc_year_month(date_parse("2024-12-31T23:59:59.999Z")), (2024, 11));
        assert_eq!(days_from_civil(2026, 2, 30), days_from_civil(2026, 3, 2));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert!((date_parse("2024-02-30T00:00:00Z") - 1_709_251_200_000.0).abs() < 0.5);
        assert!((date_parse("2024-01-01T24:00:00Z") - 1_704_153_600_000.0).abs() < 0.5);
        assert!(date_parse("2024-01-01T24:01:00Z").is_nan());
        assert!(date_parse("2024-13-01").is_nan());
        assert!((date_parse("2024-01-01T10:20:30.123456Z") - 1_704_104_430_123.0).abs() < 0.5);
        assert!((date_parse("2024-01-01 10:20+0200") - 1_704_097_200_000.0).abs() < 0.5);
        assert!(date_parse("2024-01-01T10:20+25:00").is_nan());
        assert!((date_parse("0000-01-01") + 62_167_219_200_000.0).abs() < 0.5);
        assert_eq!(iso_string(-62_198_755_200_000.0).as_deref(), Some("-000001-01-01T00:00:00.000Z"));
        assert_eq!(iso_string(253_402_300_800_000.0).as_deref(), Some("+010000-01-01T00:00:00.000Z"));
        assert_eq!(iso_string(-1.5).as_deref(), Some("1969-12-31T23:59:59.999Z"));
    }

    #[test]
    fn percent_encodes_and_decodes_as_javascript() {
        assert_eq!(encode_uri_component("p@s:s/ é!"), "p%40s%3As%2F%20%C3%A9!");
        assert_eq!(decode_uri_component("p%40ss%C3%A9+"), Some("p@ssé+".to_owned()));
        assert_eq!(decode_uri_component("%zz"), None);
        assert_eq!(decode_uri_component("%+1"), None);
        assert_eq!(decode_uri_component("%C3"), None);
        assert_eq!(decode_uri_component("%ED%A0%80"), None);
        assert_eq!(decode_uri_component("%"), None);
    }

    #[test]
    fn reads_and_writes_base64_as_atob_and_btoa() {
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_encode(b"hi"), "aGk=");
        assert_eq!(base64_decode("a"), None);
        assert_eq!(base64_decode("YW I"), Some(b"ab".to_vec()));
        assert_eq!(base64_decode("YWI="), Some(b"ab".to_vec()));
        assert_eq!(base64_decode("aGVsbG8"), Some(b"hello".to_vec()));
        assert_eq!(base64_decode("Y"), None);
        assert_eq!(base64_decode("Y$=="), None);
    }

    #[test]
    fn reads_numbers_of_text_as_javascript_does() {
        let cases = [
            ("", 0.0),
            ("  12 ", 12.0),
            ("1.5", 1.5),
            (".5", 0.5),
            ("5.", 5.0),
            ("-2e3", -2000.0),
            ("0x1f", 31.0),
            ("0b101", 5.0),
            ("+Infinity", f64::INFINITY),
        ];
        for (text, number) in cases {
            assert_eq!(string_to_number(text), number, "{text:?}");
        }
        for text in ["abc", "1,2", "0x", "-0x1", "inf", "NaN", "1e", ".", "1_000"] {
            assert!(string_to_number(text).is_nan(), "{text:?}");
        }
    }

    #[test]
    fn rounds_as_math_round() {
        assert_eq!(math_round(2.5), 3.0);
        assert_eq!(math_round(-2.5), -2.0);
        assert_eq!(math_round(0.499_999_999_999_999_94), 0.0);
        assert!(math_round(f64::NAN).is_nan());
    }

    #[test]
    fn writes_values_as_string_does() {
        assert_eq!(string_of(None), "undefined");
        assert_eq!(string_of(Some(&json!(null))), "null");
        assert_eq!(string_of(Some(&json!(42))), "42");
        assert_eq!(string_of(Some(&json!([1, null, "a"]))), "1,,a");
        assert_eq!(string_of(Some(&json!({ "a": 1 }))), "[object Object]");
        assert_eq!(string_of(Some(&crate::json::Bytes::from_text("AB").to_json())), "65,66");
    }

    #[test]
    fn decodes_bytes_as_text_decoder() {
        assert_eq!(text_decode(b"\xEF\xBB\xBFdb0"), "db0");
        assert_eq!(text_decode(b"a\xFFb"), "a\u{FFFD}b");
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
}
