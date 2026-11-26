//! Ported from `src/features/manage/generate-json-schema.ts`
//! Feature: manage.generate-json-schema
//!
//! The validation rules proposed for a collection without any: the BSON types seen for each field, nested and in
//! arrays, and as required the fields present in every object that could have them. It starts from the summary of a
//! sample that `schema.analyze` gives; [`SampleSummary`] is the part of that summary it reads.

use super::types::JsonDocument;
use datardo_shared::js::js_ordered;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// One BSON type of a field, by the names `$type` takes, with the number of values that have it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampleType {
    /// The name of the type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The values that have it.
    pub count: u64,
    /// Arrays: their elements, described as one field named `[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elements: Option<Box<SampleField>>,
}

/// One field of the sample, or of the object values of a field, as `schema.analyze` summarizes it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampleField {
    /// Its name.
    pub name: String,
    /// The values present, `null` included.
    pub count: u64,
    /// The objects that could have it: the documents, for a field of the documents.
    pub of: u64,
    /// The most frequent first; with the same count, the first seen first.
    pub types: Vec<SampleType>,
    /// The fields of its object values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<SampleField>>,
}

/// The summary of a sample: the number of documents analyzed and their fields.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampleSummary {
    /// The documents analyzed.
    pub analyzed: u64,
    /// Their fields.
    pub fields: Vec<SampleField>,
}

/// The types `$jsonSchema` names differently from `$type`.
fn alias(name: &str) -> &str {
    match name {
        "boolean" => "bool",
        "integer" => "int",
        "number" => "double",
        other => other,
    }
}

fn bson_type_of(types: &[SampleType]) -> Json {
    let mut names: Vec<&str> = Vec::new();
    for type_ in types.iter().filter(|type_| type_.count > 0) {
        let name = alias(&type_.type_);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    match names.as_slice() {
        [name] => Json::from(*name),
        _ => Json::Array(names.into_iter().map(Json::from).collect()),
    }
}

/// `properties` and `required` of the fields of objects: required are those present in every object.
fn object_parts(fields: &[SampleField]) -> JsonDocument {
    let required: Vec<Json> = fields
        .iter()
        .filter(|field| field.of > 0 && field.count >= field.of)
        .map(|field| Json::from(field.name.as_str()))
        .collect();
    let properties: JsonDocument =
        fields.iter().map(|field| (field.name.clone(), Json::Object(field_schema(field)))).collect();
    let mut parts = JsonDocument::new();
    if !required.is_empty() {
        parts.insert("required".to_owned(), Json::Array(required));
    }
    parts.insert("properties".to_owned(), Json::Object(js_ordered(properties)));
    parts
}

/// The schema of one field: its types, the fields of its objects, the elements of its arrays.
fn field_schema(field: &SampleField) -> JsonDocument {
    let fields = field.fields.as_deref().unwrap_or_default();
    let objects = field.types.iter().any(|type_| type_.type_ == "object");
    let elements = field.types.iter().find(|type_| type_.type_ == "array").and_then(|array| array.elements.as_deref());
    let mut schema = JsonDocument::new();
    schema.insert("bsonType".to_owned(), bson_type_of(&field.types));
    if objects && !fields.is_empty() {
        schema.extend(object_parts(fields));
    }
    if let Some(elements) = elements
        && elements.count > 0
        && !elements.types.is_empty()
    {
        schema.insert("items".to_owned(), Json::Object(field_schema(elements)));
    }
    schema
}

/// Feature: manage.generate-json-schema — `{ bsonType: "object", required?, properties }` of a sample's summary. No
/// `additionalProperties`: fields not seen are allowed.
#[must_use]
pub fn json_schema(summary: &SampleSummary) -> JsonDocument {
    let fields: Vec<SampleField> = summary
        .fields
        .iter()
        .map(|field| if field.of > 0 { field.clone() } else { SampleField { of: summary.analyzed, ..field.clone() } })
        .collect();
    let mut schema = JsonDocument::new();
    schema.insert("bsonType".to_owned(), Json::from("object"));
    schema.extend(object_parts(&fields));
    schema
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manage::testing::summary_of;
    use serde_json::json;

    fn schema_of(documents: &Json) -> JsonDocument {
        json_schema(&summary_of(documents.as_array().unwrap()))
    }

    fn int() -> Json {
        json!({ "bsonType": "int" })
    }

    fn string() -> Json {
        json!({ "bsonType": "string" })
    }

    /// The BSON type `$jsonSchema` checks a value against, for the values of these tests.
    fn bson_type(value: &Json) -> &'static str {
        match value {
            Json::Null => "null",
            Json::Array(_) => "array",
            Json::Object(object) => {
                if object.contains_key("$numberLong") {
                    "long"
                } else {
                    "object"
                }
            }
            Json::String(_) => "string",
            Json::Bool(_) => "bool",
            Json::Number(_) => "int",
        }
    }

    /// Whether a value keeps a schema of `bsonType`, `required`, `properties` and `items`, as MongoDB checks them.
    fn keeps(value: &Json, schema: &Json) -> bool {
        let types = match &schema["bsonType"] {
            Json::Array(types) => types.clone(),
            other => vec![other.clone()],
        };
        if !types.contains(&Json::from(bson_type(value))) {
            return false;
        }
        if let Json::Array(items) = value {
            let schema_items = schema.get("items");
            return schema_items.is_none_or(|schema_items| items.iter().all(|item| keeps(item, schema_items)));
        }
        let Json::Object(object) = value else {
            return true;
        };
        if bson_type(value) != "object" {
            return true;
        }
        let required: Vec<Json> = schema.get("required").and_then(Json::as_array).cloned().unwrap_or_default();
        let properties = schema.get("properties").and_then(Json::as_object).cloned().unwrap_or_default();
        required.iter().all(|name| name.as_str().is_some_and(|name| object.contains_key(name)))
            && object.iter().all(|(name, item)| properties.get(name).is_none_or(|schema| keeps(item, schema)))
    }

    fn samples() -> Vec<Json> {
        vec![
            json!([
                { "_id": 1, "name": "a", "age": 3 },
                { "_id": 2, "name": "b", "age": "x" },
                { "_id": 3, "name": null },
            ]),
            json!([
                { "a": { "b": 1, "c": true }, "tags": ["x"] },
                { "a": { "b": 2 }, "tags": [] },
            ]),
            json!([{ "a": 1 }, { "b": 1 }]),
            json!([{ "items": [{ "sku": "x", "qty": 1 }, { "sku": "y" }] }]),
            json!([{ "tags": [] }, { "tags": [] }]),
        ]
    }

    fn sample(index: usize) -> Json {
        samples()[index].clone()
    }

    mod manage_generate_json_schema {
        use super::*;

        #[test]
        fn lists_as_required_the_fields_present_in_every_document_null_counting_as_present_with_their_types() {
            assert_eq!(
                Json::Object(schema_of(&sample(0))),
                json!({
                    "bsonType": "object",
                    "required": ["_id", "name"],
                    "properties": {
                        "_id": int(),
                        "name": { "bsonType": ["string", "null"] },
                        "age": { "bsonType": ["int", "string"] },
                    },
                })
            );
        }

        #[test]
        fn gives_a_field_with_object_values_its_properties_and_required_and_an_array_its_items() {
            assert_eq!(
                Json::Object(schema_of(&sample(1))),
                json!({
                    "bsonType": "object",
                    "required": ["a", "tags"],
                    "properties": {
                        "a": { "bsonType": "object", "required": ["b"], "properties": { "b": int(), "c": { "bsonType": "bool" } } },
                        "tags": { "bsonType": "array", "items": string() },
                    },
                })
            );
        }

        #[test]
        fn has_no_required_when_no_field_is_in_every_document() {
            assert_eq!(
                Json::Object(schema_of(&sample(2))),
                json!({ "bsonType": "object", "properties": { "a": int(), "b": int() } })
            );
        }

        #[test]
        fn describes_the_objects_of_an_array_with_the_fields_present_in_every_element_as_required() {
            assert_eq!(
                Json::Object(schema_of(&sample(3))),
                json!({
                    "bsonType": "object",
                    "required": ["items"],
                    "properties": {
                        "items": {
                            "bsonType": "array",
                            "items": { "bsonType": "object", "required": ["sku"], "properties": { "sku": string(), "qty": int() } },
                        },
                    },
                })
            );
        }

        #[test]
        fn gives_no_items_to_arrays_that_are_always_empty() {
            assert_eq!(
                Json::Object(schema_of(&sample(4))),
                json!({ "bsonType": "object", "required": ["tags"], "properties": { "tags": { "bsonType": "array" } } })
            );
        }

        #[test]
        fn accepts_every_document_of_the_sample_it_was_generated_from() {
            for sample in samples() {
                let schema = Json::Object(schema_of(&sample));
                assert!(sample.as_array().unwrap().iter().all(|document| keeps(document, &schema)));
            }
        }

        #[test]
        fn never_merges_number_long_1_and_1_the_more_frequent_type_first() {
            let long = json!({ "$numberLong": "1" });
            assert_eq!(
                schema_of(&json!([{ "n": long }, { "n": 1 }, { "n": long }]))["properties"],
                json!({ "n": { "bsonType": ["long", "int"] } })
            );
            assert_eq!(
                schema_of(&json!([{ "n": 1 }, { "n": long }, { "n": 2 }]))["properties"],
                json!({ "n": { "bsonType": ["int", "long"] } })
            );
        }

        #[test]
        fn adds_no_additional_properties() {
            let text = datardo_shared::js::json_text(&Json::Object(schema_of(&sample(1))));
            assert!(!text.contains("additionalProperties"));
        }
    }
}
