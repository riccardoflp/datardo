//! Ported from `src/features/field/convert-plan.ts`
//! Feature: field.convert-plan
//!
//! The filter and the update pipeline of **Convert type…**, and the types it offers. A value that cannot be converted
//! keeps its value and type; null and arrays are left as they are.

use super::array_guard::{and, no_array_parents};
use super::types::JsonDocument;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The types **Convert type…** offers, as `$convert` names them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum ConvertType {
    String,
    Int,
    Long,
    Double,
    Decimal,
    Bool,
    Date,
    ObjectId,
}

impl ConvertType {
    /// The type as `$convert` names it: `objectId`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Int => "int",
            Self::Long => "long",
            Self::Double => "double",
            Self::Decimal => "decimal",
            Self::Bool => "bool",
            Self::Date => "date",
            Self::ObjectId => "objectId",
        }
    }
}

/// A type offered, with its description.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ConvertTypeChoice {
    /// The type.
    pub type_: ConvertType,
    /// What converting to it does.
    pub description: &'static str,
}

/// Feature: field.convert-plan — the types offered, in this order, with their descriptions.
pub const CONVERT_TYPES: [ConvertTypeChoice; 8] = [
    ConvertTypeChoice {
        type_: ConvertType::String,
        description: "Numbers, dates (ISO), ObjectIds and booleans as text",
    },
    ConvertTypeChoice {
        type_: ConvertType::Int,
        description: "32-bit integer: decimals are truncated, integer text is parsed",
    },
    ConvertTypeChoice {
        type_: ConvertType::Long,
        description: "64-bit integer: decimals are truncated, integer text is parsed, dates become milliseconds",
    },
    ConvertTypeChoice { type_: ConvertType::Double, description: "Floating point number; numeric text is parsed" },
    ConvertTypeChoice {
        type_: ConvertType::Decimal,
        description: "Decimal128, exact decimals; numeric text is parsed",
    },
    ConvertTypeChoice {
        type_: ConvertType::Bool,
        description: "Numbers: 0 is false; any text, even \"false\", is true",
    },
    ConvertTypeChoice {
        type_: ConvertType::Date,
        description: "ISO text (\"2024-03-15\", \"2024-03-15T10:00:00Z\"), milliseconds (long, double), ObjectId",
    },
    ConvertTypeChoice { type_: ConvertType::ObjectId, description: "24 hexadecimal characters" },
];

/// What a conversion sends and counts.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ConvertPlan {
    /// The values to convert; counted again after the write, the values that could not be converted.
    pub filter: JsonDocument,
    /// The update pipeline.
    pub update: Vec<Json>,
    /// The values to convert without the array guard.
    pub reached: JsonDocument,
}

/// The type given, when it is one of [`CONVERT_TYPES`].
#[must_use]
pub fn convert_type_of(value: Option<&Json>) -> Option<ConvertType> {
    let name = value?.as_str()?;
    CONVERT_TYPES.iter().find(|each| each.type_.as_str() == name).map(|each| each.type_)
}

/// The values of `field` not yet of `type`: null and arrays are left as they are.
fn not_yet(field: &str, type_: ConvertType) -> JsonDocument {
    let mut condition = JsonDocument::new();
    condition
        .insert(field.to_owned(), json!({ "$exists": true, "$not": { "$type": [type_.as_str(), "null", "array"] } }));
    condition
}

/// Feature: field.convert-plan — the pipeline update converting `field` to `type` with `$convert`.
#[must_use]
pub fn convert_plan(filter: &JsonDocument, field: &str, type_: ConvertType) -> ConvertPlan {
    let input = format!("${field}");
    let mut guarded = vec![filter.clone()];
    guarded.extend(no_array_parents(field));
    guarded.push(not_yet(field, type_));
    let mut set = JsonDocument::new();
    set.insert(
        field.to_owned(),
        json!({ "$convert": { "input": input, "to": type_.as_str(), "onError": input, "onNull": input } }),
    );
    ConvertPlan {
        filter: and(guarded),
        update: vec![json!({ "$set": set })],
        reached: and(vec![filter.clone(), not_yet(field, type_)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::field::testing::{doc, not_array};

    mod field_convert_plan {
        use super::*;

        #[test]
        fn converts_price_to_decimal_in_the_documents_of_the_filter() {
            let plan = convert_plan(&doc(json!({ "k": 1 })), "price", ConvertType::Decimal);
            let expected = json!({
                "$and": [{ "k": 1 }, { "price": { "$exists": true, "$not": { "$type": ["decimal", "null", "array"] } } }]
            });
            assert_json(&plan.filter, &expected);
            assert_json(&plan.reached, &expected);
        }

        #[test]
        fn guards_the_parent_of_a_nested_field_but_not_in_reached() {
            let plan = convert_plan(&doc(json!({})), "a.b", ConvertType::Int);
            let not_yet = json!({ "a.b": { "$exists": true, "$not": { "$type": ["int", "null", "array"] } } });
            assert_json(&plan.filter, &json!({ "$and": [not_array("a"), not_yet] }));
            assert_json(&plan.reached, &not_yet);
        }

        #[test]
        fn keeps_a_value_that_fails_and_null_with_convert() {
            assert_json(
                &convert_plan(&doc(json!({})), "v", ConvertType::Int).update,
                &json!([{ "$set": { "v": { "$convert": { "input": "$v", "to": "int", "onError": "$v", "onNull": "$v" } } } }]),
            );
        }

        #[test]
        fn offers_the_types_in_the_order_of_the_card_each_with_its_description() {
            let types: Vec<&str> = CONVERT_TYPES.iter().map(|each| each.type_.as_str()).collect();
            assert_eq!(types, ["string", "int", "long", "double", "decimal", "bool", "date", "objectId"]);
            assert_eq!(CONVERT_TYPES[0].description, "Numbers, dates (ISO), ObjectIds and booleans as text");
            assert_eq!(CONVERT_TYPES[5].description, "Numbers: 0 is false; any text, even \"false\", is true");
            assert_eq!(CONVERT_TYPES[7].description, "24 hexadecimal characters");
        }
    }
}
