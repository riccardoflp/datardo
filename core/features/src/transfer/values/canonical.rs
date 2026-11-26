//! Ported from `src/features/transfer/values/canonical.ts`
//! Relaxed Extended JSON made canonical, as `EJSON.deserialize` then `EJSON.serialize` in canonical mode would: a plain
//! whole number is an `Int32` (an `Int64` beyond 32 bits), another plain number a `Double`, a date written as ISO text
//! is a `$date` of `$numberLong` milliseconds, a `$uuid` is a binary of subtype 4. Every wrapper already canonical
//! stays as it is, so that canonical and relaxed Extended JSON keep their types.

use crate::transfer::text::import_text;
use crate::transfer::types::{is_plain_object, is_wrapper};
use datardo_shared::feature::Failure;
use datardo_shared::js::{base64_encode, date_parse, is_integer, js_entries, js_number_text, to_fixed};
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// How deep a document may nest: MongoDB's own limit, 100 levels (R14.4).
pub const MOST_NESTING: usize = 100;

/// `2 ** 63`, the first whole number beyond an `Int64`.
const BEYOND_INT64: f64 = 9_223_372_036_854_775_808.0;

/// The text of a `Double` in canonical Extended JSON: `42.0`, `1.5`, `-0.0`, `NaN`, `Infinity`.
#[must_use]
pub fn double_text(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0.0".to_owned();
    }
    if is_integer(value) && value.abs() < 1e21 { to_fixed(value, 1) } else { js_number_text(value) }
}

/// A plain number as canonical Extended JSON.
#[must_use]
pub fn number_value(value: f64) -> Json {
    if !is_integer(value) {
        return json!({ "$numberDouble": double_text(value) });
    }
    if (-2_147_483_648.0..2_147_483_648.0).contains(&value) {
        return json!({ "$numberInt": js_number_text(value) });
    }
    if (-BEYOND_INT64..BEYOND_INT64).contains(&value) {
        #[allow(clippy::cast_possible_truncation)]
        let whole = value as i64;
        return json!({ "$numberLong": whole.to_string() });
    }
    json!({ "$numberDouble": double_text(value) })
}

/// Whether a text ends with `T` then digits, colons and dots: a time without a zone.
fn ends_without_zone(text: &str) -> bool {
    let Some(at) = text.rfind('T') else {
        return false;
    };
    let rest = &text[at + 1..];
    !rest.is_empty() && rest.chars().all(|character| character.is_ascii_digit() || character == ':' || character == '.')
}

/// ISO text as milliseconds, read in UTC when it has no zone, as mongosh reads it; `None` when it is not a date.
#[must_use]
pub fn iso_milliseconds(text: &str) -> Option<f64> {
    let milliseconds = if ends_without_zone(text) { date_parse(&format!("{text}Z")) } else { date_parse(text) };
    if milliseconds.is_nan() { None } else { Some(milliseconds) }
}

/// The bytes of the pairs of hexadecimal digits of a text, as `/[0-9a-fA-F]{2}/g` finds them.
fn hex_pairs(hex: &str) -> Vec<u8> {
    let units: Vec<char> = hex.chars().collect();
    let mut bytes = Vec::new();
    let mut index = 0;
    while index + 1 < units.len() {
        match (units[index].to_digit(16), units[index + 1].to_digit(16)) {
            (Some(high), Some(low)) => {
                #[allow(clippy::cast_possible_truncation)]
                bytes.push((high * 16 + low) as u8);
                index += 2;
            }
            _ => index += 1,
        }
    }
    bytes
}

fn base64_of_hex(hex: &str) -> String {
    base64_encode(&hex_pairs(hex))
}

/// A type wrapper made canonical.
fn canonical_wrapper(wrapper: &JsonObject) -> Result<Json, Failure> {
    let entries = js_entries(wrapper);
    let Some((key, inner)) = entries.first() else {
        return Ok(Json::Object(wrapper.clone()));
    };
    if key.as_str() == "$date" {
        let milliseconds = match inner {
            Json::String(text) => iso_milliseconds(text),
            Json::Number(number) => number.as_f64(),
            _ => None,
        };
        let Some(milliseconds) = milliseconds else {
            if let Json::String(text) = inner {
                return Err(Failure::new(format!("Invalid date {text}")));
            }
            return Ok(Json::Object(wrapper.clone()));
        };
        return Ok(json!({ "$date": { "$numberLong": js_number_text(milliseconds.trunc() + 0.0) } }));
    }
    if key.as_str() == "$uuid"
        && let Json::String(text) = inner
    {
        return Ok(json!({ "$binary": { "base64": base64_of_hex(&text.replace('-', "")), "subType": "04" } }));
    }
    Ok(Json::Object(wrapper.clone()))
}

/// A value of relaxed Extended JSON as canonical Extended JSON; nested deeper than [`MOST_NESTING`] fails.
///
/// # Errors
/// When the value nests too deep, or a `$date` holds text that is not a date.
pub fn canonical(value: &Json) -> Result<Json, Failure> {
    canonical_at(value, 0)
}

/// [`canonical`] of a value at a depth.
///
/// # Errors
/// As [`canonical`].
pub fn canonical_at(value: &Json, depth: usize) -> Result<Json, Failure> {
    if depth > MOST_NESTING {
        return Err(Failure::new(import_text::too_deep(MOST_NESTING as f64)));
    }
    match value {
        Json::Number(number) => Ok(number_value(number.as_f64().unwrap_or(f64::NAN))),
        Json::Array(items) => {
            items.iter().map(|item| canonical_at(item, depth + 1)).collect::<Result<_, _>>().map(Json::Array)
        }
        Json::Object(object) if is_wrapper(value) => canonical_wrapper(object),
        Json::Object(object) if is_plain_object(value) => {
            let mut document = JsonObject::new();
            for (key, item) in js_entries(object) {
                document.insert(key.clone(), canonical_at(item, depth + 1)?);
            }
            Ok(Json::Object(document))
        }
        Json::String(_) | Json::Bool(_) | Json::Null => Ok(value.clone()),
        Json::Object(_) => Ok(Json::Null),
    }
}
