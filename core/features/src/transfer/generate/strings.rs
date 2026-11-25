//! Ported from `src/features/transfer/generate/strings.ts`
//! Generated strings (`transfer.generate-values`): the first rule that fits the field's name and its examples, among
//! UUIDs, emails, URLs, ISO dates, phones, prefixed codes, names, cities, countries, streets, ids, hexadecimal ids,
//! codes, words and text. Ported from Mongoster's `src/shared/generate.ts`.
//!
//! The patterns of the TypeScript are written as plain tests of the characters; lengths are counted in UTF-16 code
//! units, as JavaScript counts them, and the draws are made in the same order.

use super::draw::{Draw, ascii, capital, js_length, lower_first};
use super::words::{CITIES, COUNTRIES, COUNTRY_CODES, FIRST_NAMES, LAST_NAMES, STREET_TYPES, STREETS, is_first_name};
use datardo_shared::json::serialize_js_number;
use datardo_shared::text_units::{is_js_space, js_number_text};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How the strings of a field are made: one string per call, drawn with the generator's draws.
pub type Make = Box<dyn Fn(&mut Draw) -> String>;

/// The lengths of the strings of a field: one length per call.
pub type LengthPlan = Box<dyn Fn(&mut Draw) -> f64>;

const DAY: f64 = 86_400_000.0;

/// The field's name in lower case without separators: `first_name` → `firstname`.
#[must_use]
pub fn name_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        .collect()
}

fn has_digit(text: &str) -> bool {
    text.chars().any(|character| character.is_ascii_digit())
}

fn has_space(text: &str) -> bool {
    text.chars().any(is_js_space)
}

/// `\p{L}`, as near as the standard library tells it.
fn is_letter(character: char) -> bool {
    character.is_alphabetic()
}

/// `/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i`
fn is_uuid_text(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(part, length)| part.len() == length && part.chars().all(|character| character.is_ascii_hexdigit()))
}

/// `/^[0-9a-f]+$/i`
fn is_hex_text(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|character| character.is_ascii_hexdigit())
}

/// `/^[^@\s]+@[^@\s]+\.[a-z]{2,}$/i`
fn is_email_text(text: &str) -> bool {
    if has_space(text) {
        return false;
    }
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.contains('@') {
        return false;
    }
    domain.rsplit_once('.').is_some_and(|(name, ending)| {
        !name.is_empty() && ending.len() >= 2 && ending.chars().all(|character| character.is_ascii_alphabetic())
    })
}

/// `^[a-z][a-z0-9+.-]*://`, case aside: the length of the scheme and its `://`, when the text starts with them.
fn scheme_length(text: &str) -> Option<usize> {
    let mut characters = text.char_indices();
    if !characters.next().is_some_and(|(_, first)| first.is_ascii_alphabetic()) {
        return None;
    }
    let end = text
        .char_indices()
        .skip(1)
        .find(|(_, character)| !(character.is_ascii_alphanumeric() || matches!(character, '+' | '.' | '-')))
        .map_or(text.len(), |(index, _)| index);
    text.get(end..).filter(|rest| rest.starts_with("://")).map(|_| end + 3)
}

/// `/^[a-z][a-z0-9+.-]*:\/\/[^\s/]+/i`
fn is_url_text(text: &str) -> bool {
    scheme_length(text)
        .and_then(|start| text.get(start..))
        .is_some_and(|rest| rest.chars().next().is_some_and(|character| character != '/' && !is_js_space(character)))
}

/// `/^([a-z][a-z0-9+.-]*:\/\/[^/?#\s]+)([^?#]*)/i`: the scheme and host, and the path.
fn url_parts(text: &str) -> Option<(&str, &str)> {
    let start = scheme_length(text)?;
    let rest = text.get(start..)?;
    let host = rest.find(|character: char| matches!(character, '/' | '?' | '#') || is_js_space(character));
    let host_end = start + host.unwrap_or(rest.len());
    if host_end == start {
        return None;
    }
    let after = text.get(host_end..)?;
    let path_end = host_end + after.find(['?', '#']).unwrap_or(after.len());
    Some((text.get(..host_end)?, text.get(host_end..path_end)?))
}

fn url_path(url: &str) -> Option<&str> {
    url_parts(url).map(|(_, path)| path)
}

/// Two ASCII digits from `at`, as a number.
fn two_digits(bytes: &[u8], at: usize) -> Option<u32> {
    let first = bytes.get(at).filter(|byte| byte.is_ascii_digit())?;
    let second = bytes.get(at + 1).filter(|byte| byte.is_ascii_digit())?;
    Some(u32::from(first - b'0') * 10 + u32::from(second - b'0'))
}

/// A date and time as the pattern of ISO texts reads it: the numbers, and the offset in minutes when one is written.
struct IsoParts {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millisecond: u32,
    /// The zone: its sign (-1 or 1), hours and minutes; `None` for a date and time without one, which JavaScript
    /// reads in the system's zone.
    offset: Option<(i64, u32, u32)>,
}

/// `/^\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?$/`, read.
#[allow(clippy::similar_names)]
fn iso_parts(text: &str) -> Option<IsoParts> {
    let bytes = text.as_bytes();
    let year = two_digits(bytes, 0)? * 100 + two_digits(bytes, 2)?;
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let mut parts = IsoParts {
        year: i64::from(year),
        month: two_digits(bytes, 5)?,
        day: two_digits(bytes, 8)?,
        hour: 0,
        minute: 0,
        second: 0,
        millisecond: 0,
        offset: Some((1, 0, 0)),
    };
    if bytes.len() == 10 {
        return Some(parts);
    }
    if !matches!(bytes.get(10), Some(b'T' | b' ')) || bytes.get(13) != Some(&b':') {
        return None;
    }
    parts.hour = two_digits(bytes, 11)?;
    parts.minute = two_digits(bytes, 14)?;
    let mut at = 16;
    if bytes.get(at) == Some(&b':') {
        parts.second = two_digits(bytes, at + 1)?;
        at += 3;
        if bytes.get(at) == Some(&b'.') {
            let digits =
                bytes.get(at + 1..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count();
            if digits == 0 {
                return None;
            }
            let first: Vec<u32> = bytes
                .get(at + 1..at + 1 + digits.min(3))
                .unwrap_or_default()
                .iter()
                .map(|byte| u32::from(byte - b'0'))
                .collect();
            parts.millisecond = (0..3).fold(0, |sum, index| sum * 10 + first.get(index).copied().unwrap_or(0));
            at += 1 + digits;
        }
    }
    parts.offset = match bytes.get(at..).unwrap_or_default() {
        [] => None,
        [b'Z'] => Some((1, 0, 0)),
        [sign @ (b'+' | b'-'), zone @ ..] => {
            let (hours, minutes) = match zone {
                [_, _, b':', _, _] => (two_digits(zone, 0)?, two_digits(zone, 3)?),
                [_, _, _, _] => (two_digits(zone, 0)?, two_digits(zone, 2)?),
                _ => return None,
            };
            Some((if *sign == b'-' { -1 } else { 1 }, hours, minutes))
        }
        _ => return None,
    };
    Some(parts)
}

fn is_iso_text(text: &str) -> bool {
    iso_parts(text).is_some()
}

/// The days from 1970-01-01 to a date of the proleptic Gregorian calendar; a day past the month's end runs on.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = i64::from(month);
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// The date of a number of days from 1970-01-01.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// What `Date.parse` gives for the texts of the pattern of ISO texts, `NaN` for any other. A date and time without a
/// zone is read as UTC: JavaScript reads it in the system's zone, which a pure function does not know.
#[allow(clippy::cast_precision_loss)]
fn parse_date(text: &str) -> f64 {
    let Some(parts) = iso_parts(text) else {
        return f64::NAN;
    };
    let late = parts.hour == 24 && (parts.minute > 0 || parts.second > 0 || parts.millisecond > 0);
    let (sign, hours, minutes) = parts.offset.unwrap_or((1, 0, 0));
    if hours > 23
        || minutes > 59
        || !(1..=12).contains(&parts.month)
        || !(1..=31).contains(&parts.day)
        || parts.hour > 24
        || late
        || parts.minute > 59
        || parts.second > 59
    {
        return f64::NAN;
    }
    let days = days_from_civil(parts.year, parts.month, parts.day);
    let seconds =
        i64::from(parts.hour * 3600 + parts.minute * 60 + parts.second) - sign * i64::from(hours * 3600 + minutes * 60);
    ((days * 86_400 + seconds) * 1000 + i64::from(parts.millisecond)) as f64
}

/// What `new Date(time).toISOString()` writes: `2024-01-02T10:20:30.123Z`, the year in six digits and a sign beyond
/// 0 to 9999.
#[allow(clippy::cast_possible_truncation)]
fn iso_string(time: f64) -> String {
    let whole = time.trunc() as i64;
    let days = whole.div_euclid(86_400_000);
    let of_day = whole.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    };
    format!(
        "{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600_000,
        of_day / 60_000 % 60,
        of_day / 1000 % 60,
        of_day % 1000
    )
}

/// `^\+?[\d\s()./-]{7,20}$`, with 7 digits at least and one of `\s().+/-`.
fn is_phone(text: &str) -> bool {
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let rest = text.strip_prefix('+').unwrap_or(text);
    let length = rest.chars().count();
    let shaped = (7..=20).contains(&length)
        && rest.chars().all(|character| {
            character.is_ascii_digit() || is_js_space(character) || matches!(character, '(' | ')' | '.' | '/' | '-')
        });
    let marked =
        text.chars().any(|character| is_js_space(character) || matches!(character, '(' | ')' | '.' | '+' | '/' | '-'));
    shaped && digits >= 7 && marked
}

/// `/^\p{Lu}[\p{L}'-]+( \p{Lu}[\p{L}'.-]*){1,2}$/u`: two or three words in capital.
fn is_person_text(text: &str) -> bool {
    let words: Vec<&str> = text.split(' ').collect();
    if !(2..=3).contains(&words.len()) {
        return false;
    }
    words.iter().enumerate().all(|(index, word)| {
        let mut characters = word.chars();
        let Some(first) = characters.next() else {
            return false;
        };
        let rest = characters.as_str();
        let fits = |character: char| {
            is_letter(character) || character == '\'' || character == '-' || (index > 0 && character == '.')
        };
        first.is_uppercase() && (index > 0 || !rest.is_empty()) && rest.chars().all(fits)
    })
}

/// The names of fields that hold the name of a person.
fn is_person_field(key: &str) -> bool {
    const NAMED: [&str; 12] = [
        "full", "display", "contact", "customer", "owner", "author", "employee", "person", "patient", "student",
        "teacher", "manager",
    ];
    const ALONE: [&str; 12] = [
        "author", "owner", "customer", "contact", "employee", "person", "patient", "student", "teacher", "manager",
        "assignee", "reporter",
    ];
    key.strip_suffix("name").is_some_and(|start| NAMED.contains(&start)) || ALONE.contains(&key)
}

fn common_prefix_length(examples: &[String]) -> usize {
    let mut prefix: Vec<u16> = examples.first().map(|first| first.encode_utf16().collect()).unwrap_or_default();
    for example in examples {
        let units: Vec<u16> = example.encode_utf16().collect();
        while !units.starts_with(&prefix) {
            prefix.pop();
        }
    }
    prefix.len()
}

/// The distinct words of the examples, without punctuation: the vocabulary of generated text.
#[must_use]
pub fn vocabulary<T: AsRef<str>>(examples: &[T]) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let separator = |character: char| is_js_space(character) || "-_.,;:!?()\"/".contains(character);
    for example in examples {
        for word in example.as_ref().split(separator) {
            if word.chars().count() >= 2 && word.chars().all(is_letter) {
                let lower = word.to_lowercase();
                if !words.contains(&lower) {
                    words.push(lower);
                }
            }
        }
    }
    words
}

/// How the words of a token are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CaseStyle {
    Lower,
    Upper,
    Capital,
    Camel,
}

#[allow(clippy::cast_precision_loss)]
fn case_style(examples: &[String]) -> CaseStyle {
    let count = |test: fn(&str) -> bool| examples.iter().filter(|example| test(example)).count() as f64;
    let share = 0.6 * examples.len() as f64;
    if count(|example| !example.chars().any(|character| character.is_ascii_lowercase())) >= share
        && count(|example| example.chars().any(|character| character.is_ascii_uppercase())) > 0.0
    {
        return CaseStyle::Upper;
    }
    if count(|example| example.chars().next().is_some_and(|first| first.is_ascii_uppercase())) >= share {
        return CaseStyle::Capital;
    }
    let camel = |example: &str| {
        let lower = example.chars().take_while(char::is_ascii_lowercase).count();
        lower > 0 && example.chars().nth(lower).is_some_and(|character| character.is_ascii_uppercase())
    };
    if count(camel) >= share { CaseStyle::Camel } else { CaseStyle::Lower }
}

fn apply_case(text: &str, style: CaseStyle) -> String {
    match style {
        CaseStyle::Upper => text.to_uppercase(),
        CaseStyle::Capital => capital(text),
        CaseStyle::Lower | CaseStyle::Camel => lower_first(text),
    }
}

/// The lengths of the examples: the shortest, the longest and the mean, in UTF-16 code units.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lengths {
    /// The shortest.
    #[serde(serialize_with = "serialize_js_number")]
    pub min: f64,
    /// The longest.
    #[serde(serialize_with = "serialize_js_number")]
    pub max: f64,
    /// The mean.
    #[serde(serialize_with = "serialize_js_number")]
    pub avg: f64,
}

/// The lengths of the examples, or 5 to 20 around 10 when there are none.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn lengths_of<T: AsRef<str>>(examples: &[T]) -> Lengths {
    if examples.is_empty() {
        return Lengths { min: 5.0, max: 20.0, avg: 10.0 };
    }
    let lengths: Vec<f64> = examples.iter().map(|example| js_length(example.as_ref()) as f64).collect();
    let sum: f64 = lengths.iter().sum();
    Lengths {
        min: lengths.iter().copied().fold(f64::INFINITY, f64::min),
        max: lengths.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        avg: sum / lengths.len() as f64,
    }
}

/// `Math.round`: the nearest whole number, a half rounded up.
pub(crate) fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// The share of the examples a test holds for, as a count to compare with a share of their number.
#[allow(clippy::cast_precision_loss)]
fn count_of(examples: &[String], test: impl Fn(&str) -> bool) -> f64 {
    examples.iter().filter(|example| test(example)).count() as f64
}

#[allow(clippy::cast_precision_loss)]
fn length_f64(examples: &[String]) -> f64 {
    examples.len() as f64
}

/// The strings of one field, drawn with a generator's draws.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Strings {
    /// The time, in milliseconds since 1970, around which dates are drawn when the examples have none.
    pub now: f64,
}

impl Strings {
    /// The strings made at a time.
    #[must_use]
    pub fn new(now: f64) -> Self {
        Self { now }
    }

    /// Lengths like the examples' (or the range seen), for words and text.
    #[allow(clippy::cast_precision_loss)]
    pub fn length_plan(&self, examples: &[String], chars: Lengths) -> LengthPlan {
        let clamp = move |n: f64| chars.min.max(chars.max.min(js_round(n)));
        if examples.len() >= 5 {
            let mean = examples.iter().map(|example| js_length(example) as f64).sum::<f64>() / length_f64(examples);
            let scale = if mean > 0.0 { chars.avg / mean } else { 1.0 };
            let examples = examples.to_vec();
            return Box::new(move |draw: &mut Draw| {
                let picked = draw.pick(&examples).map_or(0, |example| js_length(example)) as f64;
                clamp(picked * scale * (0.85 + 0.3 * draw.random()))
            });
        }
        let Lengths { min, max, .. } = chars;
        let mode = min.max(max.min(3.0 * chars.avg - min - max));
        Box::new(move |draw: &mut Draw| {
            if max <= min {
                return min;
            }
            let u = draw.random();
            let c = (mode - min) / (max - min);
            let low = min + (u * (max - min) * (mode - min)).sqrt();
            clamp(if u < c { low } else { max - ((1.0 - u) * (max - min) * (max - mode)).sqrt() })
        })
    }

    /// How the strings of a field are made, from its name (as [`name_key`]) and its examples.
    pub fn kind(&self, key: &str, examples: &[String], length: LengthPlan) -> Make {
        let most =
            |test: fn(&str) -> bool| !examples.is_empty() && count_of(examples, test) >= 0.8 * length_f64(examples);
        let none = examples.is_empty();
        if most(is_uuid_text) || (none && (key.contains("uuid") || key.contains("guid"))) {
            let upper = examples.first().is_some_and(|first| *first == first.to_uppercase());
            return Box::new(move |draw: &mut Draw| if upper { draw.uuid().to_uppercase() } else { draw.uuid() });
        }
        if most(is_email_text) || (none && key.ends_with("mail")) {
            return email_plan(examples);
        }
        let url_key = ["url", "link", "website", "href"].iter().any(|ending| key.ends_with(ending));
        if most(is_url_text) || (none && url_key) {
            return url_plan(examples);
        }
        if most(is_iso_text) {
            return self.iso_plan(examples);
        }
        let phone_key =
            key.contains("phone") || key.contains("mobile") || key.starts_with("tel") || key.contains("fax");
        if (!none && examples.iter().all(|example| is_phone(example))) || (none && phone_key) {
            if none {
                return Box::new(|draw: &mut Draw| {
                    let first = draw.digits(3);
                    format!("+1 555-{first}-{}", draw.digits(4))
                });
            }
            return shape_plan(examples, true, false);
        }
        let prefixed = examples.len() >= 3
            && examples.iter().all(|example| !has_space(example) && has_digit(example))
            && common_prefix_length(examples) >= 2;
        if prefixed {
            return shape_plan(examples, false, key == "id");
        }
        named_kind(key, examples).unwrap_or_else(|| shaped_kind(key, examples, length))
    }

    fn iso_plan(&self, examples: &[String]) -> Make {
        let times: Vec<f64> = examples
            .iter()
            .map(|example| {
                if js_length(example) == 10 { parse_date(&format!("{example}T00:00:00Z")) } else { parse_date(example) }
            })
            .filter(|time| !time.is_nan())
            .collect();
        let (mut from, mut to) = if times.is_empty() {
            (self.now - 365.0 * DAY, self.now)
        } else {
            (
                times.iter().copied().fold(f64::INFINITY, f64::min),
                times.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            )
        };
        if to - from < DAY {
            from -= 182.0 * DAY;
            to += 182.0 * DAY;
        }
        let examples = examples.to_vec();
        Box::new(move |draw: &mut Draw| {
            let sample = draw.pick(&examples).cloned().unwrap_or_default();
            let iso = iso_string(from + draw.random() * (to - from));
            let part = |start: usize, end: usize| iso.get(start..end).unwrap_or_default();
            if js_length(&sample) == 10 {
                return part(0, 10).to_owned();
            }
            let time = if has_seconds(&sample) { part(11, 19) } else { part(11, 16) };
            let digits = fraction(&js_units_from(&sample, 19)).map_or_else(String::new, |fraction| {
                let width = fraction.len();
                format!(".{}", format!("{:0<width$}", part(20, 23)).get(..width).unwrap_or_default())
            });
            let separator = js_units_from(&sample, 10).encode_utf16().take(1).collect::<Vec<_>>();
            format!("{}{}{time}{digits}{}", part(0, 10), String::from_utf16_lossy(&separator), zone(&sample))
        })
    }
}

/// The text from a UTF-16 code unit on, as `slice(start)` cuts it.
fn js_units_from(text: &str, start: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().skip(start).collect();
    String::from_utf16_lossy(&units)
}

/// `/^.{11}\d{2}:\d{2}:\d{2}/u`
fn has_seconds(sample: &str) -> bool {
    let characters: Vec<char> = sample.chars().collect();
    let line_end = |character: &char| matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let Some(head) = characters.get(..11) else {
        return false;
    };
    let digit = |index: usize| characters.get(index).is_some_and(char::is_ascii_digit);
    let colon = |index: usize| characters.get(index) == Some(&':');
    !head.iter().any(line_end)
        && digit(11)
        && digit(12)
        && colon(13)
        && digit(14)
        && digit(15)
        && colon(16)
        && digit(17)
        && digit(18)
}

/// `/\.(\d+)/u.exec(text)?.[1]`: the digits after the first `.` followed by digits.
fn fraction(text: &str) -> Option<String> {
    text.match_indices('.').find_map(|(index, _)| {
        let digits: String = text.get(index + 1..)?.chars().take_while(char::is_ascii_digit).collect();
        (!digits.is_empty()).then_some(digits)
    })
}

/// `/(Z|[+-]\d{2}:?\d{2})$/u.exec(text)?.[1] ?? ''`: the zone that ends the text.
fn zone(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let ends = |pattern: &str| {
        let length = pattern.chars().count();
        characters.len() >= length
            && characters.get(characters.len() - length..).is_some_and(|tail| {
                tail.iter().zip(pattern.chars()).all(|(character, shape)| match shape {
                    's' => matches!(character, '+' | '-'),
                    'd' => character.is_ascii_digit(),
                    _ => *character == shape,
                })
            })
    };
    for (pattern, length) in [("sdd:dd", 6), ("sdddd", 5), ("Z", 1)] {
        if ends(pattern) {
            return characters.get(characters.len() - length..).unwrap_or_default().iter().collect();
        }
    }
    String::new()
}

/// Names, places and streets, by the field's name.
fn named_kind(key: &str, examples: &[String]) -> Option<Make> {
    let pick = |items: &'static [&'static str]| -> Option<Make> {
        Some(Box::new(move |draw: &mut Draw| draw.pick_text(items)))
    };
    let either = |options: &[&str]| options.contains(&key);
    if either(&["firstname", "givenname", "forename", "namefirst", "namegiven"]) {
        return pick(FIRST_NAMES);
    }
    if either(&["lastname", "familyname", "surname", "namelast", "namefamily"]) {
        return pick(LAST_NAMES);
    }
    if either(&["username", "loginname", "nickname", "screenname", "handle", "login"]) {
        return Some(Box::new(Draw::username));
    }
    if person_like(key, examples) {
        return Some(Box::new(|draw: &mut Draw| {
            let first = draw.pick_text(FIRST_NAMES);
            format!("{first} {}", draw.pick_text(LAST_NAMES))
        }));
    }
    if key.ends_with("city") || key.ends_with("town") {
        return pick(CITIES);
    }
    if key.ends_with("country") || key.ends_with("countrycode") {
        let codes = !examples.is_empty()
            && examples
                .iter()
                .all(|example| example.len() == 2 && example.chars().all(|character| character.is_ascii_uppercase()));
        return pick(if codes { COUNTRY_CODES } else { COUNTRIES });
    }
    if is_street_key(key) {
        if examples.iter().any(|example| has_digit(example)) {
            let examples = examples.to_vec();
            return Some(Box::new(move |draw: &mut Draw| {
                let sample = draw.pick_text(&examples);
                replace_numbers(&sample, draw)
            }));
        }
        return Some(Box::new(|draw: &mut Draw| {
            let number = js_number_text(1.0 + draw.below(250.0));
            let street = draw.pick_text(STREETS);
            format!("{number} {street} {}", draw.pick_text(STREET_TYPES))
        }));
    }
    None
}

/// `/^(street|address|addressline\d?|address\d)$/`
fn is_street_key(key: &str) -> bool {
    let one_digit = |rest: &str| rest.len() == 1 && rest.chars().all(|character| character.is_ascii_digit());
    key == "street"
        || key == "address"
        || key.strip_prefix("addressline").is_some_and(|rest| rest.is_empty() || one_digit(rest))
        || key.strip_prefix("address").is_some_and(one_digit)
}

/// Every run of digits replaced by a number of as many digits, in order.
fn replace_numbers(text: &str, draw: &mut Draw) -> String {
    let mut made = String::new();
    let mut digits = String::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
            continue;
        }
        if !digits.is_empty() {
            made.push_str(&draw.number_like(&digits));
            digits.clear();
        }
        made.push(character);
    }
    if !digits.is_empty() {
        made.push_str(&draw.number_like(&digits));
    }
    made
}

/// Names of people: by the field's name, or because the examples start with known first names.
fn person_like(key: &str, examples: &[String]) -> bool {
    let shaped: Vec<&String> = examples.iter().filter(|example| is_person_text(example)).collect();
    #[allow(clippy::cast_precision_loss)]
    let shaped_count = shaped.len() as f64;
    if !examples.is_empty() && shaped_count < 0.8 * length_f64(examples) {
        return false;
    }
    if is_person_field(key) {
        return true;
    }
    if examples.is_empty() {
        return key == "fullname";
    }
    #[allow(clippy::cast_precision_loss)]
    let known =
        shaped.iter().filter(|example| is_first_name(example.split(' ').next().unwrap_or_default())).count() as f64;
    known >= 0.3 * length_f64(examples)
}

/// Ids, hexadecimal ids, codes, words and text: by the shape of the examples.
fn shaped_kind(key: &str, examples: &[String], length: LengthPlan) -> Make {
    let no_space = !examples.is_empty() && examples.iter().all(|example| !has_space(example));
    if key == "id" && no_space {
        return shape_plan(examples, false, true);
    }
    let first_length = examples.first().map_or(0, |first| js_length(first));
    let same_length = !examples.is_empty() && examples.iter().all(|example| js_length(example) == first_length);
    let hex_ids =
        examples.iter().all(|example| is_hex_text(example)) && examples.iter().any(|example| has_digit(example));
    if same_length && first_length >= 8 && hex_ids {
        let upper = examples.iter().any(|example| example.chars().any(|character| ('A'..='F').contains(&character)));
        return Box::new(move |draw: &mut Draw| {
            let drawn = draw.hex_chars(first_length);
            if upper { drawn.to_uppercase() } else { drawn }
        });
    }
    if no_space && count_of(examples, has_digit) >= 0.5 * length_f64(examples) {
        return shape_plan(examples, false, false);
    }
    let words = vocabulary(examples);
    if no_space { token_plan(examples, length, words) } else { text_plan(examples, length, words) }
}

fn email_plan(examples: &[String]) -> Make {
    let domains: Vec<String> = examples
        .iter()
        .map(|example| example.get(example.rfind('@').map_or(0, |at| at + 1)..).unwrap_or_default().to_lowercase())
        .filter(|domain| domain.contains('.'))
        .collect();
    let pool = if domains.is_empty() {
        vec!["example.com".to_owned(), "example.org".to_owned(), "example.net".to_owned()]
    } else {
        domains
    };
    Box::new(move |draw: &mut Draw| {
        let first = draw.pick_text(FIRST_NAMES).to_lowercase();
        let last = draw.pick_text(LAST_NAMES).to_lowercase();
        let styles = [0, 1, 2, 3];
        let made = match draw.pick(&styles) {
            Some(&0) => format!("{first}.{last}"),
            Some(&1) => format!("{}{last}", first.chars().take(1).collect::<String>()),
            Some(&2) => format!("{first}{}", draw.digits(2)),
            _ => format!("{first}_{last}{}", draw.digits(1)),
        };
        let name = ascii(&made);
        format!("{name}@{}", draw.pick_text(&pool))
    })
}

#[allow(clippy::cast_precision_loss)]
fn url_plan(examples: &[String]) -> Make {
    let mut segments: HashMap<usize, HashSet<String>> = HashMap::new();
    for url in examples {
        for (index, segment) in url_path(url).unwrap_or_default().split('/').enumerate() {
            segments.entry(index).or_default().insert(segment.to_owned());
        }
    }
    let count = examples.len();
    let most_kept = 1f64.max(count as f64 / 4.0);
    let kept: HashSet<usize> = segments
        .iter()
        .filter(|(_, values)| count >= 3 && values.len() as f64 <= most_kept)
        .map(|(index, _)| *index)
        .collect();
    // An index no example reaches counts as many values as examples.
    let unseen_kept = count >= 3 && count as f64 <= most_kept;
    let keep = move |index: usize| if segments.contains_key(&index) { kept.contains(&index) } else { unseen_kept };
    let paths: Vec<&str> = examples.iter().map(|url| url_path(url).unwrap_or_default()).collect();
    let words = vocabulary(&paths);
    let examples = examples.to_vec();
    Box::new(move |draw: &mut Draw| {
        let sample =
            if examples.is_empty() { "https://www.example.com/a".to_owned() } else { draw.pick_text(&examples) };
        let Some((origin, path)) = url_parts(&sample) else {
            return sample;
        };
        let path: Vec<String> = path
            .split('/')
            .enumerate()
            .map(|(index, segment)| {
                if segment.is_empty() || keep(index) {
                    segment.to_owned()
                } else if has_digit(segment) {
                    draw.mimic(segment, false, None)
                } else {
                    draw.slug(segment, &words)
                }
            })
            .collect();
        format!("{origin}{}", path.join("/"))
    })
}

/// Strings shaped like the examples: a random example with its letters and digits replaced, except where all the
/// examples of that length (at least 3) have the same character. For an `_id`, digits always change.
fn shape_plan(examples: &[String], phone: bool, id: bool) -> Make {
    let mut by_length: HashMap<usize, Vec<Vec<u16>>> = HashMap::new();
    for example in examples {
        let units: Vec<u16> = example.encode_utf16().collect();
        by_length.entry(units.len()).or_default().push(units);
    }
    let mut fixed: HashMap<usize, Vec<bool>> = HashMap::new();
    for (length, list) in &by_length {
        let first = list.first().cloned().unwrap_or_default();
        let same = |index: usize| list.iter().all(|example| example.get(index) == first.get(index));
        let digit =
            |index: usize| first.get(index).is_some_and(|unit| (u16::from(b'0')..=u16::from(b'9')).contains(unit));
        if list.len() >= 3 {
            fixed.insert(*length, (0..*length).map(|index| same(index) && !(id && digit(index))).collect());
        }
    }
    let examples = examples.to_vec();
    Box::new(move |draw: &mut Draw| {
        let sample = draw.pick_text(&examples);
        draw.mimic(&sample, phone, fixed.get(&js_length(&sample)).map(Vec::as_slice))
    })
}

/// Single words or slugs: words joined like the examples, with their case.
#[allow(clippy::cast_precision_loss)]
fn token_plan(examples: &[String], length: LengthPlan, words: Vec<String>) -> Make {
    let separator = ["-", "_", "."]
        .into_iter()
        .find(|each| count_of(examples, |example| example.contains(each)) >= 0.3 * length_f64(examples))
        .unwrap_or("");
    let style = case_style(examples);
    Box::new(move |draw: &mut Draw| {
        let target = length(draw);
        let separator_length = separator.len() as f64;
        let mut drawn: Vec<String> = Vec::new();
        let mut total = 0.0;
        loop {
            let room = target - total - if drawn.is_empty() { 0.0 } else { separator_length };
            let word = if !separator.is_empty() || drawn.is_empty() {
                draw.word_near(&words, room)
            } else {
                draw.word(&words)
            };
            total += js_length(&word) as f64;
            drawn.push(word);
            if drawn.len() > 1 {
                total += separator_length;
            }
            if !(total < target - 2.0 && drawn.len() < 8) {
                break;
            }
        }
        let joined = if separator.is_empty() {
            drawn
                .iter()
                .enumerate()
                .map(|(index, word)| {
                    if index > 0 && style != CaseStyle::Lower && style != CaseStyle::Upper {
                        capital(word)
                    } else {
                        word.clone()
                    }
                })
                .collect::<String>()
        } else {
            drawn.join(separator)
        };
        apply_case(&joined, style)
    })
}

/// Text with spaces: words up to a similar length, capitalized and ended like the examples.
#[allow(clippy::cast_precision_loss)]
fn text_plan(examples: &[String], length: LengthPlan, words: Vec<String>) -> Make {
    let share = |test: &dyn Fn(&str) -> bool| {
        if examples.is_empty() { 0.0 } else { count_of(examples, test) / length_f64(examples) }
    };
    let capitalized = share(&|example| example.chars().next().is_some_and(char::is_uppercase)) >= 0.5;
    let title =
        share(&|example| example.split(is_js_space).all(|word| !word.chars().next().is_some_and(char::is_lowercase)))
            >= 0.6;
    let period = share(&|example| example.ends_with(['.', '!', '?'])) >= 0.5;
    Box::new(move |draw: &mut Draw| {
        let target = 1f64.max(length(draw) - if period { 1.0 } else { 0.0 });
        let mut drawn: Vec<String> = Vec::new();
        let mut total = 0.0;
        while total < target {
            let word = draw.word(&words);
            let next = total + if drawn.is_empty() { 0.0 } else { 1.0 } + js_length(&word) as f64;
            if !drawn.is_empty() && next - target > target - total {
                break;
            }
            drawn.push(word);
            total = next;
        }
        let text =
            if title { drawn.iter().map(|word| capital(word)).collect::<Vec<_>>().join(" ") } else { drawn.join(" ") };
        let shown = if capitalized { capital(&text) } else { text };
        if period { format!("{shown}.") } else { shown }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::generate::draw::seeded_random;
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;

    /// What the TypeScript made, from `tests/fixtures/transfer/generate.json`.
    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../../tests/fixtures/transfer/generate.json")).unwrap_or_default()
    }

    fn texts(value: &Json) -> Vec<String> {
        value
            .as_array()
            .map(|list| list.iter().filter_map(|each| each.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn makes_the_strings_of_the_typescript_for_each_field_and_seed() {
        let fixture = fixture();
        let now = fixture["now"].as_f64().unwrap_or_default();
        let cases = fixture["strings"].as_array().cloned().unwrap_or_default();
        assert!(cases.len() > 100);
        for case in cases {
            let seed = case["seed"].as_str().unwrap_or_default();
            let name = case["name"].as_str().unwrap_or_default();
            let examples = texts(&case["examples"]);
            let mut draw = Draw::new(seeded_random(seed));
            let strings = Strings::new(now);
            let length = strings.length_plan(&examples, lengths_of(&examples));
            let make = strings.kind(&name_key(name), &examples, length);
            let values: Vec<String> = (0..8).map(|_| make(&mut draw)).collect();
            assert_eq!(values, texts(&case["values"]), "{seed:?} {name} {examples:?}");
        }
    }

    #[test]
    fn keys_vocabularies_and_lengths_as_the_typescript_does() {
        let helpers = fixture()["helpers"].clone();
        let keys: Vec<String> =
            ["first_name", "E-Mail", "Address Line 2", "\u{DC}serName"].iter().map(|name| name_key(name)).collect();
        assert_eq!(keys, texts(&helpers["nameKey"]));
        let words = vocabulary(&["Hello world, hello-again!", "\u{C7}a va? \"quoted\" (paren) a/b", "x1 yy"]);
        assert_eq!(words, texts(&helpers["vocabulary"]));
        let lengths = json!([to_json(&lengths_of::<&str>(&[])), to_json(&lengths_of(&["ab", "abcd", "\u{1F600}"]))]);
        assert_eq!(lengths, helpers["lengthsOf"]);
    }

    #[test]
    fn reads_and_writes_dates_as_javascript_does() {
        assert!((parse_date("2024-02-30T00:00:00Z") - 1_709_251_200_000.0).abs() < 0.5);
        assert!((parse_date("2024-01-01T24:00:00Z") - 1_704_153_600_000.0).abs() < 0.5);
        assert!(parse_date("2024-01-01T24:01:00Z").is_nan());
        assert!(parse_date("2024-13-01").is_nan());
        assert!((parse_date("2024-01-01T10:20:30.123456Z") - 1_704_104_430_123.0).abs() < 0.5);
        assert!((parse_date("2024-01-01 10:20+0200") - 1_704_097_200_000.0).abs() < 0.5);
        assert!(parse_date("2024-01-01T10:20+25:00").is_nan());
        assert!((parse_date("0000-01-01") + 62_167_219_200_000.0).abs() < 0.5);
        assert_eq!(iso_string(-62_198_755_200_000.0), "-000001-01-01T00:00:00.000Z");
        assert_eq!(iso_string(253_402_300_800_000.0), "+010000-01-01T00:00:00.000Z");
        assert_eq!(iso_string(-1.5), "1969-12-31T23:59:59.999Z");
    }
}
