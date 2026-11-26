//! Ported from `src/features/table/matching/order.ts`
//! The order of values as MongoDB compares them (`table.match`): the type brackets first, then the values within a
//! bracket. Numbers are compared across `Int32`, `Int64` and `Double` exactly, an `Int64` beyond 2⁵³ too; a
//! `Decimal128` as a JavaScript number. Strings by code point, which is the order of their UTF-8 bytes. Values are
//! canonical Extended JSON; a field that is not there is `missing` (`None`), equal to `null`.
//!
//! What threw in TypeScript while a value was compared (a whole number that is not one) is [`Unreadable`]: the
//! predicate of the document then fails, and the document does not match.

use crate::js_like::json_text;
use crate::query::mongosh::ejson::{
    BsonType, bson_type, bytes_of_base64, bytes_of_hex, date_milliseconds, js_entries, js_string_to_number,
    js_to_number, object_field, text_of_json,
};
use datardo_shared::json::{Json, JsonObject};
use std::cmp::Ordering;

/// A value found at a path, or `None` for a field that is not there (`missing`).
pub type Found<'a> = Option<&'a Json>;

/// A field that is not there.
pub const MISSING: Found<'static> = None;

/// A value of a form the predicate does not expect: what a `RangeError` was in TypeScript. The document does not
/// match.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Unreadable;

/// A number, exactly when it is whole (`Int32`, `Int64`, a whole JSON number), as a double otherwise.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Numeric {
    /// A whole number, exactly.
    Whole(i128),
    /// Any other number, as a double.
    Double(f64),
}

/// The type of a found value; `None` for `missing`.
#[must_use]
pub fn type_of(value: Found<'_>) -> Option<BsonType> {
    value.map(bson_type)
}

/// The digits of an integer's text; [`Unreadable`] for a text that is not one (the predicate then fails).
fn whole_of(text: &str) -> Result<i128, Unreadable> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Unreadable);
    }
    text.parse::<i128>().map_err(|_| Unreadable)
}

/// 2¹²⁷, the first double beyond the whole numbers held exactly.
const WHOLE_LIMIT: f64 = 170_141_183_460_469_231_731_687_303_715_884_105_728.0;

/// A double held as a whole number when it is one and fits; beyond 2¹²⁷ as the double, which compares the same.
fn numeric_of_double(value: f64) -> Numeric {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < WHOLE_LIMIT {
        #[allow(clippy::cast_possible_truncation, reason = "a whole number below 2¹²⁷")]
        let whole = value as i128;
        Numeric::Whole(whole)
    } else {
        Numeric::Double(value)
    }
}

/// The number a numeric value holds, or `None` when it is not a number.
///
/// # Errors
/// [`Unreadable`] for an `Int32` or `Int64` whose text is not a whole number.
pub fn numeric_of(value: Found<'_>) -> Result<Option<Numeric>, Unreadable> {
    let Some(value) = value else {
        return Ok(None);
    };
    if let Json::Number(number) = value {
        return Ok(Some(numeric_of_double(number.as_f64().unwrap_or(f64::NAN))));
    }
    let written = match value {
        Json::Object(object) => text_of_json(js_entries(object).first().map(|(_, inner)| *inner), ""),
        _ => String::new(),
    };
    match bson_type(value) {
        BsonType::Int | BsonType::Long => Ok(Some(Numeric::Whole(whole_of(&written)?))),
        BsonType::Double | BsonType::Decimal => Ok(Some(Numeric::Double(js_string_to_number(&written)))),
        _ => Ok(None),
    }
}

fn sign_of(ordering: Ordering) -> i32 {
    match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// The sign of a difference of doubles; `NaN` is 0.
fn sign(difference: f64) -> i32 {
    if difference < 0.0 {
        -1
    } else if difference > 0.0 {
        1
    } else {
        0
    }
}

/// Two doubles: `NaN` equals `NaN` and sorts before every other number.
fn compare_doubles(first: f64, second: f64) -> i32 {
    if first.is_nan() || second.is_nan() {
        return i32::from(second.is_nan()) - i32::from(first.is_nan());
    }
    sign(first - second)
}

/// A whole number with a double, exactly: a double that is not whole lies between two integers.
fn compare_whole_double(whole: i128, double: f64) -> i32 {
    if double.is_nan() {
        return 1;
    }
    if !double.is_finite() {
        return if double > 0.0 { -1 } else { 1 };
    }
    if double.abs() >= WHOLE_LIMIT {
        // Beyond every whole number an `i128` holds.
        return if double > 0.0 { -1 } else { 1 };
    }
    #[allow(clippy::cast_possible_truncation, reason = "a finite double below 2¹²⁷, its floor taken")]
    let floor = double.floor() as i128;
    if double.fract() == 0.0 {
        return sign_of(whole.cmp(&floor));
    }
    if whole <= floor { -1 } else { 1 }
}

/// Two numbers of any of the four types.
#[must_use]
pub fn compare_numerics(first: Numeric, second: Numeric) -> i32 {
    match (first, second) {
        (Numeric::Whole(left), Numeric::Whole(right)) => sign_of(left.cmp(&right)),
        (Numeric::Double(left), Numeric::Double(right)) => compare_doubles(left, right),
        (Numeric::Whole(left), Numeric::Double(right)) => compare_whole_double(left, right),
        (Numeric::Double(left), Numeric::Whole(right)) => -compare_whole_double(right, left),
    }
}

/// Strings by code point, as MongoDB compares them without a collation: the order of their UTF-8 bytes.
#[must_use]
pub fn compare_strings(first: &str, second: &str) -> i32 {
    sign_of(first.cmp(second))
}

/// Where a type sorts among the types.
fn bracket_of_type(type_: BsonType) -> u8 {
    match type_ {
        BsonType::MinKey => 1,
        BsonType::Undefined | BsonType::Null => 2,
        BsonType::Int | BsonType::Long | BsonType::Double | BsonType::Decimal => 3,
        BsonType::String | BsonType::Symbol => 4,
        BsonType::Object => 5,
        BsonType::Array => 6,
        BsonType::BinData => 7,
        BsonType::ObjectId => 8,
        BsonType::Bool => 9,
        BsonType::Date => 10,
        BsonType::Timestamp => 11,
        BsonType::Regex => 12,
        BsonType::DbPointer => 13,
        BsonType::Javascript => 14,
        BsonType::JavascriptWithScope => 15,
        BsonType::MaxKey => 16,
    }
}

const NULL_BRACKET: u8 = 2;
const NUMBER_BRACKET: u8 = 3;
const STRING_BRACKET: u8 = 4;
const OBJECT_BRACKET: u8 = 5;
const ARRAY_BRACKET: u8 = 6;
const BINARY_BRACKET: u8 = 7;
const OBJECT_ID_BRACKET: u8 = 8;
const BOOL_BRACKET: u8 = 9;
const DATE_BRACKET: u8 = 10;
const TIMESTAMP_BRACKET: u8 = 11;
const REGEX_BRACKET: u8 = 12;

/// Where a value sorts among the types; a missing field is with `null`.
#[must_use]
pub fn bracket_of(value: Found<'_>) -> u8 {
    type_of(value).map_or(NULL_BRACKET, bracket_of_type)
}

fn text_of(value: Found<'_>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        _ => text_of_json(object_field(value, "$symbol"), ""),
    }
}

/// `parseInt(text, 16)`: the hexadecimal digits at the start of the text, after spaces, a sign and `0x`; `NaN` when
/// there are none.
fn parse_hex(text: &str) -> f64 {
    let trimmed = text.trim_start_matches(datardo_shared::text_units::is_js_space);
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let rest = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")).unwrap_or(rest);
    let digits: Vec<u32> = rest.chars().map_while(|each| each.to_digit(16)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = digits.into_iter().fold(0.0, |total, digit| total * 16.0 + f64::from(digit));
    if negative { -value } else { value }
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes of a binary, with its subtype: compared by length, then subtype, then bytes.
fn binary_key(value: &Json) -> (f64, f64, String) {
    if let Some(Json::String(uuid)) = object_field(Some(value), "$uuid") {
        let digits = uuid.replace('-', "");
        let length = bytes_of_hex(&digits).map_or(0, |bytes| bytes.len());
        return (length as f64, 4.0, digits.to_lowercase());
    }
    let inner = object_field(Some(value), "$binary");
    let bytes = bytes_of_base64(&text_of_json(object_field(inner, "base64"), "")).unwrap_or_default();
    (bytes.len() as f64, parse_hex(&text_of_json(object_field(inner, "subType"), "0")), hex_of(&bytes))
}

fn or_else(first: i32, then: impl FnOnce() -> i32) -> i32 {
    if first == 0 { then() } else { first }
}

fn compare_binaries(first: &Json, second: &Json) -> i32 {
    let (left, right) = (binary_key(first), binary_key(second));
    or_else(sign(left.0 - right.0), || or_else(sign(left.1 - right.1), || compare_strings(&left.2, &right.2)))
}

fn date_of(value: &Json) -> Result<i128, Unreadable> {
    whole_of(&date_milliseconds(value).unwrap_or_default())
}

fn compare_timestamps(first: &Json, second: &Json) -> i32 {
    let part = |value: &Json, name: &str| js_to_number(object_field(object_field(Some(value), "$timestamp"), name));
    or_else(sign(part(first, "t") - part(second, "t")), || sign(part(first, "i") - part(second, "i")))
}

fn compare_regexes(first: &Json, second: &Json) -> i32 {
    let part = |value: &Json, name: &str| {
        text_of_json(object_field(object_field(Some(value), "$regularExpression"), name), "")
    };
    or_else(compare_strings(&part(first, "pattern"), &part(second, "pattern")), || {
        compare_strings(&part(first, "options"), &part(second, "options"))
    })
}

/// Two sub-documents, field by field: the type of the values, then the names, then the values.
fn compare_documents(first: &JsonObject, second: &JsonObject) -> Result<i32, Unreadable> {
    let (left, right) = (js_entries(first), js_entries(second));
    for ((left_name, left_value), (right_name, right_value)) in left.iter().zip(right.iter()) {
        let (left_value, right_value) = (Some(*left_value), Some(*right_value));
        let mut difference = i32::from(bracket_of(left_value)) - i32::from(bracket_of(right_value));
        difference = difference.signum();
        if difference == 0 {
            difference = compare_strings(left_name, right_name);
        }
        if difference == 0 {
            difference = compare_in_order(left_value, right_value)?;
        }
        if difference != 0 {
            return Ok(difference);
        }
    }
    Ok(sign_of(left.len().cmp(&right.len())))
}

fn compare_arrays(first: &[Json], second: &[Json]) -> Result<i32, Unreadable> {
    for (left, right) in first.iter().zip(second.iter()) {
        let difference = compare_in_order(Some(left), Some(right))?;
        if difference != 0 {
            return Ok(difference);
        }
    }
    Ok(sign_of(first.len().cmp(&second.len())))
}

/// `undefined` sorts before `null`, which a missing field equals.
fn compare_nulls(first: Found<'_>, second: Found<'_>) -> i32 {
    i32::from(type_of(first) != Some(BsonType::Undefined)) - i32::from(type_of(second) != Some(BsonType::Undefined))
}

fn compare_objects(bracket: u8, first: &Json, second: &Json) -> Result<i32, Unreadable> {
    match (bracket, first, second) {
        (OBJECT_BRACKET, Json::Object(left), Json::Object(right)) => compare_documents(left, right),
        (ARRAY_BRACKET, Json::Array(left), Json::Array(right)) => compare_arrays(left, right),
        (BINARY_BRACKET, _, _) => Ok(compare_binaries(first, second)),
        (OBJECT_ID_BRACKET, _, _) => Ok(compare_strings(
            &text_of_json(object_field(Some(first), "$oid"), "").to_lowercase(),
            &text_of_json(object_field(Some(second), "$oid"), "").to_lowercase(),
        )),
        (DATE_BRACKET, _, _) => Ok(sign_of(date_of(first)?.cmp(&date_of(second)?))),
        (TIMESTAMP_BRACKET, _, _) => Ok(compare_timestamps(first, second)),
        (REGEX_BRACKET, _, _) => Ok(compare_regexes(first, second)),
        _ => Ok(compare_strings(&json_text(first), &json_text(second))),
    }
}

fn compare_within(bracket: u8, first: Found<'_>, second: Found<'_>) -> Result<i32, Unreadable> {
    match bracket {
        1 | 16 => Ok(0),
        NULL_BRACKET => Ok(compare_nulls(first, second)),
        NUMBER_BRACKET => match (numeric_of(first)?, numeric_of(second)?) {
            (Some(left), Some(right)) => Ok(compare_numerics(left, right)),
            _ => Err(Unreadable),
        },
        STRING_BRACKET => Ok(compare_strings(&text_of(first), &text_of(second))),
        BOOL_BRACKET => {
            let flag = |value: Found<'_>| i32::from(value == Some(&Json::Bool(true)));
            Ok(flag(first) - flag(second))
        }
        _ => match (first, second) {
            (Some(left), Some(right)) => compare_objects(bracket, left, right),
            _ => Err(Unreadable),
        },
    }
}

/// The whole order, types first: for the fields of sub-documents and the elements of arrays.
///
/// # Errors
/// [`Unreadable`] for a value of a form the order does not expect.
pub fn compare_in_order(first: Found<'_>, second: Found<'_>) -> Result<i32, Unreadable> {
    let (left, right) = (bracket_of(first), bracket_of(second));
    if left == right { compare_within(left, first, second) } else { Ok(sign_of(left.cmp(&right))) }
}

/// -1, 0 or 1 for two values of the same type bracket; `None` for two others, which never compare.
///
/// # Errors
/// [`Unreadable`] for a value of a form the order does not expect.
pub fn compare_values(first: Found<'_>, second: Found<'_>) -> Result<Option<i32>, Unreadable> {
    let bracket = bracket_of(first);
    if bracket == bracket_of(second) { compare_within(bracket, first, second).map(Some) } else { Ok(None) }
}

/// Equal as `$eq`: the same bracket and value; numbers across their types; `null` and a missing field.
///
/// # Errors
/// [`Unreadable`] for a value of a form the order does not expect.
pub fn equal_values(first: Found<'_>, second: Found<'_>) -> Result<bool, Unreadable> {
    Ok(compare_values(first, second)? == Some(0))
}

/// The elements of a found value that is an array.
#[must_use]
pub fn array_found<'a>(value: Found<'a>) -> Option<&'a [Json]> {
    match value {
        Some(Json::Array(items)) => Some(items),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_numbers_exactly_and_strings_by_code_point() {
        let long = json!({ "$numberLong": "9007199254740993" });
        let double = json!({ "$numberDouble": "9007199254740992" });
        assert_eq!(compare_values(Some(&long), Some(&double)), Ok(Some(1)));
        assert_eq!(compare_values(Some(&json!("a")), Some(&json!(1))), Ok(None));
        assert_eq!(compare_strings("\u{fffd}", "😀"), -1);
        assert_eq!(compare_numerics(Numeric::Whole(3), Numeric::Double(2.5)), 1);
        assert_eq!(compare_numerics(Numeric::Double(f64::NAN), Numeric::Whole(1)), -1);
        assert!(equal_values(None, Some(&Json::Null)).unwrap());
        assert_eq!(numeric_of(Some(&json!({ "$numberLong": "twelve" }))), Err(Unreadable));
    }
}
