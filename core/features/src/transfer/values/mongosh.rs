//! Ported from `src/features/transfer/values/mongosh.ts`
//! A reader of values written in mongosh syntax, `{ when: ISODate("2024-01-01"), n: NumberLong(5), name: /^a/i }`, for
//! the files an import reads and the filter of a copy. It reads literals only and runs nothing (R14.4). It stands in
//! for `query.parse` until that card's reader is in the code; it gives values of relaxed Extended JSON, made canonical
//! by `super::canonical`.
//!
//! The text is read in UTF-16 code units, as JavaScript reads it, so that the positions of its errors are the same.

use super::canonical::{MOST_NESTING, double_text};
use datardo_shared::feature::Failure;
use datardo_shared::js::{is_js_space, js_number_text, json_to_number, string_to_number};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;

/// The text of a helper's argument: a string or a number as text, otherwise empty.
fn arg_text(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        _ => String::new(),
    }
}

/// The options of a regular expression that MongoDB knows, in the order canonical Extended JSON writes them.
const REGEX_OPTIONS: [char; 6] = ['i', 'l', 'm', 's', 'u', 'x'];

/// `Number(value).toString(16)` of a whole number; other numbers as JavaScript writes them in base 10 (`NaN`).
fn hex_text(value: f64) -> String {
    if !value.is_finite() || value.fract() != 0.0 {
        return js_number_text(value);
    }
    let magnitude = value.abs();
    let mut digits = Vec::new();
    let mut rest = magnitude;
    while rest >= 1.0 {
        let digit = rest % 16.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        digits.push(char::from_digit(digit as u32, 16).unwrap_or('0'));
        rest = ((rest - digit) / 16.0).trunc();
    }
    if digits.is_empty() {
        digits.push('0');
    }
    let text: String = digits.into_iter().rev().collect();
    if value < 0.0 { format!("-{text}") } else { text }
}

/// The value a helper of mongosh makes, by name, from its arguments; `None` for a name that is not a helper.
fn helper(name: &str, args: &[Json]) -> Option<Json> {
    let first = args.first();
    Some(match name {
        "ObjectId" => json!({ "$oid": arg_text(first) }),
        "ISODate" => json!({ "$date": arg_text(first) }),
        "Date" => match first {
            Some(Json::Number(number)) => {
                json!({ "$date": { "$numberLong": js_number_text(number.as_f64().unwrap_or(f64::NAN)) } })
            }
            _ => json!({ "$date": arg_text(first) }),
        },
        "NumberLong" | "Long" => json!({ "$numberLong": arg_text(first) }),
        "NumberInt" | "Int32" => json!({ "$numberInt": arg_text(first) }),
        "Double" => json!({ "$numberDouble": double_text(json_to_number(first)) }),
        "NumberDecimal" | "Decimal128" => json!({ "$numberDecimal": arg_text(first) }),
        "UUID" => json!({ "$uuid": arg_text(first) }),
        "BinData" => {
            let sub_type = hex_text(json_to_number(first));
            let padded = if sub_type.chars().count() < 2 { format!("{sub_type:0>2}") } else { sub_type };
            json!({ "$binary": { "base64": arg_text(args.get(1)), "subType": padded } })
        }
        "Timestamp" => match first {
            Some(t @ (Json::Object(_) | Json::Array(_))) => json!({ "$timestamp": t }),
            _ => {
                let i = args.get(1).map_or(0.0, |i| json_to_number(Some(i)));
                json!({ "$timestamp": { "t": js_number(json_to_number(first)), "i": js_number(i) } })
            }
        },
        "MinKey" => json!({ "$minKey": 1 }),
        "MaxKey" => json!({ "$maxKey": 1 }),
        _ => return None,
    })
}

/// The character of an escape: `\n`, `\t` and the others; any other character stands for itself.
fn escape_of(escaped: u16) -> Option<u16> {
    Some(match escaped {
        0x6E => 0x0A,
        0x72 => 0x0D,
        0x74 => 0x09,
        0x62 => 0x08,
        0x66 => 0x0C,
        0x76 => 0x0B,
        0x30 => 0x00,
        _ => return None,
    })
}

fn is_identifier_start(unit: Option<u16>) -> bool {
    unit.and_then(|unit| char::from_u32(u32::from(unit)))
        .is_some_and(|character| character.is_ascii_alphabetic() || character == '_' || character == '$')
}

fn is_identifier_part(unit: Option<u16>) -> bool {
    unit.and_then(|unit| char::from_u32(u32::from(unit)))
        .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_' || character == '$')
}

fn is_line_terminator(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x0D | 0x2028 | 0x2029)
}

/// The length of the number at the start of the units, as
/// `/^[-+]?(?:\d+\.?\d*(?:[eE][-+]?\d+)?|\.\d+(?:[eE][-+]?\d+)?|Infinity|NaN)/u` matches it.
fn number_length(units: &[u16]) -> Option<usize> {
    let digit = |at: usize| units.get(at).is_some_and(|unit| (0x30..=0x39).contains(unit));
    let is = |at: usize, character: char| units.get(at) == Some(&(character as u16));
    let digits_from = |mut at: usize| {
        while digit(at) {
            at += 1;
        }
        at
    };
    let exponent = |at: usize| {
        if is(at, 'e') || is(at, 'E') {
            let mut after = at + 1;
            if is(after, '-') || is(after, '+') {
                after += 1;
            }
            if digit(after) {
                return digits_from(after);
            }
        }
        at
    };
    let start = usize::from(is(0, '-') || is(0, '+'));
    if digit(start) {
        let mut at = digits_from(start);
        if is(at, '.') {
            at = digits_from(at + 1);
        }
        return Some(exponent(at));
    }
    if is(start, '.') && digit(start + 1) {
        return Some(exponent(digits_from(start + 1)));
    }
    let word = |text: &str| {
        let wanted: Vec<u16> = text.encode_utf16().collect();
        units.get(start..start + wanted.len()) == Some(wanted.as_slice())
    };
    if word("Infinity") {
        return Some(start + 8);
    }
    if word("NaN") {
        return Some(start + 3);
    }
    None
}

/// The length of a regular expression at the start of the units, its pattern and its flags, as
/// `/^\/((?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n[])+)\/([a-z]*)/u` matches it.
fn regex_length(units: &[u16]) -> Option<(usize, String, String)> {
    let at_unit = |at: usize| units.get(at).copied();
    let escape = |at: usize| at_unit(at) == Some(0x5C) && at_unit(at + 1).is_some_and(|next| !is_line_terminator(next));
    let mut at = 1;
    loop {
        match at_unit(at) {
            Some(0x5C) if escape(at) => at += 2,
            Some(0x5B) => {
                let mut inside = at + 1;
                let closed = loop {
                    match at_unit(inside) {
                        Some(0x5C) if escape(inside) => inside += 2,
                        Some(0x5D) => break true,
                        Some(unit) if unit != 0x5C && unit != 0x0A => inside += 1,
                        _ => break false,
                    }
                };
                if !closed {
                    break;
                }
                at = inside + 1;
            }
            Some(unit) if unit != 0x2F && unit != 0x5C && unit != 0x0A && unit != 0x5B => at += 1,
            _ => break,
        }
    }
    if at == 1 || at_unit(at) != Some(0x2F) {
        return None;
    }
    let pattern = String::from_utf16_lossy(&units[1..at]);
    let mut end = at + 1;
    while at_unit(end).is_some_and(|unit| (0x61..=0x7A).contains(&unit)) {
        end += 1;
    }
    let flags = String::from_utf16_lossy(&units[at + 1..end]);
    Some((end, pattern, flags))
}

struct Reader {
    units: Vec<u16>,
    index: usize,
}

impl Reader {
    fn read(&mut self) -> Result<Json, Failure> {
        let value = self.value(0)?;
        self.skip_space()?;
        if self.index < self.units.len() {
            let unit = String::from_utf16_lossy(&self.units[self.index..=self.index]);
            return Err(self.fail(&format!("Unexpected {unit}")));
        }
        Ok(value)
    }

    fn fail(&self, message: &str) -> Failure {
        Failure::new(format!("{message} at position {}", self.index + 1))
    }

    fn unit(&self, at: usize) -> Option<u16> {
        self.units.get(at).copied()
    }

    fn index_of(&self, needle: &[u16], from: usize) -> Option<usize> {
        (from..self.units.len()).find(|at| self.units[*at..].starts_with(needle))
    }

    fn starts_with_space(&self) -> bool {
        let rest = &self.units[self.index.min(self.units.len())..];
        char::decode_utf16(rest.iter().copied()).next().and_then(Result::ok).is_some_and(is_js_space)
    }

    fn skip_space(&mut self) -> Result<(), Failure> {
        loop {
            if self.starts_with_space() {
                self.index += 1;
            } else if self.unit(self.index) == Some(0x2F) && self.unit(self.index + 1) == Some(0x2F) {
                self.index = self.index_of(&[0x0A], self.index).unwrap_or(self.units.len());
            } else if self.unit(self.index) == Some(0x2F) && self.unit(self.index + 1) == Some(0x2A) {
                match self.index_of(&[0x2A, 0x2F], self.index + 2) {
                    Some(end) => self.index = end + 2,
                    None => return Err(self.fail("Unterminated comment")),
                }
            } else {
                return Ok(());
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, Failure> {
        if depth > MOST_NESTING {
            return Err(self.fail(&format!("Nested deeper than {MOST_NESTING} levels")));
        }
        self.skip_space()?;
        match self.unit(self.index) {
            Some(0x7B) => return self.object(depth),
            Some(0x5B) => return self.array(depth),
            Some(0x22 | 0x27) => return self.string().map(Json::String),
            Some(0x2F) => return self.regex(),
            _ => {}
        }
        if let Some(length) = number_length(&self.units[self.index..]) {
            let text = String::from_utf16_lossy(&self.units[self.index..self.index + length]);
            self.index += length;
            return Ok(number_of(&text));
        }
        self.word(depth)
    }

    fn expect(&mut self, character: u16) -> Result<(), Failure> {
        self.skip_space()?;
        if self.unit(self.index) != Some(character) {
            let wanted = String::from_utf16_lossy(&[character]);
            return Err(self.fail(&format!("Expected {wanted}")));
        }
        self.index += 1;
        Ok(())
    }

    /// Whether the next character is `character`, which is then passed.
    fn next(&mut self, character: u16) -> Result<bool, Failure> {
        self.skip_space()?;
        if self.unit(self.index) == Some(character) {
            self.index += 1;
            return Ok(true);
        }
        Ok(false)
    }

    /// Items up to `close`, separated by commas, a comma allowed after the last.
    fn items(&mut self, close: u16, mut item: impl FnMut(&mut Self) -> Result<(), Failure>) -> Result<(), Failure> {
        while !self.next(close)? {
            item(self)?;
            if !self.next(0x2C)? {
                return self.expect(close);
            }
        }
        Ok(())
    }

    fn object(&mut self, depth: usize) -> Result<Json, Failure> {
        self.index += 1;
        let mut object = JsonObject::new();
        self.items(0x7D, |reader| {
            reader.skip_space()?;
            let key = match reader.unit(reader.index) {
                Some(0x22 | 0x27) => reader.string()?,
                _ => reader.identifier()?,
            };
            reader.expect(0x3A)?;
            let value = reader.value(depth + 1)?;
            object.insert(key, value);
            Ok(())
        })?;
        Ok(Json::Object(datardo_shared::js::js_ordered(object)))
    }

    fn array(&mut self, depth: usize) -> Result<Json, Failure> {
        self.index += 1;
        let mut array = Vec::new();
        self.items(0x5D, |reader| {
            array.push(reader.value(depth + 1)?);
            Ok(())
        })?;
        Ok(Json::Array(array))
    }

    fn string(&mut self) -> Result<String, Failure> {
        let quote = self.unit(self.index);
        let mut index = self.index + 1;
        let mut text: Vec<u16> = Vec::new();
        while index < self.units.len() && self.unit(index) != quote {
            let unit = self.units[index];
            if unit != 0x5C {
                text.push(unit);
                index += 1;
                continue;
            }
            let escaped = self.unit(index + 1);
            let unicode = (escaped == Some(0x75))
                .then(|| self.units.get(index + 2..index + 6))
                .flatten()
                .filter(|digits| {
                    digits.iter().all(|digit| char::from_u32(u32::from(*digit)).is_some_and(|c| c.is_ascii_hexdigit()))
                })
                .map(String::from_utf16_lossy);
            match (unicode, escaped) {
                (Some(digits), _) => {
                    text.push(u16::from_str_radix(&digits, 16).unwrap_or(0));
                    index += 6;
                }
                (None, Some(escaped)) => {
                    text.push(escape_of(escaped).unwrap_or(escaped));
                    index += 2;
                }
                (None, None) => index += 2,
            }
        }
        if index >= self.units.len() {
            return Err(self.fail("Unterminated string"));
        }
        self.index = index + 1;
        Ok(String::from_utf16_lossy(&text))
    }

    fn regex(&mut self) -> Result<Json, Failure> {
        let Some((length, pattern, flags)) = regex_length(&self.units[self.index..]) else {
            return Err(self.fail("Invalid regular expression"));
        };
        self.index += length;
        let options: String = REGEX_OPTIONS.iter().filter(|option| flags.contains(**option)).collect();
        Ok(json!({ "$regularExpression": { "pattern": pattern, "options": options } }))
    }

    fn identifier(&mut self) -> Result<String, Failure> {
        self.skip_space()?;
        let start = self.index;
        if !is_identifier_start(self.unit(self.index)) {
            return Err(self.fail("Expected a name"));
        }
        while is_identifier_part(self.unit(self.index)) {
            self.index += 1;
        }
        Ok(String::from_utf16_lossy(&self.units[start..self.index]))
    }

    fn word(&mut self, depth: usize) -> Result<Json, Failure> {
        let name = self.identifier()?;
        match name.as_str() {
            "true" => return Ok(Json::Bool(true)),
            "false" => return Ok(Json::Bool(false)),
            "null" => return Ok(Json::Null),
            "undefined" => return Ok(json!({ "$undefined": true })),
            _ => {}
        }
        let call = if name == "new" { self.identifier()? } else { name };
        if helper(&call, &[]).is_none() {
            return Err(self.fail(&format!("Unknown name {call}")));
        }
        self.expect(0x28)?;
        let mut args = Vec::new();
        self.items(0x29, |reader| {
            args.push(reader.value(depth + 1)?);
            Ok(())
        })?;
        helper(&call, &args).ok_or_else(|| self.fail(&format!("Unknown name {call}")))
    }
}

/// A number read: as a plain number when it is finite, otherwise a `Double` of its text.
fn number_of(text: &str) -> Json {
    let value = string_to_number(text);
    if value.is_finite() {
        return js_number(value);
    }
    json!({ "$numberDouble": text.strip_prefix('+').unwrap_or(text) })
}

/// The value of mongosh text, as relaxed Extended JSON; an error that says where the text is wrong.
///
/// # Errors
/// What is wrong with the text, and where.
pub fn read_mongosh(text: &str) -> Result<Json, Failure> {
    Reader { units: text.encode_utf16().collect(), index: 0 }.read()
}
