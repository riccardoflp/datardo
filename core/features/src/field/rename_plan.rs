//! Ported from `src/features/field/rename-plan.ts`
//! Feature: field.rename-plan
//!
//! The filter and the update of **Rename field…**, and the filters that count what it overwrites and what it leaves
//! out. The documents left out because of arrays are the count of `reached` less the count of `filter`.

use super::array_guard::{and, no_array_parents};
use super::types::JsonDocument;
use serde::Serialize;
use serde_json::json;

/// What a rename sends and counts.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RenamePlan {
    /// The documents renamed: `reached` and the array guard of both names.
    pub filter: JsonDocument,
    /// The `$rename`.
    pub update: JsonDocument,
    /// The documents matching the user's filter that have the field, arrays or not.
    pub reached: JsonDocument,
    /// The documents of `filter` whose value at the new name is replaced.
    pub overwrites: JsonDocument,
}

fn exists(field: &str) -> JsonDocument {
    let mut condition = JsonDocument::new();
    condition.insert(field.to_owned(), json!({ "$exists": true }));
    condition
}

/// Feature: field.rename-plan — `$rename` of `from` to `to` in the documents of `filter` that have it.
#[must_use]
pub fn rename_plan(filter: &JsonDocument, from: &str, to: &str) -> RenamePlan {
    let reached = and(vec![filter.clone(), exists(from)]);
    let mut guarded = vec![reached.clone()];
    guarded.extend(no_array_parents(from));
    guarded.extend(no_array_parents(to));
    let renamed = and(guarded);
    let mut update = JsonDocument::new();
    update.insert("$rename".to_owned(), json!({ from: to }));
    RenamePlan { overwrites: and(vec![renamed.clone(), exists(to)]), filter: renamed, update, reached }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::field::testing::{doc, not_array};

    mod field_rename_plan {
        use super::*;

        #[test]
        fn renames_old_to_new_in_the_whole_collection() {
            let plan = rename_plan(&doc(json!({})), "old", "new");
            assert_json(&plan.filter, &json!({ "old": { "$exists": true } }));
            assert_json(&plan.reached, &json!({ "old": { "$exists": true } }));
            assert_json(&plan.update, &json!({ "$rename": { "old": "new" } }));
            assert_json(
                &plan.overwrites,
                &json!({ "$and": [{ "old": { "$exists": true } }, { "new": { "$exists": true } }] }),
            );
        }

        #[test]
        fn guards_the_parents_of_both_names() {
            let plan = rename_plan(&doc(json!({ "status": "a" })), "a.b", "c.d.e");
            assert_json(
                &plan.filter,
                &json!({
                    "$and": [
                        { "$and": [{ "status": "a" }, { "a.b": { "$exists": true } }] },
                        not_array("a"),
                        not_array("c"),
                        not_array("c.d")
                    ]
                }),
            );
            assert_json(&plan.reached, &json!({ "$and": [{ "status": "a" }, { "a.b": { "$exists": true } }] }));
        }

        #[test]
        fn counts_as_overwritten_the_documents_that_already_have_the_new_name() {
            let plan = rename_plan(&doc(json!({ "kind": "x" })), "name", "fullName");
            let reached = json!({ "$and": [{ "kind": "x" }, { "name": { "$exists": true } }] });
            assert_json(&plan.filter, &reached);
            assert_json(&plan.overwrites, &json!({ "$and": [reached, { "fullName": { "$exists": true } }] }));
        }

        #[test]
        fn leaves_out_of_filter_and_not_of_reached_a_document_where_addr_is_an_array() {
            let plan = rename_plan(&doc(json!({})), "addr.city", "city");
            assert_json(&plan.reached, &json!({ "addr.city": { "$exists": true } }));
            assert_json(&plan.filter, &json!({ "$and": [{ "addr.city": { "$exists": true } }, not_array("addr")] }));
        }
    }
}
