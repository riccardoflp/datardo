//! Ported from `src/features/query/mongosh/reader.ts`
//! Reads one value of mongosh syntax with a recursive descent: objects, arrays, strings, numbers, regular expressions,
//! the words `true`, `false`, `null`, `undefined`, `Infinity`, `NaN`, and the helpers of `helpers.rs`. Extended JSON is
//! read too, since it is JSON, and its relaxed forms are made canonical. Nothing is evaluated (R9.1).

use crate::query::mongosh::ejson::{
    JsonObject, date_value, double, js_date_parse, js_ordered, js_string_to_number, json_object, number_of,
    object_field,
};
use crate::query::mongosh::helpers::{call_helper, is_helper, uuid_value};
use crate::query::mongosh::scanner::{
    Cursor, Scanned, fail, fail_at, is, is_word_start, number_value, peek, read_number_text, read_regex, read_string,
    read_word, skip_space, unexpected_here,
};
use crate::query::text;
use datardo_shared::json::{Json, js_number};
use datardo_shared::text_units::js_number_text;

/// How deep arrays and objects may nest (Datardo's choice, R14.4).
pub const DEEPEST_NESTING: usize = 200;

fn starts_number(unit: Option<u16>) -> bool {
    unit.is_some_and(|unit| u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_digit() || b"+-.".contains(&byte)))
}

/// Reads the value that starts at the reader's place, after spaces and comments.
///
/// # Errors
/// A text that cannot be read, at its first character that cannot.
pub fn read_value(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    skip_space(cursor)?;
    let character = peek(cursor, 0);
    if character.is_none() {
        return fail(cursor, text::parse::ENDS_EARLY);
    }
    if is(character, '{') {
        return nested(cursor, read_object);
    }
    if is(character, '[') {
        return nested(cursor, read_array);
    }
    if is(character, '"') || is(character, '\'') {
        return read_string(cursor).map(Json::String);
    }
    if is(character, '/') {
        return read_regex(cursor);
    }
    if starts_number(character) {
        return Ok(number_value(&read_number_text(cursor)?));
    }
    if is_word_start(character) {
        return read_word_value(cursor);
    }
    fail(cursor, unexpected_here(cursor))
}

fn nested(cursor: &mut Cursor<'_>, read: fn(&mut Cursor<'_>) -> Scanned<Json>) -> Scanned<Json> {
    if cursor.depth >= DEEPEST_NESTING {
        return fail(cursor, text::parse::TOO_DEEP);
    }
    cursor.depth += 1;
    let value = read(cursor)?;
    cursor.depth -= 1;
    Ok(value)
}

/// Expects one character after spaces and comments: a `,`, a closing bracket.
fn expect(cursor: &mut Cursor<'_>, characters: &str) -> Scanned<char> {
    skip_space(cursor)?;
    let character = peek(cursor, 0);
    let Some(found) = characters.chars().find(|each| is(character, *each)) else {
        let message = if character.is_none() { text::parse::ENDS_EARLY.to_owned() } else { unexpected_here(cursor) };
        return fail(cursor, message);
    };
    cursor.at += 1;
    Ok(found)
}

fn read_array(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    cursor.at += 1;
    let mut items = Vec::new();
    loop {
        skip_space(cursor)?;
        if is(peek(cursor, 0), ']') {
            cursor.at += 1;
            return Ok(Json::Array(items));
        }
        items.push(read_value(cursor)?);
        if expect(cursor, ",]")? == ']' {
            return Ok(Json::Array(items));
        }
    }
}

fn read_key(cursor: &mut Cursor<'_>) -> Scanned<String> {
    let character = peek(cursor, 0);
    if is(character, '"') || is(character, '\'') {
        return read_string(cursor);
    }
    if is_word_start(character) {
        return Ok(read_word(cursor));
    }
    let message = if character.is_none() { text::parse::ENDS_EARLY.to_owned() } else { unexpected_here(cursor) };
    fail(cursor, message)
}

fn read_object(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    cursor.at += 1;
    let mut entries = JsonObject::new();
    loop {
        skip_space(cursor)?;
        if is(peek(cursor, 0), '}') {
            cursor.at += 1;
            break;
        }
        let key = read_key(cursor)?;
        expect(cursor, ":")?;
        let value = read_value(cursor)?;
        entries.insert(key, value);
        if expect(cursor, ",}")? == '}' {
            break;
        }
    }
    Ok(Json::Object(canonical(js_ordered(entries))))
}

fn read_word_value(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    let start = cursor.at;
    let word = read_word(cursor);
    match word.as_str() {
        "true" => Ok(Json::Bool(true)),
        "false" => Ok(Json::Bool(false)),
        "null" => Ok(Json::Null),
        "undefined" => {
            let mut object = JsonObject::new();
            object.insert("$undefined".to_owned(), Json::Bool(true));
            Ok(Json::Object(object))
        }
        "Infinity" | "NaN" => Ok(Json::Object(double(js_string_to_number(&word)))),
        "new" => read_new(cursor),
        _ => {
            if !is_helper(&word) {
                return fail_at(text::parse::unknown_name(&word), start);
            }
            call_helper(cursor, &word, start, read_value)
        }
    }
}

/// `new Date(…)` and `new ObjectId(…)`: the only words `new` may come before.
fn read_new(cursor: &mut Cursor<'_>) -> Scanned<Json> {
    skip_space(cursor)?;
    let start = cursor.at;
    let word = read_word(cursor);
    if word != "Date" && word != "ObjectId" {
        let message =
            if word.is_empty() { unexpected_here(cursor) } else { text::parse::unknown_name(&format!("new {word}")) };
        return fail_at(message, start);
    }
    call_helper(cursor, &word, start, read_value)
}

/// A whole number of a field of Extended JSON, which canonical Extended JSON writes as a plain number.
fn plain_number(value: Option<&Json>) -> Json {
    match number_of(value) {
        Some(number) => js_number(number),
        None => value.cloned().unwrap_or(Json::Null),
    }
}

/// The relaxed forms of Extended JSON made canonical; any other object as it is.
fn canonical(value: JsonObject) -> JsonObject {
    if value.len() != 1 {
        return value;
    }
    let Some((key, inner)) = value.iter().next() else {
        return value;
    };
    match key.as_str() {
        "$date" => canonical_date(&value, inner),
        "$uuid" => match inner {
            Json::String(text) => uuid_value(text).unwrap_or(value),
            _ => value,
        },
        "$timestamp" => match json_object(Some(inner)) {
            Some(fields) => {
                let mut parts = JsonObject::new();
                parts.insert("t".to_owned(), plain_number(fields.get("t")));
                parts.insert("i".to_owned(), plain_number(fields.get("i")));
                let mut object = JsonObject::new();
                object.insert("$timestamp".to_owned(), Json::Object(parts));
                object
            }
            None => value,
        },
        "$minKey" | "$maxKey" => {
            let mut object = JsonObject::new();
            object.insert(key.clone(), plain_number(Some(inner)));
            object
        }
        _ => value,
    }
}

fn canonical_date(value: &JsonObject, inner: &Json) -> JsonObject {
    if let Json::String(text) = inner {
        let time = js_date_parse(text);
        return if time.is_nan() { value.clone() } else { date_value(&js_number_text(time)) };
    }
    match number_of(Some(inner)) {
        Some(number) if object_field(Some(inner), "$numberLong").is_none() => {
            date_value(&js_number_text(number.trunc()))
        }
        _ => value.clone(),
    }
}
