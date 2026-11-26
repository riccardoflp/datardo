//! Ported from `src/features/schema/types.ts`
//! What the schema area decides from and gives: the BSON types of values given as canonical Extended JSON, and the
//! summary of a sample (`schema.analyze`): its fields, their types, their values and ranges, their nested fields.

use datardo_shared::js;
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};

/// The BSON types an analysis tells apart, by the names `$type` takes.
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
}

/// A document of Extended JSON.
pub type JsonDocument = JsonObject;

/// Whether a value is a document of Extended JSON (not an array, not null).
#[must_use]
pub fn is_json_document(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Object(_)))
}

/// The BSON type of the key of a value of a BSON type in Extended JSON.
fn wrapper_type(key: &str) -> Option<BsonType> {
    Some(match key {
        "$oid" => BsonType::ObjectId,
        "$date" => BsonType::Date,
        "$numberInt" => BsonType::Int,
        "$numberDouble" => BsonType::Double,
        "$numberLong" => BsonType::Long,
        "$numberDecimal" => BsonType::Decimal,
        "$binary" | "$uuid" => BsonType::BinData,
        "$regularExpression" => BsonType::Regex,
        "$timestamp" => BsonType::Timestamp,
        "$code" => BsonType::Javascript,
        "$symbol" => BsonType::Symbol,
        "$minKey" => BsonType::MinKey,
        "$maxKey" => BsonType::MaxKey,
        "$undefined" => BsonType::Undefined,
        "$dbPointer" => BsonType::DbPointer,
        _ => return None,
    })
}

/// The key of a value of a BSON type in Extended JSON (`$date`, `$oid`), or `None` for any other value.
#[must_use]
pub fn wrapper_key(value: Option<&Json>) -> Option<&str> {
    let Some(Json::Object(object)) = value else {
        return None;
    };
    let first = object.keys().next()?;
    (wrapper_type(first).is_some() && (object.len() == 1 || first == "$code")).then_some(first.as_str())
}

/// The BSON type of a value of canonical Extended JSON; a number of plain JSON is an `int` when whole. `None` is
/// `undefined`.
#[must_use]
pub fn bson_type_of(value: Option<&Json>) -> BsonType {
    match value {
        None => BsonType::Undefined,
        Some(Json::Null) => BsonType::Null,
        Some(Json::Array(_)) => BsonType::Array,
        Some(Json::String(_)) => BsonType::String,
        Some(Json::Bool(_)) => BsonType::Bool,
        Some(Json::Number(number)) => {
            if number.as_f64().is_some_and(|each| each.is_finite() && each.fract() == 0.0) {
                BsonType::Int
            } else {
                BsonType::Double
            }
        }
        Some(Json::Object(_)) => wrapper_key(value).and_then(wrapper_type).unwrap_or(BsonType::Object),
    }
}

/// Whether the distinct values of a type are counted.
#[must_use]
pub fn is_value_type(type_: BsonType) -> bool {
    matches!(
        type_,
        BsonType::String
            | BsonType::Int
            | BsonType::Double
            | BsonType::Long
            | BsonType::Decimal
            | BsonType::Bool
            | BsonType::Date
            | BsonType::ObjectId
    )
}

/// Whether a type is a number type.
#[must_use]
pub fn is_number_type(type_: BsonType) -> bool {
    matches!(type_, BsonType::Int | BsonType::Double | BsonType::Long | BsonType::Decimal)
}

/// A number or a date as a number of JavaScript (a date as its milliseconds); `None` for any other value.
#[must_use]
pub fn number_of_value(value: &Json, type_: BsonType) -> Option<f64> {
    let object = match value {
        Json::Number(number) => return Some(number.as_f64().unwrap_or(f64::NAN)),
        Json::Object(object) => object,
        _ => return None,
    };
    if is_number_type(type_) {
        return Some(js::json_to_number(object.values().next()));
    }
    if type_ != BsonType::Date {
        return None;
    }
    Some(match object.get("$date") {
        Some(Json::String(text)) => js::date_parse(text),
        Some(Json::Object(inner)) => js::json_to_number(inner.get("$numberLong")),
        inner => js::json_to_number(inner),
    })
}

/// A value and how many times it was seen. The value is canonical Extended JSON, its type kept.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueCount {
    /// The value.
    pub value: Json,
    /// How many times it was seen.
    pub count: u64,
}

/// A range of a histogram: `from` included, `to` excluded, as values of the type (a date is a date).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueRange {
    /// The first bound, included.
    pub from: Json,
    /// The last bound, excluded.
    pub to: Json,
    /// The values in it.
    pub count: u64,
}

/// The smallest, the largest and the average of lengths.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Extent {
    /// The smallest.
    #[serde(serialize_with = "serialize_js_number")]
    pub smallest: f64,
    /// The largest.
    #[serde(serialize_with = "serialize_js_number")]
    pub largest: f64,
    /// The average, to one decimal.
    #[serde(serialize_with = "serialize_js_number")]
    pub average: f64,
}

/// What a type has beyond what the Schema section shows, asked by `transfer.generate`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct TypeDetails {
    /// Every distinct value with its count, the most frequent first, when there are at most 200 in 50,000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<ValueCount>>,
    /// Strings: their length in characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub characters: Option<Extent>,
    /// `double` and `decimal`: the most digits after the decimal point, at most 15.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u32>,
    /// Dates: whether all are at midnight UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midnight: Option<bool>,
    /// Arrays: the 20 most frequent lengths with their counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Vec<ValueCount>>,
    /// The other types: the first value seen, a binary value cut to 256 characters of base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Json>,
}

/// One type of a field: how many values have it, and what is known of them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TypeSummary {
    /// The type.
    #[serde(rename = "type")]
    pub type_: BsonType,
    /// The values of this type.
    pub count: u64,
    /// The distinct values counted, at most 1,000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distinct: Option<u64>,
    /// Whether values were seen after the thousandth distinct one, and not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<bool>,
    /// Numbers and dates: the smallest value, `NaN` apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smallest: Option<Json>,
    /// Numbers and dates: the largest value, `NaN` apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest: Option<Json>,
    /// Numbers and dates with more than 10 distinct values: the ranges of `schema.histogram`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranges: Option<Vec<ValueRange>>,
    /// The other value types: the 10 most frequent values, the most frequent first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<ValueCount>>,
    /// Arrays: the smallest, the largest and the average length, to one decimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lengths: Option<Extent>,
    /// Arrays: their elements, described as one field named `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elements: Option<Box<FieldSummary>>,
    /// Only when asked with details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<TypeDetails>,
}

/// One field of the sample, or of the object values of a field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSummary {
    /// Its name.
    pub name: String,
    /// The path a filter uses: `items.sku`; the elements of an array have the path of the array.
    pub path: String,
    /// The path as shown, with `[]` after each array: `items[].sku`.
    pub label: String,
    /// The objects that could have it: the documents, for a field of the documents.
    pub of: u64,
    /// The values present, `null` included.
    pub count: u64,
    /// The most frequent first; with the same count, the first seen first.
    pub types: Vec<TypeSummary>,
    /// The fields of its object values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldSummary>>,
    /// Whether its objects had more than 500 different names, the others skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_fields: Option<bool>,
}

/// What `schema.analyze` gives: the number of documents analyzed and their fields.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaSummary {
    /// The documents analyzed.
    pub analyzed: u64,
    /// Their fields.
    pub fields: Vec<FieldSummary>,
    /// Whether the documents had more than 500 different names, the others skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_fields: Option<bool>,
}

/// The fields shown under a field: those of its object values, then those of the objects in its arrays.
#[must_use]
pub fn nested_fields(field: &FieldSummary) -> Vec<&FieldSummary> {
    let own = field.fields.iter().flatten();
    let of_elements = field
        .types
        .iter()
        .flat_map(|type_| type_.elements.iter().flat_map(|elements| elements.fields.iter().flatten()));
    own.chain(of_elements).collect()
}
