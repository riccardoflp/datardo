//! Ported from `src/features/transfer/generate/analysis.ts`
//! The schema analysis that generated documents imitate, as `schema.analyze` gives it (with details or without): values
//! in it (top values, minimum, maximum, bins) are relaxed Extended JSON, as in Mongoster's `src/shared/schema.ts`. Until
//! that card is in the code these types are its contract here, and must stay the same as its output.
//!
//! The TypeScript read an analysis without checking more than `sampled` and `fields`; here every field but those
//! takes its default when it is missing, and a type the analysis does not name is [`BsonType::Other`].

use super::strings::Lengths;
use crate::transfer::types::is_plain_object;
use crate::transfer::values::canonical::{double_text, iso_milliseconds};
use datardo_shared::js::{js_entries, js_number_text, json_to_number};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The BSON types of `schema.analyze`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum BsonType {
    String,
    Int,
    Double,
    Long,
    Decimal,
    Bool,
    Date,
    ObjectId,
    Null,
    Object,
    Array,
    BinData,
    Regex,
    Timestamp,
    Javascript,
    Symbol,
    MinKey,
    MaxKey,
    Undefined,
    DbPointer,
    /// A name the analysis gives that is none of these, read as a type without a plan of its own (written `other`).
    #[serde(other)]
    Other,
}

/// A value seen, with how many times.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueCount {
    /// The value, relaxed Extended JSON.
    #[serde(default)]
    pub value: Json,
    /// How many times.
    #[serde(default, serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// A bin of a histogram of numbers or dates.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bin {
    /// Where it starts.
    #[serde(default)]
    pub from: Json,
    /// Where it ends.
    #[serde(default)]
    pub to: Json,
    /// How many values are in it.
    #[serde(default, serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// What the details of an analysis add to a type.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeDetails {
    /// Every value seen, when they are few.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<ValueCount>>,
    /// The lengths of the strings seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<Lengths>,
    /// The most decimals of the numbers seen.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_number")]
    pub decimals: Option<f64>,
    /// Every date seen was at UTC midnight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_only: Option<bool>,
    /// The lengths of the arrays seen, with how many times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Vec<ValueCount>>,
    /// A value seen (`null` is one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Json>,
}

/// One type of a field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeSchema {
    /// The type.
    #[serde(rename = "type")]
    pub type_: BsonType,
    /// How many values of the field are of it.
    #[serde(default, serialize_with = "serialize_js_number")]
    pub count: f64,
    /// The most frequent values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<Vec<ValueCount>>,
    /// How many distinct values.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_number")]
    pub distinct: Option<f64>,
    /// Whether the count of distinct values stopped at its limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct_capped: Option<bool>,
    /// The smallest value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Json>,
    /// The largest value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Json>,
    /// The histogram.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bins: Option<Vec<Bin>>,
    /// The lengths of the arrays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Lengths>,
    /// The elements of the arrays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elements: Option<Box<FieldSchema>>,
    /// The details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<TypeDetails>,
}

/// A field: in how many of how many documents it is, its types, its fields.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldSchema {
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// Its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Its label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// In how many documents it is.
    #[serde(default, serialize_with = "serialize_js_number")]
    pub count: f64,
    /// Of how many.
    #[serde(default, serialize_with = "serialize_js_number")]
    pub of: f64,
    /// Its types, the most frequent first.
    #[serde(default)]
    pub types: Vec<TypeSchema>,
    /// The fields of its objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldSchema>>,
}

/// An analysis: how many documents, and their fields.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SchemaSummary {
    /// How many documents were analyzed.
    #[serde(serialize_with = "serialize_js_number")]
    pub sampled: f64,
    /// Their fields.
    pub fields: Vec<FieldSchema>,
}

#[allow(clippy::ref_option)]
fn serialize_opt_number<S: serde::Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    datardo_shared::js::serialize_opt_js_number(number, serializer)
}

/// The most decimals of a `Double` that are kept as seen (Mongoster's `MAX_DECIMALS`).
pub const MOST_DECIMALS: f64 = 15.0;

/// Every value of the type, with its count: from the details, or the top values when they are all of them.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn pool_of(type_: &TypeSchema) -> Option<&[ValueCount]> {
    if let Some(values) = type_.details.as_ref().and_then(|details| details.values.as_deref()) {
        return Some(values);
    }
    let top = type_.top.as_deref()?;
    (type_.distinct_capped != Some(true) && type_.distinct == Some(top.len() as f64)).then_some(top)
}

/// A number or a date (in milliseconds) of the analysis, as a number; `NaN` may come out, as `Number` gives it.
#[must_use]
pub fn to_number(value: &Json) -> Option<f64> {
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    let object = value.as_object()?;
    if let Some(date) = object.get("$date") {
        if let Some(date_object) = date.as_object() {
            return Some(json_to_number(date_object.get("$numberLong")));
        }
        return match date {
            Json::String(text) => iso_milliseconds(text),
            other => Some(json_to_number(Some(other))),
        };
    }
    let number = json_to_number(js_entries(object).first().map(|(_, inner)| *inner));
    if number.is_nan() { None } else { Some(number) }
}

/// [`to_number`] of a value that may be missing.
#[must_use]
pub fn to_number_of(value: Option<&Json>) -> Option<f64> {
    value.and_then(to_number)
}

/// A value of the analysis (relaxed Extended JSON) as canonical Extended JSON of its BSON type.
#[must_use]
pub fn canonical_of(value: &Json, type_: BsonType) -> Json {
    if let Some(object) = value.as_object() {
        if type_ == BsonType::Date
            && let Some(Json::String(date)) = object.get("$date")
        {
            return json!({ "$date": { "$numberLong": js_number_text(iso_milliseconds(date).unwrap_or(0.0)) } });
        }
        return value.clone();
    }
    let Some(number) = value.as_f64() else {
        return value.clone();
    };
    match type_ {
        BsonType::Int => json!({ "$numberInt": js_number_text(number) }),
        BsonType::Long => json!({ "$numberLong": js_number_text(number) }),
        BsonType::Decimal => json!({ "$numberDecimal": js_number_text(number) }),
        BsonType::Double => json!({ "$numberDouble": double_text(number) }),
        _ => value.clone(),
    }
}

/// Whether a value is an analysis: `sampled` and `fields`.
#[must_use]
pub fn is_schema_summary(value: &Json) -> bool {
    is_plain_object(value)
        && value.get("sampled").is_some_and(Json::is_number)
        && value.get("fields").is_some_and(Json::is_array)
}
