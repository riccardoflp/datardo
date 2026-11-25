//! Ported from `src/features/query/mongosh/ejson.ts`
//! MongoDB values as canonical Extended JSON, the form they have in the window and in requests (architecture,
//! "Values"): which BSON type a value is, how each typed value is made, and how its parts are read back. `query.parse`
//! writes these values and `query.format` reads them. Meant to move to `src/shared/mongosh` when the areas are merged.
//!
//! With them, the few rules of JavaScript that the TypeScript leaned on and that decide the values and the texts:
//! `Number(text)`, `JSON.stringify` of a string, `new Date(text)` and `toISOString`, and the order of an object's keys.

use datardo_shared::json::{Json, js_number};
use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};
use serde::{Deserialize, Serialize};

/// A JSON object: a document, a sub-document, or the wrapper of a typed value (`{ $oid: "…" }`).
pub type JsonObject = datardo_shared::json::JsonObject;

/// The names MongoDB gives the BSON types (`$type`), as the table's tooltips and the builder write them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum BsonType {
    String,
    Int,
    Long,
    Double,
    Decimal,
    Bool,
    Null,
    ObjectId,
    Date,
    Timestamp,
    Regex,
    BinData,
    Array,
    Object,
    MinKey,
    MaxKey,
    Undefined,
    Symbol,
    Javascript,
    JavascriptWithScope,
    DbPointer,
}

impl BsonType {
    /// The name, as `$type` writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Int => "int",
            Self::Long => "long",
            Self::Double => "double",
            Self::Decimal => "decimal",
            Self::Bool => "bool",
            Self::Null => "null",
            Self::ObjectId => "objectId",
            Self::Date => "date",
            Self::Timestamp => "timestamp",
            Self::Regex => "regex",
            Self::BinData => "binData",
            Self::Array => "array",
            Self::Object => "object",
            Self::MinKey => "minKey",
            Self::MaxKey => "maxKey",
            Self::Undefined => "undefined",
            Self::Symbol => "symbol",
            Self::Javascript => "javascript",
            Self::JavascriptWithScope => "javascriptWithScope",
            Self::DbPointer => "dbPointer",
        }
    }
}

/// The object a value is, when it is a JSON object (not an array, not null).
#[must_use]
pub fn json_object(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// Whether a value is a JSON object (not an array, not null).
#[must_use]
pub fn is_json_object(value: Option<&Json>) -> bool {
    json_object(value).is_some()
}

fn is_text(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::String(_)))
}

/// The type a one-key wrapper stands for, when its key and the shape of its inner value say so.
fn single_wrapper_type(key: &str, inner: Option<&Json>) -> Option<BsonType> {
    let when = |condition: bool, kind: BsonType| condition.then_some(kind);
    match key {
        "$oid" => when(is_text(inner), BsonType::ObjectId),
        "$numberInt" => when(is_text(inner), BsonType::Int),
        "$numberLong" => when(is_text(inner), BsonType::Long),
        "$numberDouble" => when(is_text(inner), BsonType::Double),
        "$numberDecimal" => when(is_text(inner), BsonType::Decimal),
        "$date" => when(
            is_text(inner) || matches!(inner, Some(Json::Number(_))) || is_text(object_field(inner, "$numberLong")),
            BsonType::Date,
        ),
        "$binary" => {
            when(is_text(object_field(inner, "base64")) && is_text(object_field(inner, "subType")), BsonType::BinData)
        }
        "$uuid" => when(is_text(inner), BsonType::BinData),
        _ => other_wrapper_type(key, inner),
    }
}

fn other_wrapper_type(key: &str, inner: Option<&Json>) -> Option<BsonType> {
    let when = |condition: bool, kind: BsonType| condition.then_some(kind);
    let has = |name: &str| json_object(inner).is_some_and(|object| object.contains_key(name));
    match key {
        "$regularExpression" => when(is_text(object_field(inner, "pattern")), BsonType::Regex),
        "$timestamp" => when(has("t") && has("i"), BsonType::Timestamp),
        "$minKey" => when(is_one(inner), BsonType::MinKey),
        "$maxKey" => when(is_one(inner), BsonType::MaxKey),
        "$undefined" => when(inner == Some(&Json::Bool(true)), BsonType::Undefined),
        "$symbol" => when(is_text(inner), BsonType::Symbol),
        "$code" => when(is_text(inner), BsonType::Javascript),
        "$dbPointer" => when(has("$ref"), BsonType::DbPointer),
        _ => None,
    }
}

/// Whether a value is the number 1, as `=== 1` says.
fn is_one(value: Option<&Json>) -> bool {
    value.and_then(Json::as_f64) == Some(1.0)
}

/// The text of a string or a number of Extended JSON, `fallback` for anything else.
#[must_use]
pub fn text_of_json(value: Option<&Json>, fallback: &str) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        _ => fallback.to_owned(),
    }
}

/// Whether a value of Extended JSON is an array.
#[must_use]
pub fn is_json_array(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Array(_)))
}

/// A field of a value when the value is an object.
#[must_use]
pub fn object_field<'a>(value: Option<&'a Json>, name: &str) -> Option<&'a Json> {
    json_object(value).and_then(|object| object.get(name))
}

/// The type of a wrapper of Extended JSON, or `None` for an object that is a document.
#[must_use]
pub fn wrapper_type(value: &JsonObject) -> Option<BsonType> {
    let (first, inner) = value.iter().next()?;
    if value.len() == 2 && is_text(value.get("$code")) && is_json_object(value.get("$scope")) {
        return Some(BsonType::JavascriptWithScope);
    }
    if value.len() == 1 { single_wrapper_type(first, Some(inner)) } else { None }
}

/// The sub-document a value is: an object that is not one typed value however it travels.
#[must_use]
pub fn subdocument(value: Option<&Json>) -> Option<&JsonObject> {
    json_object(value).filter(|object| wrapper_type(object).is_none())
}

/// Whether a value is a sub-document: an object that is not one typed value however it travels.
#[must_use]
pub fn is_subdocument(value: Option<&Json>) -> bool {
    subdocument(value).is_some()
}

/// Whether a value is an object of query operators, `{ $gte: 1, $lt: 5 }`: every key starts with `$`.
#[must_use]
pub fn is_operator_object(value: Option<&Json>) -> bool {
    let Some(object) = subdocument(value) else {
        return false;
    };
    !object.is_empty()
        && object.keys().all(|key| key.starts_with('$'))
        && !(object.contains_key("$ref") && object.contains_key("$id"))
}

/// The BSON type of a value; a plain JSON number is an `int` when whole and within 32 bits, a `double` otherwise.
#[must_use]
pub fn bson_type(value: &Json) -> BsonType {
    match value {
        Json::Null => BsonType::Null,
        Json::String(_) => BsonType::String,
        Json::Bool(_) => BsonType::Bool,
        Json::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if is_integer(number) && number.abs() <= 2_147_483_647.0 { BsonType::Int } else { BsonType::Double }
        }
        Json::Array(_) => BsonType::Array,
        Json::Object(object) => wrapper_type(object).unwrap_or(BsonType::Object),
    }
}

/// Whether a number is whole, as `Number.isInteger` says.
#[must_use]
pub fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

/// The text Extended JSON gives a double: `5.0`, `5.5`, `1e+21`, `-0.0`, `NaN`, `Infinity`, `-Infinity`.
#[must_use]
pub fn double_text(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0.0".to_owned();
    }
    let written = js_number_text(value);
    if is_integer(value) && !written.contains('e') { format!("{written}.0") } else { written }
}

fn wrapper(key: &str, inner: Json) -> JsonObject {
    let mut object = JsonObject::new();
    object.insert(key.to_owned(), inner);
    object
}

/// An `Int32`.
#[must_use]
pub fn int32(value: f64) -> JsonObject {
    wrapper("$numberInt", Json::String(js_number_text(value)))
}

/// An `Int64`, from its digits.
#[must_use]
pub fn int64(digits: &str) -> JsonObject {
    wrapper("$numberLong", Json::String(digits.to_owned()))
}

/// A `Double`.
#[must_use]
pub fn double(value: f64) -> JsonObject {
    wrapper("$numberDouble", Json::String(double_text(value)))
}

/// A `Decimal128`, with its digits as written.
#[must_use]
pub fn decimal(digits: &str) -> JsonObject {
    wrapper("$numberDecimal", Json::String(digits.to_owned()))
}

/// An `ObjectId`, from its 24 hexadecimal digits.
#[must_use]
pub fn object_id(hex: &str) -> JsonObject {
    wrapper("$oid", Json::String(hex.to_lowercase()))
}

/// A date, from its milliseconds since 1970 as digits (which may be beyond what JavaScript's `Date` holds).
#[must_use]
pub fn date_value(milliseconds: &str) -> JsonObject {
    wrapper("$date", Json::Object(int64(milliseconds)))
}

/// A `Binary` of a subtype, from its bytes.
#[must_use]
pub fn binary(bytes: &[u8], sub_type: u32) -> JsonObject {
    let mut inner = JsonObject::new();
    inner.insert("base64".to_owned(), Json::String(base64_of_bytes(bytes)));
    inner.insert("subType".to_owned(), Json::String(format!("{sub_type:02x}")));
    wrapper("$binary", Json::Object(inner))
}

/// A regular expression.
#[must_use]
pub fn regex(pattern: &str, options: &str) -> JsonObject {
    let mut inner = JsonObject::new();
    inner.insert("pattern".to_owned(), Json::String(pattern.to_owned()));
    inner.insert("options".to_owned(), Json::String(options.to_owned()));
    wrapper("$regularExpression", Json::Object(inner))
}

/// A `Timestamp`.
#[must_use]
pub fn timestamp(seconds: f64, increment: f64) -> JsonObject {
    let mut inner = JsonObject::new();
    inner.insert("t".to_owned(), js_number(seconds));
    inner.insert("i".to_owned(), js_number(increment));
    wrapper("$timestamp", Json::Object(inner))
}

/// The milliseconds of a date wrapper, as digits; `None` when the value is not a date.
#[must_use]
pub fn date_milliseconds(value: &Json) -> Option<String> {
    let inner = object_field(Some(value), "$date");
    match inner {
        Some(Json::String(text)) => {
            let time = js_date_parse(text);
            if time.is_nan() { None } else { Some(js_number_text(time)) }
        }
        Some(Json::Number(number)) => Some(js_number_text(number.as_f64().unwrap_or(f64::NAN).trunc())),
        _ => match object_field(inner, "$numberLong") {
            Some(Json::String(digits)) => Some(digits.clone()),
            _ => None,
        },
    }
}

/// The number a numeric value holds (`Int32`, `Int64`, `Double`, `Decimal128`, a plain number), or `None`.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    match value {
        Some(Json::Number(number)) => number.as_f64(),
        Some(Json::Object(object)) => {
            for key in ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"] {
                if let Some(Json::String(inner)) = object.get(key)
                    && object.len() == 1
                {
                    return Some(js_string_to_number(inner));
                }
            }
            None
        }
        _ => None,
    }
}

const BASE64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes of base64 text; `None` when the text is not base64. Bits left over at the end are dropped, as `atob`
/// drops them.
#[must_use]
pub fn bytes_of_base64(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    let padding = text.len() - body.len();
    if padding > 2 || !text.len().is_multiple_of(4) || !body.bytes().all(|byte| BASE64_ALPHABET.contains(&byte)) {
        return None;
    }
    let mut bytes = Vec::with_capacity(body.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in body.bytes() {
        let digit = BASE64_ALPHABET.iter().position(|each| *each == byte)?;
        buffer = (buffer << 6) | u32::try_from(digit).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xFF).ok()?);
        }
    }
    Some(bytes)
}

/// The base64 text of bytes.
#[must_use]
pub fn base64_of_bytes(bytes: &[u8]) -> String {
    let digit = |index: u32| char::from(BASE64_ALPHABET.get(index as usize & 63).copied().unwrap_or(b'A'));
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [first, second, third] = [chunk.first(), chunk.get(1), chunk.get(2)].map(|byte| byte.copied());
        let group = (u32::from(first.unwrap_or(0)) << 16)
            | (u32::from(second.unwrap_or(0)) << 8)
            | u32::from(third.unwrap_or(0));
        text.push(digit(group >> 18));
        text.push(digit(group >> 12));
        text.push(if second.is_some() { digit(group >> 6) } else { '=' });
        text.push(if third.is_some() { digit(group) } else { '=' });
    }
    text
}

/// The bytes of hexadecimal text; `None` when the text is not pairs of hexadecimal digits.
#[must_use]
pub fn bytes_of_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| std::str::from_utf8(pair).ok().and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect()
}

/// The hexadecimal text of bytes, in lower case.
#[must_use]
pub fn hex_of_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The rules of JavaScript the values above depend on.
// ---------------------------------------------------------------------------------------------------------------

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

/// A number as JavaScript's `Number(text)` reads a text: spaces at the ends ignored, empty as 0, `0x…`, `0o…` and
/// `0b…` without a sign, `Infinity` with one, decimal numbers; `NaN` for anything else.
#[must_use]
pub fn js_string_to_number(text: &str) -> f64 {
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

/// A value as JavaScript's `Number(value)` reads it; `None` is `undefined`.
#[must_use]
pub fn js_to_number(value: Option<&Json>) -> f64 {
    match value {
        None | Some(Json::Object(_)) => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(flag)) => f64::from(u8::from(*flag)),
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Json::String(text)) => js_string_to_number(text),
        Some(array @ Json::Array(_)) => js_string_to_number(&js_to_string(array)),
    }
}

/// A value as JavaScript's `String(value)` writes it: an array joined with commas, an object `[object Object]`.
#[must_use]
pub fn js_to_string(value: &Json) -> String {
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => text.clone(),
        Json::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_to_string(item) })
            .collect::<Vec<_>>()
            .join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    }
}

/// Whether a key is an index of an array (`0` to 4294967294 written without leading zeros), which JavaScript puts
/// before the other keys of an object, in their order of numbers.
fn is_array_index(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 10
        && key.bytes().all(|byte| byte.is_ascii_digit())
        && (key == "0" || !key.starts_with('0'))
        && key.parse::<u64>().is_ok_and(|index| index < 4_294_967_295)
}

/// The keys of an object in the order JavaScript gives them: the indexes first, from the smallest, then the other keys
/// in the order they were set.
#[must_use]
pub fn js_entries(object: &JsonObject) -> Vec<(&String, &Json)> {
    let mut indexes: Vec<(u64, (&String, &Json))> = object
        .iter()
        .filter(|(key, _)| is_array_index(key))
        .map(|(key, value)| (key.parse::<u64>().unwrap_or(0), (key, value)))
        .collect();
    indexes.sort_by_key(|(index, _)| *index);
    indexes.into_iter().map(|(_, entry)| entry).chain(object.iter().filter(|(key, _)| !is_array_index(key))).collect()
}

/// An object made as `Object.fromEntries` makes it: its keys in the order of [`js_entries`].
#[must_use]
pub fn js_ordered(object: JsonObject) -> JsonObject {
    if !object.keys().any(|key| is_array_index(key)) {
        return object;
    }
    js_entries(&object).into_iter().map(|(key, value)| (key.clone(), value.clone())).collect()
}

/// The milliseconds a time stands for once JavaScript's `Date` holds it (`TimeClip`): `NaN` beyond ±8.64e15, whole
/// otherwise.
#[must_use]
pub fn js_time_clip(time: f64) -> f64 {
    if !time.is_finite() || time.abs() > 8.64e15 { f64::NAN } else { time.trunc() + 0.0 }
}

/// The time `new Date(text).getTime()` gives, `NaN` when JavaScript cannot read the date: V8's reader, ISO 8601 and
/// the forms browsers have always read (`Mar 15 2024 10:30 GMT+0100`). A date and time without an offset is local
/// time in JavaScript; here it is UTC, since a feature has no time zone.
#[must_use]
pub fn js_date_parse(text: &str) -> f64 {
    let units: Vec<u16> = text.encode_utf16().collect();
    let Some(parts) = date_parser::parse(&units) else {
        return f64::NAN;
    };
    let day = make_day(parts.year, parts.month, parts.day);
    let time = parts.hour * 3_600_000.0 + parts.minute * 60_000.0 + parts.second * 1000.0 + parts.millisecond;
    let date = day * 86_400_000.0 + time;
    let date = match parts.offset_seconds {
        None => {
            // Local time: V8 refuses it beyond the range of dates and ten days, then takes the zone away.
            if !(-8.64e15 - 864e6..=8.64e15 + 864e6).contains(&date) {
                return f64::NAN;
            }
            date
        }
        Some(offset) => {
            let date = date - offset * 1000.0;
            if !(-8.64e15..=8.64e15).contains(&date) {
                return f64::NAN;
            }
            date
        }
    };
    js_time_clip(date)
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
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let index = usize::try_from(m).unwrap_or(0);
    let in_year = before.get(index).copied().unwrap_or(0) + i64::from(leap && index >= 2);
    #[allow(clippy::cast_precision_loss)]
    let days = (days_from_civil(y) + in_year) as f64;
    days + date.trunc() - 1.0
}

/// The days from 1970-01-01 to the first of January of a year.
fn days_from_civil(year: i64) -> i64 {
    let shifted = year - 1;
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    // Days from 0001-01-01 (proleptic Gregorian) to the year, then from 1970.
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100;
    days - 719_162
}

/// The text `new Date(time).toISOString()` gives: `2024-03-15T10:30:00.000Z`, a year beyond 0 to 9999 with its sign
/// and six digits; `None` for a time `Date` cannot hold.
#[must_use]
pub fn js_iso_string(time: f64) -> Option<String> {
    let time = js_time_clip(time);
    if time.is_nan() {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let time = time as i64;
    let days = time.div_euclid(86_400_000);
    let in_day = time.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year < 0 {
        format!("-{:06}", -year)
    } else {
        format!("+{year:06}")
    };
    Some(format!(
        "{year_text}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        in_day / 3_600_000,
        in_day / 60_000 % 60,
        in_day / 1000 % 60,
        in_day % 1000
    ))
}

/// The year, the month from 1 and the day of a day counted from 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// V8's reader of dates (`src/date/dateparser*`), step by step: first an ISO 8601 date and time as ECMAScript
/// writes it, then, for what is left, the forms browsers have always read.
mod date_parser {
    use super::is_js_space;

    /// What a date is made of; the offset from UTC in seconds, `None` for local time.
    pub(super) struct Parts {
        pub year: f64,
        pub month: f64,
        pub day: f64,
        pub hour: f64,
        pub minute: f64,
        pub second: f64,
        pub millisecond: f64,
        pub offset_seconds: Option<f64>,
    }

    /// A missing value.
    const NONE: i64 = i32::MAX as i64;

    /// The digits of a number that are read; the others are skipped.
    const MAX_SIGNIFICANT_DIGITS: usize = 9;

    fn between(x: i64, low: i64, high: i64) -> bool {
        (low..=high).contains(&x)
    }

    fn is_minute(x: i64) -> bool {
        between(x, 0, 59)
    }

    fn is_hour(x: i64) -> bool {
        between(x, 0, 23)
    }

    fn is_second(x: i64) -> bool {
        between(x, 0, 59)
    }

    fn is_month(x: i64) -> bool {
        between(x, 1, 12)
    }

    fn is_day(x: i64) -> bool {
        between(x, 1, 31)
    }

    fn is_line_terminator(character: u32) -> bool {
        matches!(character, 0x0A | 0x0D | 0x2028 | 0x2029)
    }

    fn is_white_space(character: u32) -> bool {
        char::from_u32(character).is_some_and(is_js_space) && !is_line_terminator(character)
    }

    fn is_white_space_or_line_terminator(character: u32) -> bool {
        char::from_u32(character).is_some_and(is_js_space)
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum KeywordType {
        Invalid,
        MonthName,
        TimeZoneName,
        TimeSeparator,
        AmPm,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Token {
        Invalid,
        Unknown,
        Number { value: i64, length: usize },
        Symbol(u32),
        WhiteSpace,
        EndOfInput,
        Keyword { kind: KeywordType, value: i64, length: usize },
    }

    impl Token {
        fn is_number(self) -> bool {
            matches!(self, Self::Number { .. })
        }

        fn number(self) -> i64 {
            match self {
                Self::Number { value, .. } => value,
                _ => 0,
            }
        }

        fn is_fixed_length_number(self, wanted: usize) -> bool {
            matches!(self, Self::Number { length, .. } if length == wanted)
        }

        fn is_symbol(self, symbol: char) -> bool {
            self == Self::Symbol(u32::from(symbol))
        }

        fn is_ascii_sign(self) -> bool {
            self.is_symbol('+') || self.is_symbol('-')
        }

        fn ascii_sign(self) -> i64 {
            if self.is_symbol('-') { -1 } else { 1 }
        }

        fn is_keyword_type(self, wanted: KeywordType) -> bool {
            matches!(self, Self::Keyword { kind, .. } if kind == wanted)
        }

        fn is_keyword_z(self) -> bool {
            self == Self::Keyword { kind: KeywordType::TimeZoneName, value: 0, length: 1 }
        }
    }

    /// The keywords, by the first three letters of a word in lower case.
    const KEYWORDS: [([u32; 3], KeywordType, i64); 27] = {
        use KeywordType::{AmPm, MonthName, TimeSeparator, TimeZoneName};
        const fn word(text: &[u8]) -> [u32; 3] {
            let mut out = [0u32; 3];
            let mut index = 0;
            while index < text.len() && index < 3 {
                out[index] = text[index] as u32;
                index += 1;
            }
            out
        }
        [
            (word(b"jan"), MonthName, 1),
            (word(b"feb"), MonthName, 2),
            (word(b"mar"), MonthName, 3),
            (word(b"apr"), MonthName, 4),
            (word(b"may"), MonthName, 5),
            (word(b"jun"), MonthName, 6),
            (word(b"jul"), MonthName, 7),
            (word(b"aug"), MonthName, 8),
            (word(b"sep"), MonthName, 9),
            (word(b"oct"), MonthName, 10),
            (word(b"nov"), MonthName, 11),
            (word(b"dec"), MonthName, 12),
            (word(b"am"), AmPm, 0),
            (word(b"pm"), AmPm, 12),
            (word(b"ut"), TimeZoneName, 0),
            (word(b"utc"), TimeZoneName, 0),
            (word(b"z"), TimeZoneName, 0),
            (word(b"gmt"), TimeZoneName, 0),
            (word(b"cdt"), TimeZoneName, -5),
            (word(b"cst"), TimeZoneName, -6),
            (word(b"edt"), TimeZoneName, -4),
            (word(b"est"), TimeZoneName, -5),
            (word(b"mdt"), TimeZoneName, -6),
            (word(b"mst"), TimeZoneName, -7),
            (word(b"pdt"), TimeZoneName, -7),
            (word(b"pst"), TimeZoneName, -8),
            (word(b"t"), TimeSeparator, 0),
        ]
    };

    fn lookup(prefix: [u32; 3], length: usize) -> (KeywordType, i64) {
        KEYWORDS
            .iter()
            .find(|(word, kind, _)| *word == prefix && (length <= 3 || *kind == KeywordType::MonthName))
            .map_or((KeywordType::Invalid, 0), |(_, kind, value)| (*kind, *value))
    }

    /// The characters, one UTF-16 unit at a time; 0 is the end, as in V8.
    struct Reader<'a> {
        units: &'a [u16],
        index: usize,
        ch: u32,
    }

    impl Reader<'_> {
        fn next(&mut self) {
            self.ch = self.units.get(self.index).map_or(0, |unit| u32::from(*unit));
            self.index += 1;
        }

        fn is_digit(&self) -> bool {
            (u32::from(b'0')..=u32::from(b'9')).contains(&self.ch)
        }

        fn skip(&mut self, character: char) -> bool {
            if self.ch == u32::from(character) {
                self.next();
                true
            } else {
                false
            }
        }

        fn read_unsigned_numeral(&mut self) -> i64 {
            let mut number = 0;
            let mut count = 0;
            while self.ch == u32::from(b'0') {
                self.next();
            }
            while self.is_digit() {
                if count < MAX_SIGNIFICANT_DIGITS {
                    number = number * 10 + i64::from(self.ch - u32::from(b'0'));
                }
                count += 1;
                self.next();
            }
            number
        }

        fn is_word_character(&self) -> bool {
            self.ch >= u32::from(b'A') && !is_white_space(self.ch)
        }

        fn read_word(&mut self) -> ([u32; 3], usize) {
            let mut prefix = [0u32; 3];
            let mut length = 0;
            while self.is_word_character() {
                if let Some(slot) = prefix.get_mut(length) {
                    *slot = self.ch | 0x20;
                }
                length += 1;
                self.next();
            }
            (prefix, length)
        }

        fn skip_parentheses(&mut self) -> bool {
            if self.ch != u32::from(b'(') {
                return false;
            }
            let mut balance = 0;
            loop {
                if self.ch == u32::from(b')') {
                    balance -= 1;
                } else if self.ch == u32::from(b'(') {
                    balance += 1;
                }
                self.next();
                if balance <= 0 || self.ch == 0 {
                    return true;
                }
            }
        }

        fn scan(&mut self) -> Token {
            let before = self.index;
            if self.ch == 0 {
                return Token::EndOfInput;
            }
            if self.is_digit() {
                let value = self.read_unsigned_numeral();
                return Token::Number { value, length: self.index - before };
            }
            for symbol in [':', '-', '+', '.', ')'] {
                if self.skip(symbol) {
                    return Token::Symbol(u32::from(symbol));
                }
            }
            if self.is_word_character() {
                let (prefix, length) = self.read_word();
                let (kind, value) = lookup(prefix, length);
                return Token::Keyword { kind, value, length };
            }
            if is_white_space_or_line_terminator(self.ch) {
                self.next();
                return Token::WhiteSpace;
            }
            if self.skip_parentheses() {
                return Token::Unknown;
            }
            self.next();
            Token::Unknown
        }
    }

    struct Tokenizer<'a> {
        reader: Reader<'a>,
        next: Token,
    }

    impl Tokenizer<'_> {
        fn next(&mut self) -> Token {
            let result = self.next;
            self.next = self.reader.scan();
            result
        }

        fn peek(&self) -> Token {
            self.next
        }

        fn skip_symbol(&mut self, symbol: char) -> bool {
            if self.next.is_symbol(symbol) {
                self.next = self.reader.scan();
                true
            } else {
                false
            }
        }
    }

    struct TimeZone {
        sign: i64,
        hour: i64,
        minute: i64,
    }

    impl TimeZone {
        fn set(&mut self, offset_in_hours: i64) {
            self.sign = if offset_in_hours < 0 { -1 } else { 1 };
            self.hour = offset_in_hours * self.sign;
            self.minute = 0;
        }

        fn set_sign(&mut self, sign: i64) {
            self.sign = if sign < 0 { -1 } else { 1 };
        }

        fn is_expecting(&self, n: i64) -> bool {
            self.hour != NONE && self.minute == NONE && is_minute(n)
        }

        fn is_utc(&self) -> bool {
            self.hour == 0 && self.minute == 0
        }

        fn is_empty(&self) -> bool {
            self.hour == NONE
        }

        fn write(&mut self) -> Option<Option<f64>> {
            if self.sign == NONE {
                return Some(None);
            }
            if self.hour == NONE {
                self.hour = 0;
            }
            if self.minute == NONE {
                self.minute = 0;
            }
            // Unsigned arithmetic of 32 bits, as V8 does it to avoid an overflow.
            let hour = u32::try_from(self.hour.rem_euclid(1 << 32)).unwrap_or(0);
            let minute = u32::try_from(self.minute.rem_euclid(1 << 32)).unwrap_or(0);
            let total = hour.wrapping_mul(3600).wrapping_add(minute.wrapping_mul(60));
            if total > i32::MAX as u32 {
                return None;
            }
            let total = i64::from(total);
            Some(Some(if self.sign < 0 { -total } else { total } as f64))
        }
    }

    struct Time {
        components: [i64; 4],
        index: usize,
        hour_offset: i64,
    }

    impl Time {
        fn is_empty(&self) -> bool {
            self.index == 0
        }

        fn is_expecting(&self, n: i64) -> bool {
            (self.index == 1 && is_minute(n))
                || (self.index == 2 && is_second(n))
                || (self.index == 3 && between(n, 0, 999))
        }

        fn add(&mut self, n: i64) -> bool {
            match self.components.get_mut(self.index) {
                Some(slot) => {
                    *slot = n;
                    self.index += 1;
                    true
                }
                None => false,
            }
        }

        fn add_final(&mut self, n: i64) -> bool {
            if !self.add(n) {
                return false;
            }
            while self.add(0) {}
            true
        }

        fn write(&mut self) -> Option<[i64; 4]> {
            while self.add(0) {}
            let [mut hour, minute, second, millisecond] = self.components;
            if self.hour_offset != NONE {
                if !between(hour, 0, 12) {
                    return None;
                }
                hour %= 12;
                hour += self.hour_offset;
            }
            if !(is_hour(hour) && is_minute(minute) && is_second(second) && between(millisecond, 0, 999))
                && (hour != 24 || minute != 0 || second != 0 || millisecond != 0)
            {
                return None;
            }
            Some([hour, minute, second, millisecond])
        }
    }

    struct Day {
        components: [i64; 3],
        index: usize,
        named_month: i64,
        is_iso_date: bool,
    }

    impl Day {
        fn is_empty(&self) -> bool {
            self.index == 0
        }

        fn add(&mut self, n: i64) -> bool {
            match self.components.get_mut(self.index) {
                Some(slot) => {
                    *slot = n;
                    self.index += 1;
                    true
                }
                None => false,
            }
        }

        fn write(&mut self) -> Option<[i64; 3]> {
            if self.index < 1 {
                return None;
            }
            // V8 fills the missing parts with 1 and then reads its count, always 3: "Jan 5" is in 2001.
            while self.add(1) {}
            let used = self.index;
            let [first, second, third] = self.components;
            let mut year = 0;
            let month;
            let day;
            if self.named_month == NONE {
                if self.is_iso_date || (used == 3 && !is_day(first)) {
                    year = first;
                    month = second;
                    day = third;
                } else {
                    month = first;
                    day = second;
                    if used == 3 {
                        year = third;
                    }
                }
            } else {
                month = self.named_month;
                if used == 1 {
                    day = first;
                } else if !is_day(first) {
                    year = first;
                    day = second;
                } else {
                    day = first;
                    year = second;
                }
            }
            if !self.is_iso_date {
                if between(year, 0, 49) {
                    year += 2000;
                } else if between(year, 50, 99) {
                    year += 1900;
                }
            }
            if !is_month(month) || !is_day(day) {
                return None;
            }
            Some([year, month - 1, day])
        }
    }

    fn read_milliseconds(token: Token) -> i64 {
        let Token::Number { value, length } = token else {
            return 0;
        };
        let mut number = value;
        if length == 1 {
            number *= 100;
        } else if length == 2 {
            number *= 10;
        } else if length > 3 {
            let mut length = length.min(MAX_SIGNIFICANT_DIGITS);
            let mut factor = 1;
            while length > 3 {
                factor *= 10;
                length -= 1;
            }
            number /= factor;
        }
        number
    }

    /// The ES5 ISO 8601 date and time; the token the legacy reader goes on from, `Invalid` when the text cannot be a
    /// date, `EndOfInput` when it was read whole.
    fn parse_es5(scanner: &mut Tokenizer<'_>, day: &mut Day, time: &mut Time, zone: &mut TimeZone) -> Token {
        if scanner.peek().is_ascii_sign() {
            let sign_token = scanner.next();
            if !scanner.peek().is_fixed_length_number(6) {
                return sign_token;
            }
            let sign = sign_token.ascii_sign();
            let year = scanner.next().number();
            if sign < 0 && year == 0 {
                return sign_token;
            }
            day.add(sign * year);
        } else if scanner.peek().is_fixed_length_number(4) {
            day.add(scanner.next().number());
        } else {
            return scanner.next();
        }
        if scanner.skip_symbol('-') {
            if !scanner.peek().is_fixed_length_number(2) || !is_month(scanner.peek().number()) {
                return scanner.next();
            }
            day.add(scanner.next().number());
            if scanner.skip_symbol('-') {
                if !scanner.peek().is_fixed_length_number(2) || !is_day(scanner.peek().number()) {
                    return scanner.next();
                }
                day.add(scanner.next().number());
            }
        }
        if !scanner.peek().is_keyword_type(KeywordType::TimeSeparator) {
            if scanner.peek() != Token::EndOfInput {
                return scanner.next();
            }
        } else {
            scanner.next();
            if !scanner.peek().is_fixed_length_number(2) || !between(scanner.peek().number(), 0, 24) {
                return Token::Invalid;
            }
            let hour_is_24 = scanner.peek().number() == 24;
            time.add(scanner.next().number());
            if !scanner.skip_symbol(':') {
                return Token::Invalid;
            }
            if !scanner.peek().is_fixed_length_number(2)
                || !is_minute(scanner.peek().number())
                || (hour_is_24 && scanner.peek().number() > 0)
            {
                return Token::Invalid;
            }
            time.add(scanner.next().number());
            if scanner.skip_symbol(':') {
                if !scanner.peek().is_fixed_length_number(2)
                    || !is_second(scanner.peek().number())
                    || (hour_is_24 && scanner.peek().number() > 0)
                {
                    return Token::Invalid;
                }
                time.add(scanner.next().number());
                if scanner.skip_symbol('.') {
                    if !scanner.peek().is_number() || (hour_is_24 && scanner.peek().number() > 0) {
                        return Token::Invalid;
                    }
                    time.add(read_milliseconds(scanner.next()));
                }
            }
            if scanner.peek().is_keyword_z() {
                scanner.next();
                zone.set(0);
            } else if scanner.peek().is_symbol('+') || scanner.peek().is_symbol('-') {
                zone.set_sign(if scanner.next().is_symbol('+') { 1 } else { -1 });
                if scanner.peek().is_fixed_length_number(4) {
                    let hour_minute = scanner.next().number();
                    let (hour, minute) = (hour_minute / 100, hour_minute % 100);
                    if !is_hour(hour) || !is_minute(minute) {
                        return Token::Invalid;
                    }
                    zone.hour = hour;
                    zone.minute = minute;
                } else {
                    if !scanner.peek().is_fixed_length_number(2) || !is_hour(scanner.peek().number()) {
                        return Token::Invalid;
                    }
                    zone.hour = scanner.next().number();
                    if !scanner.skip_symbol(':') {
                        return Token::Invalid;
                    }
                    if !scanner.peek().is_fixed_length_number(2) || !is_minute(scanner.peek().number()) {
                        return Token::Invalid;
                    }
                    zone.minute = scanner.next().number();
                }
            }
            if scanner.peek() != Token::EndOfInput {
                return Token::Invalid;
            }
        }
        // A date alone without an offset is UTC; a date and time without one is local time.
        if zone.is_empty() && time.is_empty() {
            zone.set(0);
        }
        day.is_iso_date = true;
        Token::EndOfInput
    }

    /// The parts of a date, or `None` when V8 cannot read the text.
    #[allow(clippy::too_many_lines)]
    pub(super) fn parse(units: &[u16]) -> Option<Parts> {
        let mut reader = Reader { units, index: 0, ch: 0 };
        reader.next();
        let first = reader.scan();
        let mut scanner = Tokenizer { reader, next: first };
        let mut zone = TimeZone { sign: NONE, hour: NONE, minute: NONE };
        let mut time = Time { components: [0; 4], index: 0, hour_offset: NONE };
        let mut day = Day { components: [0; 3], index: 0, named_month: NONE, is_iso_date: false };

        let mut token = parse_es5(&mut scanner, &mut day, &mut time, &mut zone);
        if token == Token::Invalid {
            return None;
        }
        let mut has_read_number = !day.is_empty();
        while token != Token::EndOfInput {
            match token {
                Token::Number { value: n, .. } => {
                    has_read_number = true;
                    if scanner.skip_symbol(':') {
                        if scanner.skip_symbol(':') {
                            if !time.is_empty() {
                                return None;
                            }
                            time.add(n);
                            time.add(0);
                        } else {
                            if !time.add(n) {
                                return None;
                            }
                            if scanner.peek().is_symbol('.') {
                                scanner.next();
                            }
                        }
                    } else if scanner.skip_symbol('.') && time.is_expecting(n) {
                        time.add(n);
                        if !scanner.peek().is_number() {
                            return None;
                        }
                        let milliseconds = read_milliseconds(scanner.next());
                        if milliseconds < 0 {
                            return None;
                        }
                        time.add_final(milliseconds);
                    } else if zone.is_expecting(n) {
                        zone.minute = n;
                    } else if time.is_expecting(n) {
                        time.add_final(n);
                        let peek = scanner.peek();
                        if peek != Token::EndOfInput
                            && peek != Token::WhiteSpace
                            && !peek.is_keyword_z()
                            && !peek.is_ascii_sign()
                        {
                            return None;
                        }
                    } else {
                        if !day.add(n) {
                            return None;
                        }
                        scanner.skip_symbol('-');
                    }
                }
                Token::Keyword { kind, value, .. } => {
                    if kind == KeywordType::AmPm && !time.is_empty() {
                        time.hour_offset = value;
                    } else if kind == KeywordType::MonthName {
                        day.named_month = value;
                        scanner.skip_symbol('-');
                    } else if kind == KeywordType::TimeZoneName && has_read_number {
                        zone.set(value);
                    } else {
                        // Words are allowed only before the first number, and apart from it.
                        if has_read_number || scanner.peek().is_number() {
                            return None;
                        }
                    }
                }
                _ if token.is_ascii_sign() && (zone.is_utc() || !time.is_empty()) => {
                    // An offset from UTC, only after UTC or a time.
                    zone.set_sign(token.ascii_sign());
                    let mut n = 0;
                    let mut length = 0;
                    if scanner.peek().is_number()
                        && let Token::Number { value, length: count } = scanner.next()
                    {
                        n = value;
                        length = count;
                    }
                    has_read_number = true;
                    if scanner.peek().is_symbol(':') {
                        zone.hour = n;
                        zone.minute = NONE;
                    } else if length == 1 || length == 2 {
                        zone.hour = n;
                        zone.minute = 0;
                    } else if length == 3 || length == 4 {
                        zone.hour = n / 100;
                        zone.minute = n % 100;
                    } else {
                        return None;
                    }
                }
                _ if (token.is_ascii_sign() || token.is_symbol(')')) && has_read_number => return None,
                _ => {}
            }
            token = scanner.next();
        }

        let [year, month, day_of_month] = day.write()?;
        let [hour, minute, second, millisecond] = time.write()?;
        let offset_seconds = zone.write()?;
        #[allow(clippy::cast_precision_loss)]
        Some(Parts {
            year: year as f64,
            month: month as f64,
            day: day_of_month as f64,
            hour: hour as f64,
            minute: minute as f64,
            second: second as f64,
            millisecond: millisecond as f64,
            offset_seconds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::testing::recorded;

    mod javascript {
        use super::*;

        #[test]
        fn reads_dates_as_javascript_does() {
            let cases = recorded()["dates"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let text = case["text"].as_str().unwrap_or_default();
                assert_eq!(js_number_text(js_date_parse(text)), case["time"], "{text:?}");
            }
        }

        #[test]
        fn writes_iso_strings_as_javascript_does() {
            let cases = recorded()["iso"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let time = case["time"].as_f64().unwrap_or(f64::NAN);
                assert_eq!(js_iso_string(time).as_deref(), case["iso"].as_str(), "{time}");
            }
            assert_eq!(js_iso_string(8.64e15 + 1.0), None);
        }

        #[test]
        fn reads_numbers_as_javascript_does() {
            let cases = recorded()["numbers"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let text = case["text"].as_str().unwrap_or_default();
                assert_eq!(js_number_text(js_string_to_number(text)), case["number"], "{text:?}");
            }
        }

        #[test]
        fn quotes_texts_as_json_stringify_does() {
            assert_eq!(json_quoted("a\"b\\\u{1}\u{7f}\u{2028}é"), "\"a\\\"b\\\\\\u0001\u{7f}\u{2028}é\"");
            assert_eq!(json_quoted_units(&[0xD83D]), "\"\\ud83d\"");
            assert_eq!(json_quoted_units(&[0xD83D, 0xDE00]), "\"😀\"");
        }

        #[test]
        fn orders_keys_as_javascript_does() {
            let object: JsonObject =
                serde_json::from_str(r#"{"b":1,"2":2,"1":3,"01":4,"4294967295":5,"4294967294":6}"#).unwrap_or_default();
            let keys: Vec<&String> = js_entries(&object).into_iter().map(|(key, _)| key).collect();
            assert_eq!(keys, vec!["1", "2", "4294967294", "b", "01", "4294967295"]);
        }
    }
}
