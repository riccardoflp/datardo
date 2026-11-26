//! Ported from `src/features/query/mongosh/ejson.ts`
//! MongoDB values as canonical Extended JSON, the form they have in the window and in requests (architecture,
//! "Values"): which BSON type a value is, how each typed value is made, and how its parts are read back. `query.parse`
//! writes these values and `query.format` reads them. Meant to move to `src/shared/mongosh` when the areas are merged.
//!
//! The rules of JavaScript that the TypeScript leaned on and that decide the values and the texts (`Number(text)`,
//! `JSON.stringify` of a string, `new Date(text)` and `toISOString`, the order of an object's keys) are those of
//! `datardo_shared::js`.

use datardo_shared::js::{base64_encode, date_parse, is_integer, js_number_text, string_to_number};
use datardo_shared::json::{Json, js_number};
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
    inner.insert("base64".to_owned(), Json::String(base64_encode(bytes)));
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
            let time = date_parse(text);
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
                    return Some(string_to_number(inner));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::testing::recorded;
    use datardo_shared::js::iso_string;

    mod javascript {
        use super::*;

        #[test]
        fn reads_dates_as_javascript_does() {
            let cases = recorded()["dates"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let text = case["text"].as_str().unwrap_or_default();
                assert_eq!(js_number_text(date_parse(text)), case["time"], "{text:?}");
            }
        }

        #[test]
        fn writes_iso_strings_as_javascript_does() {
            let cases = recorded()["iso"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let time = case["time"].as_f64().unwrap_or(f64::NAN);
                assert_eq!(iso_string(time).as_deref(), case["iso"].as_str(), "{time}");
            }
            assert_eq!(iso_string(8.64e15 + 1.0), None);
        }

        #[test]
        fn reads_numbers_as_javascript_does() {
            let cases = recorded()["numbers"].as_array().cloned().unwrap_or_default();
            assert!(cases.len() > 10);
            for case in &cases {
                let text = case["text"].as_str().unwrap_or_default();
                assert_eq!(js_number_text(string_to_number(text)), case["number"], "{text:?}");
            }
        }
    }
}
