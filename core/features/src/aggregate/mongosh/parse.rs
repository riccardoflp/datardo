//! Ported from `src/features/aggregate/mongosh/parse.ts`
//! Reads mongosh syntax into a value as canonical Extended JSON, with the type of every value known: JSON with the
//! freedoms of JSON5 (keys without quotes, single quotes, comments, a comma after the last entry, `0x1F`, `.5`,
//! `Infinity`), the helpers of mongosh (`ObjectId("…")`, `ISODate("…")`, `NumberLong(5)`, …) and regular expressions.
//! It reads the text and never evaluates it.
//!
//! This is the stand-in for `query.parse` (M9) that the pipeline editor needs, with the card's function
//! `parsedValue(text, now, newId)`, until the two are merged. Its messages are worded as JSON5 words them
//! (`JSON5: invalid end of input at 1:11`), which the cards of the aggregate area quote.
//!
//! The text is read as JavaScript reads it, by UTF-16 code units: the columns of the messages count them.

use super::helpers::{HelperProblem, Makers, NewId, date_value, double_text, helper_value, is_helper, no_makers};
use crate::monitor::parts::ejson::{js_date_parse, js_string_to_number};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::is_js_space;
use serde::Serialize;
use serde_json::json;

/// Why a text is not a value, and where: the line and the column, from 1.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ParseError {
    /// The message, with `at line:column` when it is one of JSON5's.
    pub message: String,
    /// The line, from 1.
    pub line: usize,
    /// The column, from 1, in UTF-16 code units.
    pub column: usize,
}

/// A value read, or why the text is not one and where.
pub type ParsedValue = Result<Json, ParseError>;

/// A parsed value as the TypeScript `ParsedValue` writes it: `{ ok: true, value }` or `{ ok: false, message, line,
/// column }`.
#[must_use]
pub fn parsed_value_json(parsed: &ParsedValue) -> Json {
    match parsed {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(error) => {
            json!({ "ok": false, "message": error.message, "line": error.line, "column": error.column })
        }
    }
}

struct Problem {
    message: String,
    at: usize,
}

const INT32_LEAST: i128 = -2_147_483_648;
const INT32_MOST: i128 = 2_147_483_647;
const INT64_LEAST: i128 = -9_223_372_036_854_775_808;
const INT64_MOST: i128 = 9_223_372_036_854_775_807;

/// Whether a key is an array index, which a JavaScript object lists first, in ascending order.
fn array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.starts_with('0') || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index < u32::MAX)
}

/// An object with its keys in the order a JavaScript object has them: the array indexes first, ascending, then the
/// other keys in the order they were added.
#[must_use]
pub fn js_ordered(object: JsonObject) -> JsonObject {
    if !object.keys().any(|key| array_index(key).is_some()) {
        return object;
    }
    let mut indexes: Vec<(u32, String, Json)> = Vec::new();
    let mut others = JsonObject::new();
    for (key, value) in object {
        match array_index(&key) {
            Some(index) => indexes.push((index, key, value)),
            None => {
                others.insert(key, value);
            }
        }
    }
    indexes.sort_by_key(|(index, _, _)| *index);
    let mut ordered: JsonObject = indexes.into_iter().map(|(_, key, value)| (key, value)).collect();
    ordered.extend(others);
    ordered
}

/// `Object.fromEntries`: a later entry of a key replaces its value where the key first was.
fn from_entries(entries: Vec<(String, Json)>) -> JsonObject {
    let mut object = JsonObject::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    js_ordered(object)
}

/// A character as JSON5 writes it in a message: `'"'` as `'\"'`, a line break as `'\n'`.
fn character_text(character: &str) -> String {
    match character {
        "'" => "\\'".to_owned(),
        "\"" => "\\\"".to_owned(),
        "\\" => "\\\\".to_owned(),
        "\n" => "\\n".to_owned(),
        "\r" => "\\r".to_owned(),
        _ => match character.chars().next() {
            Some(first) if u32::from(first) < 0x20 => format!("\\x{:02x}", u32::from(first)),
            _ => character.to_owned(),
        },
    }
}

/// Whether a unit is an ASCII digit.
fn is_digit(unit: u16) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&unit)
}

fn is_hex_digit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_hexdigit())
}

fn is_ascii_letter(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphabetic())
}

/// `[\w$]`.
fn is_word_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$')
}

/// `[A-Za-z_$]`.
fn is_word_start(unit: u16) -> bool {
    is_ascii_letter(unit) || unit == u16::from(b'_') || unit == u16::from(b'$')
}

fn unit(character: u8) -> u16 {
    u16::from(character)
}

/// Whether a unit is a line terminator, which `.` of a regular expression does not match.
fn is_line_terminator(unit: u16) -> bool {
    matches!(unit, 0x0a | 0x0d | 0x2028 | 0x2029)
}

/// Whether a unit is white space as `\s` of a regular expression reads it.
fn is_space_unit(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_js_space)
}

/// A whole number of digits (decimal or `0x`) as the narrowest type that holds it: `Int32`, `Int64`, else `Double`.
fn whole_number(digits: &str) -> Json {
    let negative = digits.starts_with('-');
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    let (radix, body) = match unsigned.strip_prefix("0x").or_else(|| unsigned.strip_prefix("0X")) {
        Some(hex) => (16, hex),
        None => (10, unsigned),
    };
    let body = body.trim_start_matches('0');
    let magnitude = if body.is_empty() { Some(0) } else { i128::from_str_radix(body, radix).ok() };
    if let Some(magnitude) = magnitude {
        let whole = if negative { -magnitude } else { magnitude };
        if (INT32_LEAST..=INT32_MOST).contains(&whole) {
            return json!({ "$numberInt": whole.to_string() });
        }
        if (INT64_LEAST..=INT64_MOST).contains(&whole) {
            return json!({ "$numberLong": whole.to_string() });
        }
    }
    let value = if radix == 10 {
        body.parse::<f64>().unwrap_or(f64::INFINITY)
    } else {
        body.chars().filter_map(|each| each.to_digit(16)).fold(0.0, |value, digit| value * 16.0 + f64::from(digit))
    };
    json!({ "$numberDouble": double_text(if negative { -value } else { value }) })
}

/// `Number(value)` of a value written by hand: a number, or the text of `$numberInt` or `$numberDouble`.
fn plain_number(value: &Json) -> Option<f64> {
    match value {
        Json::Number(number) => number.as_f64(),
        Json::Object(object) => {
            let inner =
                ["$numberInt", "$numberDouble"].iter().find_map(|key| object.get(*key).filter(|each| !each.is_null()));
            inner.and_then(Json::as_str).map(js_string_to_number)
        }
        _ => None,
    }
}

/// Extended JSON written by hand, in its relaxed forms too, made canonical: `{ $date: "2024-01-01" }`.
fn canonical_wrapper(object: JsonObject) -> Result<Json, HelperProblem> {
    let mut keys = object.keys();
    let (Some(key), None) = (keys.next(), keys.next()) else {
        return Ok(Json::Object(object));
    };
    let Some(inner) = object.get(key) else {
        return Ok(Json::Object(object));
    };
    match key.as_str() {
        "$date" => {
            let time = match inner {
                Json::String(text) => Some(js_date_parse(text).unwrap_or(f64::NAN)),
                other => plain_number(other),
            };
            Ok(match time {
                Some(time) if !time.is_nan() => date_value(time),
                _ => Json::Object(object),
            })
        }
        "$timestamp" => {
            let field = |name: &str| inner.get(name).and_then(plain_number).unwrap_or(0.0);
            Ok(json!({ "$timestamp": { "t": js_number(field("t")), "i": js_number(field("i")) } }))
        }
        "$minKey" | "$maxKey" => {
            let mut wrapper = JsonObject::new();
            wrapper.insert(key.clone(), Json::from(1));
            Ok(Json::Object(wrapper))
        }
        "$uuid" => match inner {
            Json::String(_) => helper_value("UUID", std::slice::from_ref(inner), &mut no_makers()),
            _ => Ok(Json::Object(object)),
        },
        _ => Ok(Json::Object(object)),
    }
}

/// The reader of one text, from its start.
struct Reader<'m, 'a> {
    source: Vec<u16>,
    position: usize,
    makers: &'m mut Makers<'a>,
}

impl Reader<'_, '_> {
    /// The whole text as one value.
    fn document(&mut self) -> Result<Json, Problem> {
        let value = self.value()?;
        self.skip_space()?;
        if self.position < self.source.len() {
            return Err(self.unexpected());
        }
        Ok(value)
    }

    fn peek(&self) -> Option<u16> {
        self.source.get(self.position).copied()
    }

    fn peek_is(&self, character: u8) -> bool {
        self.peek() == Some(unit(character))
    }

    fn end_of_input(&self) -> Problem {
        Problem { message: "JSON5: invalid end of input".to_owned(), at: self.position }
    }

    /// The character at the position, as one UTF-16 unit, or the whole character when it is a pair of surrogates.
    fn character_at(&self) -> Option<String> {
        let first = self.peek()?;
        let units: &[u16] = match self.source.get(self.position + 1) {
            Some(second) if (0xd800..0xdc00).contains(&first) && (0xdc00..0xe000).contains(second) => {
                &self.source[self.position..self.position + 2]
            }
            _ => &self.source[self.position..=self.position],
        };
        Some(String::from_utf16_lossy(units))
    }

    fn unexpected(&self) -> Problem {
        match self.character_at() {
            None => self.end_of_input(),
            Some(character) => Problem {
                message: format!("JSON5: invalid character '{}'", character_text(&character)),
                at: self.position,
            },
        }
    }

    /// The index of `needle` in the source from `from`, as `indexOf`.
    fn index_of(&self, needle: &[u16], from: usize) -> Option<usize> {
        if from > self.source.len() {
            return None;
        }
        self.source[from..].windows(needle.len()).position(|window| window == needle).map(|index| index + from)
    }

    fn skip_space(&mut self) -> Result<(), Problem> {
        loop {
            let Some(first) = self.peek() else { return Ok(()) };
            let second = self.source.get(self.position + 1).copied();
            if is_space_unit(first) {
                self.position += 1;
            } else if first == unit(b'/') && second == Some(unit(b'/')) {
                self.position = self.index_of(&[unit(b'\n')], self.position).unwrap_or(self.source.len());
            } else if first == unit(b'/') && second == Some(unit(b'*')) {
                match self.index_of(&[unit(b'*'), unit(b'/')], self.position + 2) {
                    Some(end) => self.position = end + 2,
                    None => {
                        self.position = self.source.len();
                        return Err(self.end_of_input());
                    }
                }
            } else {
                return Ok(());
            }
        }
    }

    fn expect(&mut self, character: u8) -> Result<(), Problem> {
        self.skip_space()?;
        if !self.peek_is(character) {
            return Err(self.unexpected());
        }
        self.position += 1;
        Ok(())
    }

    fn value(&mut self) -> Result<Json, Problem> {
        self.skip_space()?;
        let Some(character) = self.peek() else {
            return Err(self.end_of_input());
        };
        if character == unit(b'{') {
            return self.object();
        }
        if character == unit(b'[') {
            return Ok(Json::Array(self.list(b'[', b']')?));
        }
        if character == unit(b'"') || character == unit(b'\'') {
            return Ok(Json::String(self.string()?));
        }
        if character == unit(b'/') {
            return self.regex();
        }
        if character == unit(b'-') || character == unit(b'+') || character == unit(b'.') || is_digit(character) {
            self.number()
        } else {
            self.word()
        }
    }

    fn object(&mut self) -> Result<Json, Problem> {
        let start = self.position;
        self.position += 1;
        let mut entries: Vec<(String, Json)> = Vec::new();
        self.skip_space()?;
        while !self.peek_is(b'}') {
            let key = self.key()?;
            self.expect(b':')?;
            let value = self.value()?;
            entries.push((key, value));
            self.skip_space()?;
            if !self.peek_is(b',') {
                break;
            }
            self.position += 1;
            self.skip_space()?;
        }
        self.expect(b'}')?;
        // A `$uuid` that is not one throws in TypeScript, out of the parser; it is a problem of the object here.
        canonical_wrapper(from_entries(entries)).map_err(|HelperProblem(message)| Problem { message, at: start })
    }

    /// The word of `[A-Za-z_$][\w$]*` at a place, if one starts there.
    fn word_at(&self, from: usize) -> Option<String> {
        let first = *self.source.get(from)?;
        if !is_word_start(first) {
            return None;
        }
        let length = self.source[from..].iter().take_while(|each| is_word_unit(**each)).count();
        Some(String::from_utf16_lossy(&self.source[from..from + length]))
    }

    fn key(&mut self) -> Result<String, Problem> {
        if self.peek_is(b'"') || self.peek_is(b'\'') {
            return self.string();
        }
        let Some(word) = self.word_at(self.position) else {
            return Err(self.unexpected());
        };
        self.position += word.len();
        Ok(word)
    }

    /// The items of a list, `[1, 2]` or the arguments of a helper `(1, 2)`; a comma may follow the last.
    fn list(&mut self, open: u8, close: u8) -> Result<Vec<Json>, Problem> {
        self.expect(open)?;
        let mut items = Vec::new();
        self.skip_space()?;
        while !self.peek_is(close) {
            items.push(self.value()?);
            self.skip_space()?;
            if !self.peek_is(b',') {
                break;
            }
            self.position += 1;
            self.skip_space()?;
        }
        self.expect(close)?;
        Ok(items)
    }

    fn string(&mut self) -> Result<String, Problem> {
        let quote = self.peek();
        let mut value: Vec<u16> = Vec::new();
        self.position += 1;
        loop {
            let character = self.peek();
            if character == quote {
                break;
            }
            let Some(character) = character else {
                return Err(self.end_of_input());
            };
            if character == unit(b'\n') || character == unit(b'\r') {
                return Err(self.unexpected());
            }
            if character == unit(b'\\') {
                value.extend(self.escape()?);
            } else {
                value.push(character);
            }
            self.position += 1;
        }
        self.position += 1;
        Ok(String::from_utf16_lossy(&value))
    }

    fn escape(&mut self) -> Result<Vec<u16>, Problem> {
        self.position += 1;
        let Some(character) = self.peek() else {
            return Err(self.end_of_input());
        };
        let hex_length = if character == unit(b'u') {
            4
        } else if character == unit(b'x') {
            2
        } else {
            0
        };
        if hex_length == 0 {
            let simple = match u8::try_from(character).ok() {
                Some(b'\n') => return Ok(vec![]),
                Some(b'n') => unit(b'\n'),
                Some(b'r') => unit(b'\r'),
                Some(b't') => unit(b'\t'),
                Some(b'b') => 0x08,
                Some(b'f') => 0x0c,
                Some(b'v') => 0x0b,
                Some(b'0') => 0,
                _ => character,
            };
            return Ok(vec![simple]);
        }
        let start = self.position + 1;
        let hex = self.source.get(start..start + hex_length);
        let Some(hex) = hex.filter(|units| units.iter().all(|each| is_hex_digit(*each))) else {
            return Err(self.unexpected());
        };
        let code = hex
            .iter()
            .filter_map(|each| char::from_u32(u32::from(*each)).and_then(|digit| digit.to_digit(16)))
            .fold(0_u32, |code, digit| code * 16 + digit);
        self.position += hex_length;
        Ok(vec![u16::try_from(code).unwrap_or(0xfffd)])
    }

    /// The digits of `[-+]?(0[xX][0-9a-fA-F]+|Infinity|NaN|(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?)` at the position.
    fn number_at(&self) -> Option<usize> {
        let source = &self.source;
        let mut at = self.position;
        if matches!(source.get(at), Some(sign) if *sign == unit(b'-') || *sign == unit(b'+')) {
            at += 1;
        }
        let starts = |word: &str| {
            let units: Vec<u16> = word.encode_utf16().collect();
            source.get(at..at + units.len()) == Some(&units[..])
        };
        if source.get(at) == Some(&unit(b'0'))
            && matches!(source.get(at + 1), Some(x) if *x == unit(b'x') || *x == unit(b'X'))
        {
            let digits =
                source.get(at + 2..).map_or(0, |rest| rest.iter().take_while(|each| is_hex_digit(**each)).count());
            if digits > 0 {
                return Some(at + 2 + digits);
            }
        }
        if starts("Infinity") {
            return Some(at + 8);
        }
        if starts("NaN") {
            return Some(at + 3);
        }
        let count_digits =
            |from: usize| source.get(from..).map_or(0, |rest| rest.iter().take_while(|each| is_digit(**each)).count());
        let whole = count_digits(at);
        let mut end = if whole > 0 {
            let mut end = at + whole;
            if source.get(end) == Some(&unit(b'.')) {
                end += 1;
                end += count_digits(end);
            }
            end
        } else if source.get(at) == Some(&unit(b'.')) && count_digits(at + 1) > 0 {
            at + 1 + count_digits(at + 1)
        } else {
            return None;
        };
        if matches!(source.get(end), Some(e) if *e == unit(b'e') || *e == unit(b'E')) {
            let mut exponent = end + 1;
            if matches!(source.get(exponent), Some(sign) if *sign == unit(b'-') || *sign == unit(b'+')) {
                exponent += 1;
            }
            let digits = count_digits(exponent);
            if digits > 0 {
                end = exponent + digits;
            }
        }
        Some(end)
    }

    fn number(&mut self) -> Result<Json, Problem> {
        let Some(end) = self.number_at() else {
            return Err(self.unexpected());
        };
        let digits = String::from_utf16_lossy(&self.source[self.position..end]);
        self.position = end;
        let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(&digits);
        let is_whole = unsigned.bytes().all(|byte| byte.is_ascii_digit())
            || ((unsigned.starts_with("0x") || unsigned.starts_with("0X"))
                && unsigned.len() > 2
                && unsigned[2..].bytes().all(|byte| byte.is_ascii_hexdigit()));
        let value = if is_whole {
            whole_number(&digits)
        } else {
            let text = digits.strip_prefix('+').unwrap_or(&digits);
            json!({ "$numberDouble": double_text(js_string_to_number(text)) })
        };
        if let Some(told) = self.makers.on_plain_number.as_mut() {
            told(&value, &digits);
        }
        Ok(value)
    }

    /// The end of `\/((?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n[])+)\/([A-Za-z]*)` at the position: the end of the pattern
    /// (before its closing slash) and the end of the options.
    fn regex_at(&self) -> Option<(usize, usize)> {
        let source = &self.source;
        let escape_at = |at: usize| {
            source.get(at) == Some(&unit(b'\\')) && source.get(at + 1).is_some_and(|each| !is_line_terminator(*each))
        };
        let mut at = self.position + 1;
        let start = at;
        while let Some(&character) = source.get(at) {
            if escape_at(at) {
                at += 2;
            } else if character == unit(b'[') {
                let mut inside = at + 1;
                loop {
                    match source.get(inside) {
                        Some(&each) if each == unit(b']') => break,
                        Some(_) if escape_at(inside) => inside += 2,
                        Some(&each) if each != unit(b'\\') && each != unit(b'\n') => inside += 1,
                        // A class never closed: the pattern stops before it, on a `[` that is not its slash.
                        _ => return None,
                    }
                }
                at = inside + 1;
            } else if character != unit(b'/') && character != unit(b'\\') && character != unit(b'\n') {
                at += 1;
            } else {
                break;
            }
        }
        if at == start || source.get(at) != Some(&unit(b'/')) {
            return None;
        }
        let options =
            source.get(at + 1..).map_or(0, |rest| rest.iter().take_while(|each| is_ascii_letter(**each)).count());
        Some((at, at + 1 + options))
    }

    fn regex(&mut self) -> Result<Json, Problem> {
        let Some((pattern_end, end)) = self.regex_at() else {
            return Err(self.unexpected());
        };
        let pattern_units = &self.source[self.position + 1..pattern_end];
        let written = String::from_utf16_lossy(&self.source[pattern_end + 1..end]);
        self.position = end;
        let mut options: Vec<char> = written.chars().filter(|each| "imsxu".contains(*each)).collect();
        options.sort_unstable();
        options.dedup();
        // `\/` is a slash of the pattern, which `query.format` writes so; every other escape stays as it is written.
        let mut pattern: Vec<u16> = Vec::with_capacity(pattern_units.len());
        let mut index = 0;
        while let Some(&each) = pattern_units.get(index) {
            if each == unit(b'\\')
                && let Some(&next) = pattern_units.get(index + 1)
            {
                if next == unit(b'/') {
                    pattern.push(next);
                } else {
                    pattern.extend([each, next]);
                }
                index += 2;
            } else {
                pattern.push(each);
                index += 1;
            }
        }
        let options: String = options.into_iter().collect();
        Ok(json!({ "$regularExpression": { "pattern": String::from_utf16_lossy(&pattern), "options": options } }))
    }

    fn word(&mut self) -> Result<Json, Problem> {
        let start = self.position;
        let Some(word) = self.word_at(start) else {
            return Err(self.unexpected());
        };
        let constant = match word.as_str() {
            "true" => Some(Json::Bool(true)),
            "false" => Some(Json::Bool(false)),
            "null" => Some(Json::Null),
            "undefined" => Some(json!({ "$undefined": true })),
            "Infinity" => Some(json!({ "$numberDouble": "Infinity" })),
            "NaN" => Some(json!({ "$numberDouble": "NaN" })),
            _ => None,
        };
        if let Some(constant) = constant {
            self.position += word.len();
            return Ok(constant);
        }
        self.helper(start, word)
    }

    fn helper(&mut self, start: usize, word: String) -> Result<Json, Problem> {
        let mut name = word;
        self.position += name.len();
        let after_new = name == "new";
        if after_new {
            self.skip_space()?;
            name = self.word_at(self.position).unwrap_or_default();
            self.position += name.len();
        }
        self.skip_space()?;
        if !is_helper(&name, after_new) || !self.peek_is(b'(') {
            self.position = start;
            return Err(self.unexpected());
        }
        let args = self.list(b'(', b')')?;
        helper_value(&name, &args, self.makers).map_err(|HelperProblem(message)| Problem { message, at: start })
    }
}

/// The line and the column, from 1, of a place (in UTF-16 units) in a text.
fn place_of(source: &[u16], position: usize) -> (usize, usize) {
    let before = &source[..position.min(source.len())];
    let line = before.iter().filter(|each| **each == unit(b'\n')).count() + 1;
    let column = before.iter().rev().take_while(|each| **each != unit(b'\n')).count() + 1;
    (line, column)
}

/// The value of a text, or why it is not one: the card's `parsedValue` of `query.parse`.
pub fn parsed_value(text: &str, now: Option<f64>, new_id: Option<NewId<'_>>) -> ParsedValue {
    value_of(text, &mut Makers { now, new_id, on_plain_number: None })
}

/// The value of a text read with the makers given, or why it is not one.
pub fn value_of(text: &str, makers: &mut Makers<'_>) -> ParsedValue {
    let mut reader = Reader { source: text.encode_utf16().collect(), position: 0, makers };
    match reader.document() {
        Ok(value) => Ok(value),
        Err(Problem { message, at }) => {
            let (line, column) = place_of(&reader.source, at);
            let message = if message.starts_with("JSON5:") { format!("{message} at {line}:{column}") } else { message };
            Err(ParseError { message, line, column })
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn read(text: &str) -> ParsedValue {
        value_of(text, &mut no_makers())
    }

    #[test]
    fn reads_json5_numbers_strings_and_keys() {
        assert_eq!(
            read("{ a: 1, 'b': 2.5, \"c\": -0x1F, d: .5, e: 5000000000, f: Infinity, }").unwrap(),
            json!({
                "a": { "$numberInt": "1" },
                "b": { "$numberDouble": "2.5" },
                "c": { "$numberInt": "-31" },
                "d": { "$numberDouble": "0.5" },
                "e": { "$numberLong": "5000000000" },
                "f": { "$numberDouble": "Infinity" },
            })
        );
    }

    #[test]
    fn says_where_the_text_stops_being_a_value() {
        let error = read("{ a: 1 ").unwrap_err();
        assert_eq!(error.message, "JSON5: invalid end of input at 1:8");
        let error = read("{\n  a: @ }").unwrap_err();
        assert_eq!((error.message.as_str(), error.line, error.column), ("JSON5: invalid character '@' at 2:6", 2, 6));
    }

    #[test]
    fn lists_the_array_indexes_of_an_object_first() {
        let value = read("{ b: 1, \"2\": 2, \"1\": 3 }").unwrap();
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["1", "2", "b"]);
    }

    /// The texts of `scripts/fixtures/aggregate.ts`, read and written by TypeScript.
    const VALUES: &str = include_str!("../../../tests/fixtures/aggregate/mongosh-values.json");

    #[test]
    fn reads_and_writes_the_texts_as_typescript_does() {
        use crate::aggregate::mongosh::format::{Layout, formatted_value};
        let cases: Vec<Json> = serde_json::from_str(VALUES).unwrap();
        for case in cases {
            let text = case["text"].as_str().unwrap();
            let new_id: NewId<'_> = Box::new(|| "65f1c0de65f1c0de65f1c0de".to_owned());
            let parsed = parsed_value(text, Some(1_794_992_400_000.0), Some(new_id));
            assert_eq!(parsed_value_json(&parsed), case["parsed"], "{text}");
            if let Ok(value) = parsed {
                assert_eq!(formatted_value(&value, Layout::OneLine), case["oneLine"].as_str().unwrap(), "{text}");
                assert_eq!(formatted_value(&value, Layout::Filter), case["filter"].as_str().unwrap(), "{text}");
                let pretty = Layout::Pretty { width: 76, level: None };
                assert_eq!(formatted_value(&value, pretty), case["pretty"].as_str().unwrap(), "{text}");
            }
        }
    }
}
