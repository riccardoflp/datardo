//! What the schema and chart areas need of JavaScript's values, so that they read and write exactly as the TypeScript
//! did: `JSON.stringify`, `Number(value)`, `Date.parse`, `toISOString`, `Date.UTC`, `toPrecision`, `toFixed`,
//! `toExponential`, `toLocaleString('en-US', { maximumSignificantDigits })`, `Math.round`, `Math.min` and `Math.max`.
//! It ports no file of its own: these rules of JavaScript belong in `datardo_shared::text_units`, where they can move.

use datardo_shared::json::Json;
use datardo_shared::text_units::{js_number_text, js_trim};

/// A value as JavaScript's `JSON.stringify` writes it: no spaces, numbers as JavaScript writes them.
#[must_use]
pub fn stringify(value: &Json) -> String {
    match value {
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(_) | Json::Null | Json::Bool(_) => serde_json::to_string(value).unwrap_or_default(),
        Json::Array(items) => format!("[{}]", items.iter().map(stringify).collect::<Vec<_>>().join(",")),
        Json::Object(object) => {
            let fields: Vec<String> = object
                .iter()
                .map(|(key, item)| format!("{}:{}", stringify(&Json::String(key.clone())), stringify(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

/// The length of a text as JavaScript counts it: in UTF-16 code units.
#[must_use]
pub fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `Math.round`: the nearest whole number, a half rounded up (`-2.5` is `-2`).
#[must_use]
pub fn round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `Math.min` of two numbers: `NaN` when either is.
#[must_use]
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

/// `Math.max` of two numbers: `NaN` when either is.
#[must_use]
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// A text read as JavaScript's `Number(text)` reads it: trimmed, empty as 0, the `0x`, `0o` and `0b` forms,
/// `Infinity` with its sign, and a decimal literal; anything else `NaN`.
#[must_use]
pub fn string_to_number(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    for (prefixes, radix) in [(["0x", "0X"], 16), (["0o", "0O"], 8), (["0b", "0B"], 2)] {
        if let Some(digits) = prefixes.iter().find_map(|prefix| text.strip_prefix(prefix)) {
            return radix_value(digits, radix);
        }
    }
    let (sign, body) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(text)),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if !is_decimal_literal(body) {
        return f64::NAN;
    }
    body.parse::<f64>().map_or(f64::NAN, |value| sign * value)
}

fn radix_value(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() {
        return f64::NAN;
    }
    let mut value = 0.0;
    for character in digits.chars() {
        match character.to_digit(radix) {
            Some(digit) => value = value * f64::from(radix) + f64::from(digit),
            None => return f64::NAN,
        }
    }
    value
}

/// Digits, with a point and digits after it, then an exponent: `1.5`, `.5`, `5.`, `1e-7`; at least one digit.
fn is_decimal_literal(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (text.get(..at).unwrap_or_default(), Some(text.get(at + 1..).unwrap_or_default())),
        None => (text, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.chars().all(|character| character.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || whole.len() + fraction.len() == 0 {
        return false;
    }
    match exponent {
        None => true,
        Some(exponent) => {
            let unsigned = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            !unsigned.is_empty() && digits(unsigned)
        }
    }
}

/// A value read as JavaScript's `Number(value)` reads it; `None` is `undefined`, which is `NaN`.
#[must_use]
pub fn json_to_number(value: Option<&Json>) -> f64 {
    match value {
        None | Some(Json::Object(_)) => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(flag)) => f64::from(u8::from(*flag)),
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Json::String(text)) => string_to_number(text),
        Some(array @ Json::Array(_)) => string_to_number(&string_of(array)),
    }
}

/// A value as JavaScript's `String(value)` writes it, for what `Number` reads of an array.
fn string_of(value: &Json) -> String {
    match value {
        Json::Null => String::new(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => text.clone(),
        Json::Array(items) => items.iter().map(string_of).collect::<Vec<_>>().join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    }
}

const DAY: f64 = 86_400_000.0;

/// The milliseconds JavaScript's `Date` holds at most, either side of 1970.
const LAST_TIME: f64 = 8.64e15;

/// JavaScript's `TimeClip`: a time beyond what a `Date` holds is `NaN`, a fraction is dropped.
fn time_clip(time: f64) -> f64 {
    if !time.is_finite() || time.abs() > LAST_TIME { f64::NAN } else { time.trunc() + 0.0 }
}

/// The days from 1970-01-01 to a day of the proleptic Gregorian calendar, its month from 1 to 12.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month (1 to 12) and day of a count of days since 1970-01-01, in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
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

/// A time as JavaScript's `Date.prototype.toISOString` writes it: `1970-01-01T00:00:00.000Z`, a year beyond 0 to 9999
/// with its sign and six digits. `None` where JavaScript throws: a time a `Date` does not hold.
#[must_use]
pub fn iso_string(time: f64) -> Option<String> {
    const DAY_MS: i64 = 86_400_000;
    let time = time_clip(time);
    if time.is_nan() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let whole = time as i64;
    let (days, in_day) = (whole.div_euclid(DAY_MS), whole.rem_euclid(DAY_MS));
    let (year, month, day) = civil_from_days(days);
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    };
    let (hours, minutes) = (in_day / 3_600_000, in_day / 60_000 % 60);
    let (seconds, millis) = (in_day / 1000 % 60, in_day % 1000);
    Some(format!("{year_text}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{millis:03}Z"))
}

/// A text read as JavaScript's `Date.parse` reads the date time string format of ECMAScript: `2024-01-05`,
/// `2024-01-05T10:00:00.000Z`, `+002024-01-05T10:00+02:00`; anything else `NaN`. A time without an offset is read as
/// UTC (JavaScript reads it in the local time zone, which a pure function does not know).
#[must_use]
pub fn date_parse(text: &str) -> f64 {
    IsoReader { bytes: text.as_bytes(), at: 0 }.time().unwrap_or(f64::NAN)
}

struct IsoReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl IsoReader<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn digits(&mut self, count: usize) -> Option<i64> {
        let mut value = 0;
        for _ in 0..count {
            let byte = self.peek().filter(u8::is_ascii_digit)?;
            value = value * 10 + i64::from(byte - b'0');
            self.at += 1;
        }
        Some(value)
    }

    #[allow(clippy::cast_precision_loss)]
    fn time(&mut self) -> Option<f64> {
        let year = match self.peek() {
            Some(sign @ (b'+' | b'-')) => {
                self.at += 1;
                let digits = self.digits(6)?;
                if sign == b'-' && digits == 0 {
                    return None;
                }
                if sign == b'-' { -digits } else { digits }
            }
            _ => self.digits(4)?,
        };
        let (mut month, mut day) = (1, 1);
        if self.eat(b'-') {
            month = self.digits(2)?;
            if self.eat(b'-') {
                day = self.digits(2)?;
            }
        }
        let (mut hours, mut minutes, mut seconds, mut millis, mut offset) = (0, 0, 0, 0, 0);
        if self.eat(b'T') {
            hours = self.digits(2)?;
            if !self.eat(b':') {
                return None;
            }
            minutes = self.digits(2)?;
            if self.eat(b':') {
                seconds = self.digits(2)?;
                if self.eat(b'.') {
                    let start = self.at;
                    while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                        self.at += 1;
                    }
                    let fraction = self.bytes.get(start..self.at).unwrap_or_default();
                    if fraction.is_empty() {
                        return None;
                    }
                    millis = fraction
                        .iter()
                        .chain(b"00".iter())
                        .take(3)
                        .fold(0, |sum, byte| sum * 10 + i64::from(byte - b'0'));
                }
            }
            if !self.eat(b'Z')
                && let Some(sign @ (b'+' | b'-')) = self.peek()
            {
                self.at += 1;
                let offset_hours = self.digits(2)?;
                if !self.eat(b':') {
                    return None;
                }
                let offset_minutes = self.digits(2)?;
                if offset_hours > 23 || offset_minutes > 59 {
                    return None;
                }
                let size = offset_hours * 60 + offset_minutes;
                offset = if sign == b'-' { -size } else { size };
            }
        }
        let after_midnight = hours == 24 && (minutes, seconds, millis) == (0, 0, 0);
        let valid = self.at == self.bytes.len()
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && (hours < 24 || after_midnight)
            && minutes < 60
            && seconds < 60;
        if !valid {
            return None;
        }
        let days = days_from_civil(year, month, day);
        let in_day = ((hours * 60 + minutes - offset) * 60 + seconds) * 1000 + millis;
        let time = time_clip(days as f64 * DAY + in_day as f64);
        if time.is_nan() { None } else { Some(time) }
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

/// `number.toPrecision(precision)`.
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

/// `number.toFixed(fraction)`.
#[must_use]
pub fn to_fixed(value: f64, fraction: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    let size = value.abs();
    let places = i64::try_from(fraction).unwrap_or(0);
    // The whole number n = size × 10^fraction, as its digits.
    let whole = if size == 0.0 {
        "0".to_owned()
    } else {
        let exact = exact_digits(size);
        let kept = i64::from(exact.exponent) + 1 + places;
        if kept < 0 || (kept == 0 && exact.digits.first().is_none_or(|digit| *digit < 5)) {
            "0".to_owned()
        } else if kept == 0 {
            "1".to_owned()
        } else {
            let number = rounded(&exact, usize::try_from(kept).unwrap_or(1));
            let length = i64::from(number.exponent) + 1 + places;
            let mut text = digit_text(&number.digits);
            text.push_str(&zeros(length - i64::try_from(text.len()).unwrap_or(0)));
            text
        }
    };
    let text = if fraction == 0 {
        whole
    } else {
        let padded = format!("{}{whole}", zeros(places + 1 - i64::try_from(whole.len()).unwrap_or(0)));
        let (integer, decimals) = padded.split_at(padded.len() - fraction);
        format!("{integer}.{decimals}")
    };
    format!("{}{text}", sign_of(value))
}

/// `number.toExponential(fraction)`.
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

/// `number.toLocaleString('en-US', { maximumSignificantDigits: most })`: rounded a half away from zero, without the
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_numbers_as_javascript_does() {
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
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(0.499_999_999_999_999_94), 0.0);
        assert_eq!(round(2.5), 3.0);
    }

    #[test]
    fn reads_numbers_and_dates_as_javascript_does() {
        assert_eq!(string_to_number(" 42 "), 42.0);
        assert_eq!(string_to_number(""), 0.0);
        assert_eq!(string_to_number("0x10"), 16.0);
        assert_eq!(string_to_number("-Infinity"), f64::NEG_INFINITY);
        assert!(string_to_number("inf").is_nan());
        assert!(string_to_number("1.2.3").is_nan());
        assert_eq!(string_to_number("1.5E+3"), 1500.0);
        assert_eq!(json_to_number(Some(&json!(["7"]))), 7.0);
        assert!(json_to_number(None).is_nan());
        assert_eq!(date_parse("2024-01-01T00:00:00Z"), 1_704_067_200_000.0);
        assert_eq!(date_parse("2024-01-01"), 1_704_067_200_000.0);
        assert_eq!(date_parse("2024-01-01T01:00:00.5+01:00"), 1_704_067_200_500.0);
        assert!(date_parse("January 1, 2024").is_nan());
        assert_eq!(date_utc(2024, 12, 1, 0), date_parse("2025-01-01"));
        assert_eq!(date_utc(2024, 2, 1, 10), date_parse("2024-03-01T10:00Z"));
        assert_eq!(utc_year_month(date_parse("2024-12-31T23:59:59.999Z")), (2024, 11));
        assert_eq!(iso_string(0.0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(iso_string(9e15), None);
    }

    #[test]
    fn stringifies_as_javascript_does() {
        assert_eq!(stringify(&json!({ "a": [1, 2.5, "x\n"], "b": null })), r#"{"a":[1,2.5,"x\n"],"b":null}"#);
        assert_eq!(utf16_length("a😀"), 3);
    }
}
