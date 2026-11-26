//! Ported from `src/features/document/keep-numeric-types.ts`
//! Feature: document.keep-numeric-types. A number typed as plain text (`5`, `6.5`, `5000000000`) cannot say whether it
//! is an `Int32`, a `Double` or a `Long`: it keeps the type the value had in the database, unless the user wrote
//! another type explicitly (`NumberInt(5)`, `NumberLong(8)`, `NumberDecimal("1.10")`). The text is read by the mongosh
//! reader of `query.parse` (for now the one of the pipeline editor, `crate::aggregate::mongosh`), which says which
//! numbers were written as digits alone.
//!
//! The TypeScript knows those numbers by the identity of their objects in the value read, which a Rust value does not
//! have: here they are known by their place in it, the path of field names and positions that leads to them. The
//! reader tells each one in the order it reads them; the places are found by following the text with the same rules
//! as the reader (objects, lists, strings, regular expressions, helpers, the wrappers of Extended JSON written by
//! hand), and are used only when that walk finds the very numbers the reader told, in the same order.

use super::write::values::is_document_value;
use crate::aggregate::mongosh::format::is_typed_value;
use crate::aggregate::mongosh::helpers::{Makers, double_text, no_makers};
use crate::aggregate::mongosh::parse::value_of;
use crate::js_like::{js_entries, number_of_text};
use crate::monitor::parts::ejson::{js_date_parse, js_string_to_number};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::is_js_space;
use serde_json::json;
use std::collections::BTreeMap;

/// A step of the path from the top of a value to one inside it: a field of a document, or an element of a list.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum PathStep {
    /// A field, by its name.
    Field(String),
    /// An element, by its position from 0.
    Item(usize),
}

/// The numbers written as digits alone, by their place in the value read, with their digits.
pub type PlainNumbers = BTreeMap<Vec<PathStep>, String>;

/// A value read from the user's text, with the numbers that were written as digits alone.
#[derive(Clone, PartialEq, Debug)]
pub struct EditedValue {
    /// The value.
    pub value: Json,
    /// The numbers written as digits alone, by their place in `value`, with their digits.
    pub plain: PlainNumbers,
}

/// The value of a text the user typed, or the reader's message when it is not one.
pub type ReadEdit = Result<EditedValue, String>;

/// Reads the text of an edit as `query.parse` reads it, noting which numbers were written as digits alone.
///
/// # Errors
/// The reader's message, when the text is not a value.
pub fn edited_value_of(source: &str, makers: Makers<'_>) -> ReadEdit {
    let mut told: Vec<String> = Vec::new();
    let read = {
        let mut reading = Makers {
            now: makers.now,
            new_id: makers.new_id,
            on_plain_number: Some(Box::new(|_value: &Json, digits: &str| told.push(digits.to_owned()))),
        };
        value_of(source, &mut reading)
    };
    let value = read.map_err(|error| error.message)?;
    Ok(EditedValue { value, plain: plain_numbers(source, &told) })
}

/// A value that the user typed and that has no number to restore: Extended JSON written by Datardo, for instance.
#[must_use]
pub fn edited_of(value: Json) -> EditedValue {
    EditedValue { value, plain: PlainNumbers::new() }
}

/// The places of the numbers written as digits alone in the value of `source`, which the reader told in `told`; none
/// when the walk of the text does not find the same numbers.
fn plain_numbers(source: &str, told: &[String]) -> PlainNumbers {
    let units: Vec<u16> = source.encode_utf16().collect();
    let mut walk = Walk { source: &units, at: 0, digits: Vec::new() };
    match walk.document() {
        Some(found) if walk.digits == told => found.into_iter().collect(),
        _ => PlainNumbers::new(),
    }
}

/// The numbers written as digits alone inside a value, by their place from the top of that value.
type Found = Vec<(Vec<PathStep>, String)>;

/// A value the walk went over: where its numbers are, where it is in the text, and whether it is a string.
struct Walked {
    plain: Found,
    start: usize,
    end: usize,
    string: bool,
}

fn prefixed(step: &PathStep, found: Found) -> Found {
    found
        .into_iter()
        .map(|(mut path, digits)| {
            path.insert(0, step.clone());
            (path, digits)
        })
        .collect()
}

fn unit(character: u8) -> u16 {
    u16::from(character)
}

fn is_digit(each: u16) -> bool {
    (unit(b'0')..=unit(b'9')).contains(&each)
}

fn is_hex_digit(each: u16) -> bool {
    u8::try_from(each).is_ok_and(|byte| byte.is_ascii_hexdigit())
}

fn is_ascii_letter(each: u16) -> bool {
    u8::try_from(each).is_ok_and(|byte| byte.is_ascii_alphabetic())
}

fn is_word_unit(each: u16) -> bool {
    u8::try_from(each).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$')
}

fn is_word_start(each: u16) -> bool {
    is_ascii_letter(each) || each == unit(b'_') || each == unit(b'$')
}

fn is_line_terminator(each: u16) -> bool {
    matches!(each, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn is_space_unit(each: u16) -> bool {
    char::from_u32(u32::from(each)).is_some_and(is_js_space)
}

/// `Number(value)` of a value written by hand, as the reader reads the inside of `{ $date: … }`.
fn plain_number(value: &Json) -> Option<f64> {
    match value {
        Json::Number(number) => number.as_f64(),
        Json::Object(object) => ["$numberInt", "$numberDouble"]
            .iter()
            .find_map(|key| object.get(*key).filter(|each| !each.is_null()))
            .and_then(Json::as_str)
            .map(js_string_to_number),
        _ => None,
    }
}

/// The walk of a text with the rules of the reader of `query.parse`, which finds where each number written as digits
/// alone ends up in the value read: in a document or a list it stays; in the arguments of a helper, or in a wrapper of
/// Extended JSON that becomes another value, it is gone (but the `_id` of `DBRef(…)`, which the reference keeps).
struct Walk<'s> {
    source: &'s [u16],
    at: usize,
    /// Every number written as digits alone, in the order of the text, as the reader tells them.
    digits: Vec<String>,
}

impl Walk<'_> {
    fn peek(&self) -> Option<u16> {
        self.source.get(self.at).copied()
    }

    fn peek_is(&self, character: u8) -> bool {
        self.peek() == Some(unit(character))
    }

    fn text(&self, start: usize, end: usize) -> String {
        String::from_utf16_lossy(self.source.get(start..end).unwrap_or_default())
    }

    fn document(&mut self) -> Option<Found> {
        let value = self.value()?;
        self.skip_space()?;
        (self.at >= self.source.len()).then_some(value.plain)
    }

    fn skip_space(&mut self) -> Option<()> {
        loop {
            let Some(first) = self.peek() else { return Some(()) };
            let second = self.source.get(self.at + 1).copied();
            if is_space_unit(first) {
                self.at += 1;
            } else if first == unit(b'/') && second == Some(unit(b'/')) {
                self.at = self.source[self.at..]
                    .iter()
                    .position(|each| *each == unit(b'\n'))
                    .map_or(self.source.len(), |index| self.at + index);
            } else if first == unit(b'/') && second == Some(unit(b'*')) {
                let from = self.at + 2;
                let end = self.source.get(from..)?.windows(2).position(|window| window == [unit(b'*'), unit(b'/')])?;
                self.at = from + end + 2;
            } else {
                return Some(());
            }
        }
    }

    fn expect(&mut self, character: u8) -> Option<()> {
        self.skip_space()?;
        if !self.peek_is(character) {
            return None;
        }
        self.at += 1;
        Some(())
    }

    fn value(&mut self) -> Option<Walked> {
        self.skip_space()?;
        let start = self.at;
        let character = self.peek()?;
        let mut string = false;
        let plain = if character == unit(b'{') {
            self.object()?
        } else if character == unit(b'[') {
            let items = self.list(b'[', b']')?;
            items
                .into_iter()
                .enumerate()
                .flat_map(|(index, item)| prefixed(&PathStep::Item(index), item.plain))
                .collect()
        } else if character == unit(b'"') || character == unit(b'\'') {
            self.string()?;
            string = true;
            Vec::new()
        } else if character == unit(b'/') {
            self.regex()?;
            Vec::new()
        } else if character == unit(b'-') || character == unit(b'+') || character == unit(b'.') || is_digit(character) {
            vec![(Vec::new(), self.number()?)]
        } else {
            self.word()?
        };
        Some(Walked { plain, start, end: self.at, string })
    }

    fn object(&mut self) -> Option<Found> {
        self.at += 1;
        let mut entries: Vec<(String, Walked)> = Vec::new();
        self.skip_space()?;
        while !self.peek_is(b'}') {
            let key = self.key()?;
            self.expect(b':')?;
            let value = self.value()?;
            // A later entry of a key replaces its value where the key first was.
            match entries.iter_mut().find(|(each, _)| *each == key) {
                Some(entry) => entry.1 = value,
                None => entries.push((key, value)),
            }
            self.skip_space()?;
            if !self.peek_is(b',') {
                break;
            }
            self.at += 1;
            self.skip_space()?;
        }
        self.expect(b'}')?;
        if let [(key, inner)] = entries.as_slice() {
            let replaced = match key.as_str() {
                "$timestamp" | "$minKey" | "$maxKey" => true,
                "$uuid" => inner.string,
                "$date" => self.is_date(inner),
                _ => false,
            };
            if replaced {
                return Some(Vec::new());
            }
        }
        Some(entries.into_iter().flat_map(|(key, value)| prefixed(&PathStep::Field(key), value.plain)).collect())
    }

    /// Whether `{ $date: inner }` becomes a date, as the reader decides it from the value of `inner`.
    fn is_date(&self, inner: &Walked) -> bool {
        let mut makers = Makers {
            now: Some(0.0),
            new_id: Some(Box::new(|| "000000000000000000000000".to_owned())),
            on_plain_number: None,
        };
        let time = match value_of(&self.text(inner.start, inner.end), &mut makers) {
            Ok(Json::String(text)) => Some(js_date_parse(&text).unwrap_or(f64::NAN)),
            Ok(other) => plain_number(&other),
            Err(_) => None,
        };
        time.is_some_and(|time| !time.is_nan())
    }

    fn word_at(&self, from: usize) -> Option<String> {
        let first = *self.source.get(from)?;
        if !is_word_start(first) {
            return None;
        }
        let length = self.source[from..].iter().take_while(|each| is_word_unit(**each)).count();
        Some(self.text(from, from + length))
    }

    fn key(&mut self) -> Option<String> {
        if self.peek_is(b'"') || self.peek_is(b'\'') {
            let start = self.at;
            self.string()?;
            return match value_of(&self.text(start, self.at), &mut no_makers()) {
                Ok(Json::String(key)) => Some(key),
                _ => None,
            };
        }
        let word = self.word_at(self.at)?;
        self.at += word.len();
        Some(word)
    }

    fn list(&mut self, open: u8, close: u8) -> Option<Vec<Walked>> {
        self.expect(open)?;
        let mut items = Vec::new();
        self.skip_space()?;
        while !self.peek_is(close) {
            items.push(self.value()?);
            self.skip_space()?;
            if !self.peek_is(b',') {
                break;
            }
            self.at += 1;
            self.skip_space()?;
        }
        self.expect(close)?;
        Some(items)
    }

    fn string(&mut self) -> Option<()> {
        let quote = self.peek();
        self.at += 1;
        loop {
            let character = self.peek()?;
            if Some(character) == quote {
                break;
            }
            if character == unit(b'\n') || character == unit(b'\r') {
                return None;
            }
            if character == unit(b'\\') {
                self.at += 1;
                let escaped = self.peek()?;
                if escaped == unit(b'u') {
                    self.at += 4;
                } else if escaped == unit(b'x') {
                    self.at += 2;
                }
            }
            self.at += 1;
        }
        self.at += 1;
        Some(())
    }

    fn number(&mut self) -> Option<String> {
        let end = self.number_end()?;
        let digits = self.text(self.at, end);
        self.at = end;
        self.digits.push(digits.clone());
        Some(digits)
    }

    /// The end of `[-+]?(0[xX][0-9a-fA-F]+|Infinity|NaN|(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?)` at the place.
    fn number_end(&self) -> Option<usize> {
        let source = self.source;
        let mut at = self.at;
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

    /// The end of a regular expression `/…/flags` at the place.
    fn regex(&mut self) -> Option<()> {
        let source = self.source;
        let escape_at = |at: usize| {
            source.get(at) == Some(&unit(b'\\')) && source.get(at + 1).is_some_and(|each| !is_line_terminator(*each))
        };
        let mut at = self.at + 1;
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
        self.at = at + 1 + options;
        Some(())
    }

    fn word(&mut self) -> Option<Found> {
        let mut name = self.word_at(self.at)?;
        self.at += name.len();
        if matches!(name.as_str(), "true" | "false" | "null" | "undefined" | "Infinity" | "NaN") {
            return Some(Vec::new());
        }
        if name == "new" {
            self.skip_space()?;
            name = self.word_at(self.at).unwrap_or_default();
            self.at += name.len();
        }
        self.skip_space()?;
        if !self.peek_is(b'(') {
            return None;
        }
        let args = self.list(b'(', b')')?;
        // `DBRef(collection, id)` keeps its `id` as the reference's `$id`; every other helper makes a new value.
        if name == "DBRef" {
            return Some(
                args.into_iter()
                    .nth(1)
                    .map(|id| prefixed(&PathStep::Field("$id".to_owned()), id.plain))
                    .unwrap_or_default(),
            );
        }
        Some(Vec::new())
    }
}

/// The numeric types a number written as digits alone may take from the value stored at its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NumericKind {
    Int,
    Double,
    Long,
}

const NUMERIC_KINDS: [(NumericKind, &str); 3] =
    [(NumericKind::Int, "$numberInt"), (NumericKind::Double, "$numberDouble"), (NumericKind::Long, "$numberLong")];

/// The kind and the text of an `Int32`, a `Double` or a `Long`; `None` for any other value.
fn numeric_of(value: Option<&Json>) -> Option<(NumericKind, &str)> {
    let record = value?.as_object()?;
    if record.len() != 1 {
        return None;
    }
    NUMERIC_KINDS.iter().find_map(|(kind, key)| record.get(*key).and_then(Json::as_str).map(|text| (*kind, text)))
}

const LONG_LEAST: i128 = -(1 << 63);
const LONG_MOST: i128 = (1 << 63) - 1;

/// The whole number the digits write, exactly; `None` for a number with decimals or one that is not whole (and for one
/// beyond 128 bits, which no stored value equals and no `Long` holds, as the TypeScript's exact numbers decide too).
fn whole_of(digits: &str) -> Option<i128> {
    let negative = digits.starts_with('-');
    let unsigned = digits.strip_prefix(['-', '+']).unwrap_or(digits);
    let hex = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
        .filter(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let decimal = !unsigned.is_empty() && unsigned.bytes().all(|byte| byte.is_ascii_digit());
    if hex.is_some() || decimal {
        let magnitude = match hex {
            Some(hex) => i128::from_str_radix(hex, 16).ok()?,
            None => unsigned.parse::<i128>().ok()?,
        };
        return Some(if negative { -magnitude } else { magnitude });
    }
    let number = number_of_text(digits);
    #[allow(clippy::cast_possible_truncation)]
    (number.is_finite() && number.trunc() == number && number.abs() < 1.0e38).then_some(number as i128)
}

/// `Object.is` of two numbers: `NaN` is itself, `0` is not `-0`.
fn same_number(first: f64, second: f64) -> bool {
    (first.is_nan() && second.is_nan()) || (first == second && first.is_sign_negative() == second.is_sign_negative())
}

/// Whether the digits typed read as the number stored: `5` and `Int32(5)`, `5` and `Double(5)`, `0.10` and `0.1`.
fn reads_the_same(digits: &str, kind: NumericKind, text: &str) -> bool {
    if kind == NumericKind::Double {
        return same_number(number_of_text(digits), number_of_text(text));
    }
    whole_of(digits).is_some_and(|whole| text.parse::<i128>().is_ok_and(|stored| stored == whole))
}

/// A number written as digits alone, against the value stored at its place (rule 2).
fn kept_number(value: &Json, digits: &str, prev: Option<&Json>) -> Json {
    let (Some((kind, text)), Some(prev)) = (numeric_of(prev), prev) else {
        return value.clone();
    };
    if reads_the_same(digits, kind, text) {
        return prev.clone();
    }
    if kind == NumericKind::Double {
        return json!({ "$numberDouble": double_text(number_of_text(digits)) });
    }
    match whole_of(digits) {
        Some(whole) if kind == NumericKind::Long && (LONG_LEAST..=LONG_MOST).contains(&whole) => {
            json!({ "$numberLong": whole.to_string() })
        }
        _ => value.clone(),
    }
}

fn kept(value: &Json, prev: Option<&Json>, plain: &PlainNumbers, path: &mut Vec<PathStep>) -> Json {
    if let Json::Array(items) = value {
        let before = prev.and_then(Json::as_array);
        let items = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                path.push(PathStep::Item(index));
                let item = kept(item, before.and_then(|before| before.get(index)), plain, path);
                path.pop();
                item
            })
            .collect();
        return Json::Array(items);
    }
    let Json::Object(record) = value else {
        return value.clone();
    };
    if let Some(digits) = plain.get(path.as_slice()) {
        return kept_number(value, digits, prev);
    }
    if is_typed_value(value) {
        return value.clone();
    }
    let before = prev.filter(|prev| is_document_value(prev)).and_then(Json::as_object);
    let fields: JsonObject = js_entries(record)
        .into_iter()
        .map(|(key, item)| {
            path.push(PathStep::Field(key.clone()));
            let item = kept(item, before.and_then(|before| before.get(key)), plain, path);
            path.pop();
            (key.clone(), item)
        })
        .collect();
    Json::Object(fields)
}

/// Feature: document.keep-numeric-types. The value to write: `next` as the user typed it, with each number written as
/// digits alone given the type of the value at the same place of `prev` (the value as stored, or `None`), by the rules
/// of the card.
#[must_use]
pub fn with_kept_types(next: &EditedValue, prev: Option<&Json>) -> Json {
    kept(&next.value, prev, &next.plain, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::mongosh::format::{Layout, formatted_value};
    use crate::document::testing::{double, int, long, makers, object_id};

    /// The value to write when `typed` is typed where `prev` is stored.
    fn kept(prev: Option<Json>, typed: &str) -> Json {
        match edited_value_of(typed, makers()) {
            Ok(edited) => with_kept_types(&edited, prev.as_ref()),
            Err(message) => Json::String(format!("not read: {message}")),
        }
    }

    /// A document of every BSON type, as canonical Extended JSON.
    fn every_type() -> Json {
        json!({
            "_id": object_id("65f1c0de9a7b4e00012f3a2c"),
            "int": int(42),
            "whole": double("5.0"),
            "fraction": double("0.1"),
            "negative": double("-2.5"),
            "long": long("9007199254740993"),
            "smallLong": long("7"),
            "decimal": { "$numberDecimal": "1.10" },
            "text": "line one\nline \"two\"",
            "yes": true,
            "nothing": null,
            "date": { "$date": { "$numberLong": "1710496800000" } },
            "pattern": { "$regularExpression": { "pattern": "^a/b", "options": "i" } },
            "bytes": { "$binary": { "base64": "aGVsbG8=", "subType": "00" } },
            "uuid": { "$binary": { "base64": "D4+tW9nLRp+hZXCGdyiVDg==", "subType": "04" } },
            "stamp": { "$timestamp": { "t": 1_700_000_000, "i": 1 } },
            "least": { "$minKey": 1 },
            "most": { "$maxKey": 1 },
            "code": { "$code": "function () { return 1 }" },
            "symbol": { "$symbol": "x" },
            "gone": { "$undefined": true },
            "items": [{ "qty": int(1) }, { "qty": long("2") }, double("3.0")],
            "address": { "city": "Rome", "zip": int(100), "geo": { "lat": double("41.9"), "lng": double("12.5") } },
        })
    }

    mod document_keep_numeric_types {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_result() {
            let rows: [(Json, &str, Json); 10] = [
                (double("5.5"), "6", double("6.0")),
                (long("5"), "7", long("7")),
                (int(1), "1.5", double("1.5")),
                (int(1), "NumberLong(2)", long("2")),
                (int(1), "5000000000", long("5000000000")),
                (double("5.5"), "5000000000", double("5000000000.0")),
                (double("5.5"), "NumberInt(5)", int(5)),
                (long("5"), "7.5", double("7.5")),
                (json!("5"), "5", int(5)),
                (
                    json!({ "a": double("1.0"), "b": [long("2")] }),
                    "{ a: 2, b: [3], c: 4 }",
                    json!({ "a": double("2.0"), "b": [long("3")], "c": int(4) }),
                ),
            ];
            for (prev, typed, result) in rows {
                assert_eq!(kept(Some(prev.clone()), typed), result, "{prev} and {typed}");
            }
        }

        #[test]
        fn keeps_the_exact_bson_value_of_a_value_that_is_not_changed_whatever_its_type() {
            let text = formatted_value(&every_type(), Layout::Pretty { width: 76, level: None });
            assert_eq!(kept(Some(every_type()), &text), every_type());
        }

        #[test]
        fn keeps_a_number_typed_as_it_reads_in_the_database_5_in_double_5_stays_that_double() {
            assert_eq!(kept(Some(double("5.0")), "5"), double("5.0"));
            assert_eq!(kept(Some(long("9007199254740993")), "9007199254740993"), long("9007199254740993"));
        }

        #[test]
        fn gives_double_5000000000_not_a_long_for_5000000000_typed_in_a_double_field() {
            assert_eq!(kept(Some(double("5.5")), "5000000000"), double("5000000000.0"));
        }

        #[test]
        fn gives_int32_5_for_numberint_5_typed_in_a_double_field() {
            assert_eq!(kept(Some(double("5.5")), "NumberInt(5)"), int(5));
        }

        #[test]
        fn makes_a_decimal128_edited_to_1_5_a_double_and_keeps_one_edited_to_numberdecimal_1_5() {
            assert_eq!(kept(Some(json!({ "$numberDecimal": "1.10" })), "1.5"), double("1.5"));
            assert_eq!(
                kept(Some(json!({ "$numberDecimal": "1.10" })), "NumberDecimal(\"1.5\")"),
                json!({ "$numberDecimal": "1.5" })
            );
        }

        #[test]
        fn reads_a_number_with_its_type_when_there_is_no_value_stored_at_its_place() {
            assert_eq!(
                kept(None, "{ a: 1, b: 1.5, c: 5000000000 }"),
                json!({ "a": int(1), "b": double("1.5"), "c": long("5000000000") })
            );
        }

        #[test]
        fn takes_extended_json_written_by_hand_as_explicit() {
            assert_eq!(kept(Some(double("5.5")), "{ \"$numberInt\": \"7\" }"), int(7));
        }

        // Not a test of the TypeScript: the places the walk finds where the TypeScript knew the numbers by identity.
        #[test]
        fn finds_the_numbers_written_as_digits_alone_where_they_end_up_in_the_value() {
            let read = edited_value_of(
                "{ a: 1, a: 2, b: [3, NumberInt(4)], 'c\\x64': { $timestamp: { t: 5, i: 6 } }, e: DBRef(\"x\", 7), f: { $date: 8 } } // 9",
                makers(),
            );
            let plain: Vec<(Vec<PathStep>, String)> =
                read.map(|read| read.plain.into_iter().collect()).unwrap_or_default();
            let field = |name: &str| PathStep::Field(name.to_owned());
            assert_eq!(
                plain,
                [
                    (vec![field("a")], "2".to_owned()),
                    (vec![field("b"), PathStep::Item(0)], "3".to_owned()),
                    (vec![field("e"), field("$id")], "7".to_owned()),
                ]
            );
        }
    }
}
