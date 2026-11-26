//! Ported from `src/features/monitor/parts/ejson.ts`
//! How the Monitor page and the Index advisor read the replies of MongoDB: canonical Extended JSON from the engine
//! (`{ $numberInt: "7" }`, `{ $date: { $numberLong: "…" } }`), and relaxed Extended JSON from the lines of the server
//! log (`7`, `{ $date: "2026-11-17T13:02:11.000Z" }`). Every reader takes both, so that one rule reads a profiler
//! document and a log line alike.
//!
//! The readers take `impl Into<Option<&Json>>`: a value, or a field that may be missing (`undefined` in TypeScript).

use datardo_shared::js::{date_parse, js_number_text, json_text, string_to_number};
use datardo_shared::json::{BYTES_TAG, Json, JsonObject, js_number};
use serde::{Deserialize, Serialize};

/// A JSON object, as a reader of replies sees it.
pub type JsonRecord = JsonObject;

/// Whether a value is an object (not an array, not null, not bytes).
#[must_use]
pub fn is_record<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    record_of(value).is_some()
}

/// The object a value is; `None` where TypeScript reads an empty object.
#[must_use]
pub fn record_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<&'a JsonRecord> {
    let object = value.into()?.as_object()?;
    let is_bytes = object.len() == 1 && object.contains_key(BYTES_TAG);
    if is_bytes { None } else { Some(object) }
}

/// A field of the object a value is: `recordOf(value)[name]`.
#[must_use]
pub fn field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<&'a Json> {
    record_of(value)?.get(name)
}

/// The first of the fields of an object that is there and not `null`: what `a ?? b ?? c` reads.
#[must_use]
pub fn first_present<'a>(record: Option<&'a JsonRecord>, names: &[&str]) -> Option<&'a Json> {
    let record = record?;
    names.iter().find_map(|name| record.get(*name).filter(|value| !value.is_null()))
}

/// The list a value is, or an empty one.
#[must_use]
pub fn list_of<'a>(value: impl Into<Option<&'a Json>>) -> &'a [Json] {
    match value.into() {
        Some(Json::Array(items)) => items,
        _ => &[],
    }
}

/// The keys of canonical Extended JSON that wrap a value of a BSON type.
const WRAPPER_KEYS: [&str; 17] = [
    "$oid",
    "$date",
    "$numberInt",
    "$numberLong",
    "$numberDouble",
    "$numberDecimal",
    "$binary",
    "$regularExpression",
    "$timestamp",
    "$minKey",
    "$maxKey",
    "$symbol",
    "$code",
    "$dbPointer",
    "$undefined",
    "$uuid",
    "$regex",
];

/// Whether a value is a value of a BSON type written as Extended JSON, not a document: `{ $oid: "…" }`.
#[must_use]
pub fn is_typed_value<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    let Some(record) = record_of(value) else {
        return false;
    };
    if record.len() == 2 && record.contains_key("$code") && record.contains_key("$scope") {
        return true;
    }
    if record.len() == 2 && record.contains_key("$regex") && record.contains_key("$options") {
        return true;
    }
    record.len() == 1 && record.keys().next().is_some_and(|first| WRAPPER_KEYS.contains(&first.as_str()))
}

/// Whether a value is a regular expression, in either form of Extended JSON.
#[must_use]
pub fn is_regular_expression<'a>(value: impl Into<Option<&'a Json>>) -> bool {
    let value = value.into();
    is_typed_value(value)
        && record_of(value)
            .is_some_and(|record| record.contains_key("$regularExpression") || record.contains_key("$regex"))
}

/// A number, from a plain number or a number of Extended JSON (`Int32`, `Long`, `Double`, `Decimal128`).
#[must_use]
pub fn number_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<f64> {
    let value = value.into()?;
    if let Json::Number(number) = value {
        return number.as_f64().filter(|number| number.is_finite());
    }
    let written = first_present(record_of(value), &["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"])?;
    let number = string_to_number(written.as_str()?);
    number.is_finite().then_some(number)
}

/// A text, or `None`.
#[must_use]
pub fn text_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<&'a str> {
    value.into()?.as_str()
}

/// A field of an object as text, or `None`.
#[must_use]
pub fn text_field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<&'a str> {
    text_of(field(value, name))
}

/// A field of an object as a number, or `None`.
#[must_use]
pub fn number_field<'a>(value: impl Into<Option<&'a Json>>, name: &str) -> Option<f64> {
    number_of(field(value, name))
}

/// An instant in milliseconds since 1970, from a date of Extended JSON, an ISO text or a number of milliseconds.
#[must_use]
pub fn date_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<f64> {
    let value = value.into()?;
    if let Json::String(text) = value {
        return parsed_date(text);
    }
    let inner = record_of(value)?.get("$date")?;
    match inner {
        Json::String(text) => parsed_date(text),
        _ => number_of(inner),
    }
}

/// `Date.parse` of a text, `None` for `NaN`.
pub fn parsed_date(text: &str) -> Option<f64> {
    Some(date_parse(text)).filter(|time| !time.is_nan())
}

/// The two numbers of a timestamp of Extended JSON: `Timestamp(1763366400, 3)` is `{ t: 1763366400, i: 3 }`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct TimestampParts {
    /// The seconds since 1970.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub t: f64,
    /// The increment.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub i: f64,
}

/// The seconds and the increment of a timestamp, or `None`.
#[must_use]
pub fn timestamp_of<'a>(value: impl Into<Option<&'a Json>>) -> Option<TimestampParts> {
    let inner = field(value, "$timestamp");
    Some(TimestampParts { t: number_field(inner, "t")?, i: number_field(inner, "i")? })
}

/// A whole number of canonical Extended JSON: `{ $numberInt: "1" }`, or a `Long` beyond the range of an Int32.
#[must_use]
pub fn int(value: f64) -> Json {
    let whole = value.trunc();
    if whole.abs() <= 2_147_483_647.0 {
        serde_json::json!({ "$numberInt": js_number_text(whole) })
    } else {
        serde_json::json!({ "$numberLong": js_number_text(whole) })
    }
}

/// A date of canonical Extended JSON.
#[must_use]
pub fn date(milliseconds: f64) -> Json {
    serde_json::json!({ "$date": { "$numberLong": js_number_text(milliseconds.trunc()) } })
}

/// A value with the numbers of Extended JSON written as plain numbers: how index keys and sorts are compared.
#[must_use]
pub fn plain_numbers(value: &Json) -> Json {
    if is_typed_value(value)
        && let Some(number) = number_of(value)
    {
        return js_number(number);
    }
    match value {
        Json::Array(items) => Json::Array(items.iter().map(plain_numbers).collect()),
        Json::Object(record) if is_record(value) && !is_typed_value(value) => {
            Json::Object(record.iter().map(|(key, item)| (key.clone(), plain_numbers(item))).collect())
        }
        _ => value.clone(),
    }
}

/// Whether two values are the same JSON, field order included (`JSON.stringify` of both, `undefined` as `null`).
#[must_use]
pub fn same_json(one: Option<&Json>, other: Option<&Json>) -> bool {
    json_text(one.unwrap_or(&Json::Null)) == json_text(other.unwrap_or(&Json::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_numbers_of_both_forms_of_extended_json() {
        assert_eq!(number_of(&json!(7)), Some(7.0));
        assert_eq!(number_of(&json!({ "$numberLong": "12" })), Some(12.0));
        assert_eq!(number_of(&json!({ "$numberDouble": "Infinity" })), None);
        assert_eq!(number_of(None), None);
    }

    #[test]
    fn reads_dates_as_javascript_does() {
        assert_eq!(date_of(&json!({ "$date": { "$numberLong": "5" } })), Some(5.0));
        assert_eq!(date_of(&json!({ "$date": "2026-11-17T14:00:10Z" })), Some(1_794_924_010_000.0));
        assert_eq!(date_of(&json!("2026-11-17T14:00:10.Z")), None);
    }
}
