//! Ported from `src/features/search/model/leaf.ts`
//! The text a value of a document is matched on, by its BSON type (`search.match`, "How each type of value is
//! searched"): a string as it is, a number as its text, a date as its ISO text in UTC, an ObjectId as its 24
//! hexadecimal digits, a UUID as `8-4-4-4-12` digits; nothing for the values a search never matches.

use super::super::types::MatchKind;
use crate::query::mongosh::ejson::{
    BsonType, JsonObject, bytes_of_base64, date_milliseconds, hex_of_bytes, json_object, object_field, wrapper_type,
};
use datardo_shared::js::{iso_string, string_to_number};
use datardo_shared::json::Json;
use datardo_shared::text_units::{is_js_space, js_number_text};

/// The characters a text needs to match part of an ObjectId or a UUID in **Contains** mode (rule 4).
pub const SHORTEST_ID_PART: usize = 6;

/// What a value is matched on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Leaf {
    /// The kind of value; never [`MatchKind::FieldName`].
    pub kind: MatchKind,
    /// The text matched.
    pub text: String,
    /// In **Contains** mode, compared with the whole text as a value: numbers and booleans.
    pub whole: bool,
    /// Matched without regard to case, whatever **Match case** says: ObjectIds, UUIDs, dates.
    pub any_case: bool,
    /// Whether a whole text shorter than 6 characters may not match part of it: ObjectIds and UUIDs.
    pub id_like: bool,
}

fn leaf(kind: MatchKind, text: String) -> Leaf {
    Leaf { kind, text, whole: false, any_case: false, id_like: false }
}

/// A `Double`'s text as a number: `1.5`, `42` for `42.0`, `NaN`, `Infinity`.
fn double_text(written: &str) -> String {
    js_number_text(string_to_number(written))
}

fn date_leaf(value: &JsonObject) -> Option<Leaf> {
    let milliseconds = date_milliseconds(&Json::Object(value.clone()))?;
    let time = string_to_number(&milliseconds);
    if !time.is_finite() {
        return None;
    }
    iso_string(time).map(|text| Leaf { any_case: true, ..leaf(MatchKind::Date, text) })
}

/// The part of a text from one character to another, as `slice` cuts it (the hexadecimal digits are ASCII).
fn part(text: &str, from: usize, to: Option<usize>) -> String {
    let characters: Vec<char> = text.chars().collect();
    let end = to.unwrap_or(characters.len()).min(characters.len());
    characters.get(from.min(end)..end).map(|slice| slice.iter().collect()).unwrap_or_default()
}

/// The hexadecimal digits of a UUID with its dashes, lower case: `3f2b8c1e-5d4a-4e7b-9c6f-1a2b3c4d5e6f`.
fn uuid_text(hex: &str) -> String {
    format!(
        "{}-{}-{}-{}-{}",
        part(hex, 0, Some(8)),
        part(hex, 8, Some(12)),
        part(hex, 12, Some(16)),
        part(hex, 16, Some(20)),
        part(hex, 20, None)
    )
}

fn uuid_leaf(text: String) -> Leaf {
    Leaf { any_case: true, id_like: true, ..leaf(MatchKind::Uuid, text) }
}

/// `Number.parseInt(text, 16)`: the leading hexadecimal digits after spaces, a sign and `0x`; `None` for `NaN`.
fn parse_hex_int(text: &str) -> Option<f64> {
    let trimmed = text.trim_start_matches(is_js_space);
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let digits = unsigned.strip_prefix("0x").or_else(|| unsigned.strip_prefix("0X")).unwrap_or(unsigned);
    let value = digits
        .chars()
        .map_while(|character| character.to_digit(16))
        .fold(None, |sum: Option<f64>, digit| Some(sum.unwrap_or(0.0) * 16.0 + f64::from(digit)))?;
    Some(if negative { -value } else { value })
}

fn binary_leaf(value: &JsonObject) -> Option<Leaf> {
    if let Some(Json::String(uuid)) = value.get("$uuid") {
        return Some(uuid_leaf(uuid_text(&uuid.replace('-', "").to_lowercase())));
    }
    let binary = value.get("$binary");
    let sub_type = object_field(binary, "subType");
    let bytes = match object_field(binary, "base64") {
        Some(Json::String(base64)) => bytes_of_base64(base64),
        _ => None,
    };
    let Some(Json::String(sub_type)) = sub_type else {
        return None;
    };
    match bytes {
        Some(bytes) if parse_hex_int(sub_type) == Some(4.0) && bytes.len() == 16 => {
            Some(uuid_leaf(uuid_text(&hex_of_bytes(&bytes))))
        }
        _ => None,
    }
}

fn number_leaf(text: String) -> Leaf {
    Leaf { whole: true, ..leaf(MatchKind::Number, text) }
}

fn text_of(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        _ => String::new(),
    }
}

fn typed_leaf(value: &JsonObject) -> Option<Leaf> {
    match wrapper_type(value)? {
        BsonType::ObjectId => Some(Leaf {
            any_case: true,
            id_like: true,
            ..leaf(MatchKind::ObjectId, text_of(value.get("$oid")).to_lowercase())
        }),
        BsonType::Int => Some(number_leaf(text_of(value.get("$numberInt")))),
        BsonType::Long => Some(number_leaf(text_of(value.get("$numberLong")))),
        BsonType::Double => Some(number_leaf(double_text(&text_of(value.get("$numberDouble"))))),
        BsonType::Decimal => Some(number_leaf(text_of(value.get("$numberDecimal")))),
        BsonType::Date => date_leaf(value),
        BsonType::BinData => binary_leaf(value),
        BsonType::Regex => {
            Some(leaf(MatchKind::Regex, text_of(object_field(value.get("$regularExpression"), "pattern"))))
        }
        BsonType::Javascript | BsonType::JavascriptWithScope => {
            Some(leaf(MatchKind::Code, text_of(value.get("$code"))))
        }
        BsonType::Symbol => Some(leaf(MatchKind::String, text_of(value.get("$symbol")))),
        // Null, MinKey, MaxKey, a timestamp and the like never match; a document is visited, not matched.
        BsonType::Array
        | BsonType::Bool
        | BsonType::DbPointer
        | BsonType::MaxKey
        | BsonType::MinKey
        | BsonType::Null
        | BsonType::Object
        | BsonType::String
        | BsonType::Timestamp
        | BsonType::Undefined => None,
    }
}

/// The text a value is matched on; `None` for a sub-document, an array, or a value never matched.
#[must_use]
pub fn leaf_of(value: &Json) -> Option<Leaf> {
    match value {
        Json::String(text) => Some(leaf(MatchKind::String, text.clone())),
        Json::Bool(flag) => Some(Leaf { whole: true, ..leaf(MatchKind::Boolean, flag.to_string()) }),
        Json::Number(number) => Some(number_leaf(js_number_text(number.as_f64().unwrap_or(f64::NAN)))),
        _ => json_object(Some(value)).and_then(typed_leaf),
    }
}
