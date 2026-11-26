//! Ported from `src/features/relation/model/values.ts`
//! Values that can be references, as canonical Extended JSON: which type they are looked up as, the key two values
//! share when MongoDB finds one with the other (numbers of every BSON type alike), DBRefs, and values once each.

use crate::query::mongosh::ejson::{BsonType, JsonObject, bson_type, json_object, object_field};
use crate::relation::types::ReferenceType;
use datardo_shared::js::json_text;
use datardo_shared::js::string_to_number;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use std::collections::HashSet;

/// Whether a value is a DBRef: `{ $ref: "users", $id: …, $db?: "crm" }`.
#[must_use]
pub fn is_db_ref(value: Option<&Json>) -> bool {
    db_ref(value).is_some()
}

/// The DBRef a value is, as its object: `$ref` a text, and an `$id`.
#[must_use]
pub fn db_ref(value: Option<&Json>) -> Option<&JsonObject> {
    json_object(value)
        .filter(|object| matches!(object.get("$ref"), Some(Json::String(_))) && object.contains_key("$id"))
}

/// Whether a value is a UUID: a binary of subtype 4.
fn is_uuid(value: &Json) -> bool {
    if matches!(object_field(Some(value), "$uuid"), Some(Json::String(_))) {
        return true;
    }
    let sub_type = object_field(object_field(Some(value), "$binary"), "subType");
    matches!(sub_type, Some(Json::String(text)) if text == "04" || text == "4")
}

/// The type a value is looked up as, or `None` when it cannot be a reference.
#[must_use]
pub fn reference_type_of(value: &Json) -> Option<ReferenceType> {
    match bson_type(value) {
        BsonType::ObjectId => Some(ReferenceType::ObjectId),
        BsonType::String => Some(ReferenceType::String),
        BsonType::Int | BsonType::Long | BsonType::Double | BsonType::Decimal => Some(ReferenceType::Number),
        BsonType::BinData => is_uuid(value).then_some(ReferenceType::Uuid),
        BsonType::Array
        | BsonType::Bool
        | BsonType::Date
        | BsonType::DbPointer
        | BsonType::Javascript
        | BsonType::JavascriptWithScope
        | BsonType::MaxKey
        | BsonType::MinKey
        | BsonType::Null
        | BsonType::Object
        | BsonType::Regex
        | BsonType::Symbol
        | BsonType::Timestamp
        | BsonType::Undefined => None,
    }
}

const NUMBER_KEYS: [&str; 4] = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"];

/// `String(Number(digits))` of the first number wrapper of an object, in the order of [`NUMBER_KEYS`].
fn number_text(value: &JsonObject) -> Option<String> {
    NUMBER_KEYS.iter().find_map(|key| match value.get(*key) {
        Some(Json::String(digits)) => Some(js_number_text(string_to_number(digits))),
        _ => None,
    })
}

/// The key of a value as MongoDB compares it: `NumberInt(7)` and `NumberLong(7)` have the same key.
#[must_use]
pub fn reference_key(value: &Json) -> String {
    if let Json::Number(number) = value {
        return format!("number:{}", js_number_text(number.as_f64().unwrap_or(f64::NAN)));
    }
    if let Json::Object(object) = value {
        if let Some(Json::String(oid)) = object.get("$oid") {
            return format!("objectId:{oid}");
        }
        if let Some(number) = number_text(object) {
            return format!("number:{number}");
        }
    }
    format!("json:{}", json_text(value))
}

/// Whether a value can be a reference: a non-empty string, a finite number of any BSON type, an ObjectId, a UUID.
#[must_use]
pub fn is_reference_value(value: Option<&Json>) -> bool {
    let Some(value) = value else {
        return false;
    };
    match value {
        Json::Null => return false,
        Json::String(text) => return !text.is_empty(),
        Json::Number(number) => return number.as_f64().is_some_and(f64::is_finite),
        _ => {}
    }
    let type_ = reference_type_of(value);
    if let (Some(ReferenceType::Number), Json::Object(object)) = (type_, value) {
        return number_text(object).is_some_and(|text| string_to_number(&text).is_finite());
    }
    type_.is_some_and(|type_| type_ != ReferenceType::String)
}

/// The values once each, in their first order; two values are the same when their Extended JSON is.
#[must_use]
pub fn distinct_values<'a>(values: impl IntoIterator<Item = &'a Json>) -> Vec<Json> {
    let mut seen = HashSet::new();
    values.into_iter().filter(|value| seen.insert(json_text(value))).cloned().collect()
}
