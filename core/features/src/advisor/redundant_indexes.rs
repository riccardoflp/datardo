//! Ported from `src/features/advisor/redundant-indexes.ts`
//! Feature: advisor.redundant-indexes
//!
//! The indexes whose every query another index of the same collection can serve, so that they only cost writes and
//! memory. The indexes are examined from the last listed to the first, and the index that replaces one must not
//! itself be redundant: of two indexes on the same keys, the one listed last is the redundant one. Ported from
//! Mongoster's `src/shared/advisor.ts` (`redundantWith`, `analyze`).

use super::prefix::starts_with;
use super::types::AdvisorIndex;
use crate::monitor::parts::ejson::same_json;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A redundant index and the index that replaces it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RedundantIndex {
    /// The redundant index.
    pub index: AdvisorIndex,
    /// The index that replaces it.
    pub by: AdvisorIndex,
}

/// Whether an index has a job of its own besides serving queries: `_id_`, a unique index, a TTL index (rule 1).
fn has_own_job(index: &AdvisorIndex) -> bool {
    index.name == "_id_" || index.unique || index.expire_after_seconds.is_some()
}

/// Whether `by` serves every query `index` serves (rules 1 to 6).
#[must_use]
pub fn is_redundant_with(index: &AdvisorIndex, by: &AdvisorIndex) -> bool {
    if index.name == by.name || has_own_job(index) {
        return false;
    }
    if index.hidden || by.hidden || index.building || by.building {
        return false;
    }
    if !same_json(index.partial_filter_expression.as_ref(), by.partial_filter_expression.as_ref()) {
        return false;
    }
    if by.sparse && !index.sparse {
        return false;
    }
    index.collation.as_deref().unwrap_or_default() == by.collation.as_deref().unwrap_or_default()
        && starts_with(&by.key, &index.key)
}

/// Feature: advisor.redundant-indexes — the redundant indexes of a collection's indexes, the last listed first.
#[must_use]
pub fn redundant_indexes(indexes: &[AdvisorIndex]) -> Vec<RedundantIndex> {
    let mut found = Vec::new();
    let mut redundant: HashSet<&str> = HashSet::new();
    for index in indexes.iter().rev() {
        let by =
            indexes.iter().find(|other| !redundant.contains(other.name.as_str()) && is_redundant_with(index, other));
        if let Some(by) = by {
            redundant.insert(&index.name);
            found.push(RedundantIndex { index: index.clone(), by: by.clone() });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    mod advisor_redundant_indexes {
        use super::super::*;
        use crate::advisor::testing::{id_index, index};
        use datardo_shared::json::Json;
        use serde_json::json;

        /// The redundant indexes, as `name by name`.
        fn found(indexes: &[AdvisorIndex]) -> Vec<String> {
            redundant_indexes(indexes).iter().map(|each| format!("{} by {}", each.index.name, each.by.name)).collect()
        }

        fn plain(name: &str, key: Json) -> AdvisorIndex {
            index(name, &key, &json!({}))
        }

        fn active() -> Json {
            json!({ "partialFilterExpression": { "active": true } })
        }

        #[test]
        fn each_case() {
            let cases: Vec<(&str, Vec<AdvisorIndex>, Vec<&str>)> = vec![
                (
                    "status_1 is replaced by status_1_createdAt_-1",
                    vec![
                        plain("status_1", json!({ "status": 1 })),
                        plain("status_1_createdAt_-1", json!({ "status": 1, "createdAt": -1 })),
                    ],
                    vec!["status_1 by status_1_createdAt_-1"],
                ),
                (
                    "a_-1 is replaced by a_1",
                    vec![plain("a_1", json!({ "a": 1 })), plain("a_-1", json!({ "a": -1 }))],
                    vec!["a_-1 by a_1"],
                ),
                (
                    "a_1_b_1 and a_1 are both replaced by a_1_b_1_c_1",
                    vec![
                        plain("a_1", json!({ "a": 1 })),
                        plain("a_1_b_1", json!({ "a": 1, "b": 1 })),
                        plain("a_1_b_1_c_1", json!({ "a": 1, "b": 1, "c": 1 })),
                    ],
                    vec!["a_1_b_1 by a_1_b_1_c_1", "a_1 by a_1_b_1_c_1"],
                ),
                (
                    "a unique index is never redundant",
                    vec![
                        index("email_1", &json!({ "email": 1 }), &json!({ "unique": true })),
                        plain("email_1_name_1", json!({ "email": 1, "name": 1 })),
                    ],
                    vec![],
                ),
                (
                    "a TTL index is never redundant",
                    vec![
                        index("at_1", &json!({ "at": 1 }), &json!({ "expireAfterSeconds": 3600 })),
                        plain("at_1_kind_1", json!({ "at": 1, "kind": 1 })),
                    ],
                    vec![],
                ),
                (
                    "a hidden index replaces nothing",
                    vec![
                        plain("a_1", json!({ "a": 1 })),
                        index("a_1_b_1", &json!({ "a": 1, "b": 1 }), &json!({ "hidden": true })),
                    ],
                    vec![],
                ),
                (
                    "a partial index does not replace one that is not",
                    vec![plain("a_1", json!({ "a": 1 })), index("a_1_b_1", &json!({ "a": 1, "b": 1 }), &active())],
                    vec![],
                ),
                (
                    "two indexes with the same partial filter",
                    vec![
                        index("a_1", &json!({ "a": 1 }), &active()),
                        index("a_1_b_1", &json!({ "a": 1, "b": 1 }), &active()),
                    ],
                    vec!["a_1 by a_1_b_1"],
                ),
                (
                    "a sparse index does not replace one that is not",
                    vec![
                        plain("a_1", json!({ "a": 1 })),
                        index("a_1_b_1", &json!({ "a": 1, "b": 1 }), &json!({ "sparse": true })),
                    ],
                    vec![],
                ),
                (
                    "a sparse index is replaced by one that is not",
                    vec![
                        index("a_1", &json!({ "a": 1 }), &json!({ "sparse": true })),
                        plain("a_1_b_1", json!({ "a": 1, "b": 1 })),
                    ],
                    vec!["a_1 by a_1_b_1"],
                ),
                (
                    "an index with a collation is not replaced by one without",
                    vec![
                        index("name_1", &json!({ "name": 1 }), &json!({ "collation": "fr" })),
                        plain("name_1_at_1", json!({ "name": 1, "at": 1 })),
                    ],
                    vec![],
                ),
                (
                    "a hashed index is not replaced by an ascending one",
                    vec![plain("a_hashed", json!({ "a": "hashed" })), plain("a_1_b_1", json!({ "a": 1, "b": 1 }))],
                    vec![],
                ),
            ];
            for (name, indexes, result) in cases {
                assert_eq!(found(&indexes), result, "{name}");
            }
        }

        #[test]
        fn an_index_is_never_redundant_with_itself_and_id_is_never_redundant() {
            let status = plain("status_1", json!({ "status": 1 }));
            assert!(!is_redundant_with(&status, &status));
            assert!(found(&[id_index(), plain("_id_1_at_1", json!({ "_id": 1, "at": 1 }))]).is_empty());
        }

        #[test]
        fn two_indexes_with_the_same_keys_give_one_advice_for_the_one_listed_last() {
            let indexes =
                [plain("a_1", json!({ "a": 1 })), plain("a_first", json!({ "a": 1 })), plain("b_1", json!({ "b": 1 }))];
            assert_eq!(found(&indexes), vec!["a_first by a_1"]);
        }

        #[test]
        fn the_advice_of_status_1_names_status_1_created_at_1_status_1_created_at_1_as_the_index_that_serves_it() {
            let by = plain("status_1_createdAt_-1", json!({ "status": 1, "createdAt": -1 }));
            let advices = redundant_indexes(&[plain("status_1", json!({ "status": 1 })), by.clone()]);
            assert_eq!(advices[0].by, by);
        }

        #[test]
        fn an_index_being_built_neither_is_redundant_nor_replaces_one() {
            let building = json!({ "building": true });
            assert!(
                found(&[plain("a_1", json!({ "a": 1 })), index("a_1_b_1", &json!({ "a": 1, "b": 1 }), &building)])
                    .is_empty()
            );
            assert!(
                found(&[index("a_1", &json!({ "a": 1 }), &building), plain("a_1_b_1", json!({ "a": 1, "b": 1 }))])
                    .is_empty()
            );
        }

        #[test]
        fn when_several_indexes_could_replace_one_the_first_listed_is_named() {
            let indexes = [
                plain("a_1", json!({ "a": 1 })),
                plain("a_1_b_1", json!({ "a": 1, "b": 1 })),
                plain("a_1_c_1", json!({ "a": 1, "c": 1 })),
            ];
            assert_eq!(found(&indexes), vec!["a_1 by a_1_b_1"]);
        }
    }
}
