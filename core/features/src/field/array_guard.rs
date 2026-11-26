//! Ported from `src/features/field/array-guard.ts`
//! Feature: field.array-guard
//!
//! An update by field path cannot go through an array: `$rename` fails on the whole update, `$unset` does nothing,
//! `$set` would write into every element. The column actions leave such documents out, and count them to say so.

use super::types::JsonDocument;
use datardo_shared::json::Json;
use serde_json::json;

/// Feature: field.array-guard — one condition `{ <parent>: { $not: { $type: "array" } } }` for each parent of the field
/// path, from the outermost; none for a top-level field.
#[must_use]
pub fn no_array_parents(path: &str) -> Vec<JsonDocument> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut conditions = Vec::new();
    let mut parent: Vec<&str> = Vec::new();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        parent.push(part);
        let mut condition = JsonDocument::new();
        condition.insert(parent.join("."), json!({ "$not": { "$type": "array" } }));
        conditions.push(condition);
    }
    conditions
}

/// Feature: field.array-guard — the conditions without the empty ones: `{}`, the one left, or `{ $and: [ … ] }`.
#[must_use]
pub fn and(parts: Vec<JsonDocument>) -> JsonDocument {
    let mut kept: Vec<JsonDocument> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    if kept.len() <= 1 {
        return kept.pop().unwrap_or_default();
    }
    let mut all = JsonDocument::new();
    all.insert("$and".to_owned(), Json::Array(kept.into_iter().map(Json::Object).collect()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::field::testing::{doc, not_array};

    mod field_array_guard {
        use super::*;

        #[test]
        fn gives_no_condition_for_a_top_level_field() {
            assert_json(&no_array_parents("a"), &json!([]));
        }

        #[test]
        fn gives_one_condition_for_each_parent_from_the_outermost() {
            assert_json(&no_array_parents("a.b.c"), &json!([not_array("a"), not_array("a.b")]));
        }

        #[test]
        fn drops_the_empty_conditions() {
            assert_json(&and(vec![doc(json!({})), doc(json!({}))]), &json!({}));
            assert_json(&and(vec![doc(json!({ "a": 1 })), doc(json!({}))]), &json!({ "a": 1 }));
            assert_json(
                &and(vec![doc(json!({ "a": 1 })), doc(json!({ "b": 2 }))]),
                &json!({ "$and": [{ "a": 1 }, { "b": 2 }] }),
            );
        }

        #[test]
        fn keeps_the_guard_of_addr_city_for_a_rename_that_would_fail_on_an_array() {
            // The guard is what lets $rename of addr.city succeed where one document has addr as an array: that
            // document is not matched. The run against a server is the integration test of field.rename.
            let mut parts = vec![doc(json!({ "addr.city": { "$exists": true } }))];
            parts.extend(no_array_parents("addr.city"));
            assert_json(&and(parts), &json!({ "$and": [{ "addr.city": { "$exists": true } }, not_array("addr")] }));
        }
    }
}
