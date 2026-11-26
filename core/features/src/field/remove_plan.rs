//! Ported from `src/features/field/remove-plan.ts`
//! Feature: field.remove-plan
//!
//! The filter and the update of **Remove field…**, for a field and for a field of the elements of an expanded array.

use super::array_guard::{and, no_array_parents};
use super::types::JsonDocument;
use datardo_shared::js::{utf16_length, utf16_slice};
use serde::Serialize;
use serde_json::json;

/// What a removal sends and counts.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RemovePlan {
    /// The documents changed.
    pub filter: JsonDocument,
    /// The `$unset`.
    pub update: JsonDocument,
    /// The documents matching the user's filter that have the field, arrays or not.
    pub reached: JsonDocument,
}

fn one(key: String, value: serde_json::Value) -> JsonDocument {
    let mut document = JsonDocument::new();
    document.insert(key, value);
    document
}

/// Feature: field.remove-plan — `$unset` of `field` (`items.sku`); with `array`, the field path of the expanded array
/// whose elements have it (`items`), removed from every element with `items.$[].sku`.
#[must_use]
pub fn remove_plan(filter: &JsonDocument, field: &str, array: Option<&str>) -> RemovePlan {
    let reached = and(vec![filter.clone(), one(field.to_owned(), json!({ "$exists": true }))]);
    let Some(array) = array else {
        let mut guarded = vec![reached.clone()];
        guarded.extend(no_array_parents(field));
        return RemovePlan { filter: and(guarded), update: one("$unset".to_owned(), json!({ field: "" })), reached };
    };
    #[allow(clippy::cast_precision_loss)]
    let inside = utf16_slice(field, (utf16_length(array) + 1) as f64, utf16_length(field) as f64);
    let mut guarded = vec![reached.clone()];
    guarded.extend(no_array_parents(array));
    // `$[]` fails on a document where the array is not one.
    guarded.push(one(array.to_owned(), json!({ "$type": "array" })));
    RemovePlan {
        filter: and(guarded),
        update: one("$unset".to_owned(), json!({ format!("{array}.$[].{inside}"): "" })),
        reached,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::field::testing::{doc, not_array};

    mod field_remove_plan {
        use super::*;

        #[test]
        fn removes_a_nested_field_where_its_parent_is_not_an_array() {
            let plan = remove_plan(&doc(json!({ "x": 1 })), "a.b", None);
            assert_json(
                &plan.filter,
                &json!({ "$and": [{ "$and": [{ "x": 1 }, { "a.b": { "$exists": true } }] }, not_array("a")] }),
            );
            assert_json(&plan.update, &json!({ "$unset": { "a.b": "" } }));
        }

        #[test]
        fn removes_a_field_from_every_element_of_an_expanded_array() {
            let plan = remove_plan(&doc(json!({})), "items.sku", Some("items"));
            assert_json(
                &plan.filter,
                &json!({ "$and": [{ "items.sku": { "$exists": true } }, { "items": { "$type": "array" } }] }),
            );
            assert_json(&plan.update, &json!({ "$unset": { "items.$[].sku": "" } }));
            assert_json(&plan.reached, &json!({ "items.sku": { "$exists": true } }));
        }

        #[test]
        fn removes_a_deep_field_of_the_elements_of_a_nested_array_its_parent_not_an_array() {
            let plan = remove_plan(&doc(json!({})), "order.items.meta.sku", Some("order.items"));
            assert_json(&plan.update, &json!({ "$unset": { "order.items.$[].meta.sku": "" } }));
            assert_json(
                &plan.filter,
                &json!({
                    "$and": [
                        { "order.items.meta.sku": { "$exists": true } },
                        not_array("order"),
                        { "order.items": { "$type": "array" } }
                    ]
                }),
            );
        }

        #[test]
        fn removes_a_top_level_field_with_no_guard_null_values_included() {
            let plan = remove_plan(&doc(json!({})), "tmp", None);
            assert_json(&plan.filter, &json!({ "tmp": { "$exists": true } }));
            assert_json(&plan.update, &json!({ "$unset": { "tmp": "" } }));
        }
    }
}
