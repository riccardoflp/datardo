//! Ported from `src/features/transfer/generate/strings.ts`
//! Generated strings (`transfer.generate-values`): the first rule that fits the field's name and its examples, among
//! UUIDs, emails, URLs, ISO dates, phones, prefixed codes, names, cities, countries, streets, ids, hexadecimal ids,
//! codes, words and text. Ported from Mongoster's `src/shared/generate.ts`.
//!
//! The patterns of the TypeScript are written as plain tests of the characters; lengths are counted in UTF-16 code
//! units, as JavaScript counts them, and the draws are made in the same order.

use super::draw::{Draw, ascii, capital, lower_first};
use super::words::{CITIES, COUNTRIES, COUNTRY_CODES, FIRST_NAMES, LAST_NAMES, STREET_TYPES, STREETS, is_first_name};
use datardo_shared::js::{date_parse, is_js_space, iso_string, js_number_text, math_round, utf16_length};
use datardo_shared::json::serialize_js_number;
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

/// Whether `count` ASCII digits are from `at`.
fn digits_at(bytes: &[u8], at: usize, count: usize) -> bool {
    bytes.get(at..at + count).is_some_and(|part| part.iter().all(u8::is_ascii_digit))
}

/// `/^\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?$/`.
fn is_iso_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    let date = digits_at(bytes, 0, 4)
        && bytes.get(4) == Some(&b'-')
        && digits_at(bytes, 5, 2)
        && bytes.get(7) == Some(&b'-')
        && digits_at(bytes, 8, 2);
    if !date {
        return false;
    }
    if bytes.len() == 10 {
        return true;
    }
    let time = matches!(bytes.get(10), Some(b'T' | b' '))
        && digits_at(bytes, 11, 2)
        && bytes.get(13) == Some(&b':')
        && digits_at(bytes, 14, 2);
    if !time {
        return false;
    }
    let mut at = 16;
    if bytes.get(at) == Some(&b':') {
        if !digits_at(bytes, at + 1, 2) {
            return false;
        }
        at += 3;
        if bytes.get(at) == Some(&b'.') {
            let digits =
                bytes.get(at + 1..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count();
            if digits == 0 {
                return false;
            }
            at += 1 + digits;
        }
    }
    match bytes.get(at..).unwrap_or_default() {
        [] | [b'Z'] => true,
        [b'+' | b'-', zone @ ..] => match zone {
            [_, _, b':', _, _] => digits_at(zone, 0, 2) && digits_at(zone, 3, 2),
            [_, _, _, _] => digits_at(zone, 0, 4),
            _ => false,
        },
        _ => false,
    }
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
    let lengths: Vec<f64> = examples.iter().map(|example| utf16_length(example.as_ref()) as f64).collect();
    let sum: f64 = lengths.iter().sum();
    Lengths {
        min: lengths.iter().copied().fold(f64::INFINITY, f64::min),
        max: lengths.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        avg: sum / lengths.len() as f64,
    }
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
        let clamp = move |n: f64| chars.min.max(chars.max.min(math_round(n)));
        if examples.len() >= 5 {
            let mean = examples.iter().map(|example| utf16_length(example) as f64).sum::<f64>() / length_f64(examples);
            let scale = if mean > 0.0 { chars.avg / mean } else { 1.0 };
            let examples = examples.to_vec();
            return Box::new(move |draw: &mut Draw| {
                let picked = draw.pick(&examples).map_or(0, |example| utf16_length(example)) as f64;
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
                if utf16_length(example) == 10 {
                    date_parse(&format!("{example}T00:00:00Z"))
                } else {
                    date_parse(example)
                }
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
            let iso = iso_string(from + draw.random() * (to - from)).unwrap_or_default();
            let part = |start: usize, end: usize| iso.get(start..end).unwrap_or_default();
            if utf16_length(&sample) == 10 {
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
    let first_length = examples.first().map_or(0, |first| utf16_length(first));
    let same_length = !examples.is_empty() && examples.iter().all(|example| utf16_length(example) == first_length);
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
        draw.mimic(&sample, phone, fixed.get(&utf16_length(&sample)).map(Vec::as_slice))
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
            total += utf16_length(&word) as f64;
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
            let next = total + if drawn.is_empty() { 0.0 } else { 1.0 } + utf16_length(&word) as f64;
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
}
