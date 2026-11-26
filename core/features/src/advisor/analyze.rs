//! Ported from `src/features/advisor/analyze.ts`
//! Feature: advisor.analyze
//!
//! Puts the three kinds of advice together, in the order the page and the MCP tool give them: the indexes to create,
//! the one whose queries took the most time first; the redundant indexes, the largest first; the unused and the hidden
//! indexes together, the largest first. A redundant index is not also listed as unused or hidden. Ported from
//! Mongoster's `src/shared/advisor.ts › analyze`.

use super::indexes_to_create::indexes_to_create;
use super::redundant_indexes::redundant_indexes;
use super::types::{
    Advice, AdvisorCollection, AdvisorIndex, RedundantAdvice, RedundantKind, UnusedAdvice, collection_namespace,
};
use super::unused_indexes::unused_indexes;
use crate::monitor::types::SlowQuery;
use serde::Serialize;
use std::cmp::Ordering;

/// The advice for a scope, and how many unused indexes are too recent to tell.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdviceResult {
    /// The advices, in the order the page lists them.
    pub advices: Vec<Advice>,
    /// The unused indexes whose statistics started less than a day ago.
    pub too_recent: u64,
}

/// The size of an index; an index whose size is not known counts as 0 bytes.
fn size_of(index: &AdvisorIndex) -> f64 {
    index.size.unwrap_or(0.0)
}

/// The largest first, as `sizeOf(other) - sizeOf(one)` orders them; equal sizes keep their order.
fn largest_first<T>(mut advices: Vec<T>, index: fn(&T) -> &AdvisorIndex) -> Vec<T> {
    advices.sort_by(|one, other| size_of(index(other)).partial_cmp(&size_of(index(one))).unwrap_or(Ordering::Equal));
    advices
}

/// Feature: advisor.analyze — the advices for the collections and the slow operations of a scope, at `now`.
#[must_use]
pub fn advice(collections: &[AdvisorCollection], operations: &[SlowQuery], now: f64) -> AdviceResult {
    let mut redundant: Vec<RedundantAdvice> = Vec::new();
    let mut unused: Vec<UnusedAdvice> = Vec::new();
    let mut too_recent = 0;
    for collection in collections {
        let found = redundant_indexes(&collection.indexes);
        redundant.extend(found.iter().map(|each| RedundantAdvice {
            kind: RedundantKind::Redundant,
            id: format!(
                "redundant:{}:{}",
                collection_namespace(&collection.database, &collection.collection),
                each.index.name
            ),
            database: collection.database.clone(),
            collection: collection.collection.clone(),
            index: each.index.clone(),
            by: each.by.clone(),
        }));
        let not_used = unused_indexes(collection, &found, now);
        unused.extend(not_used.advices);
        too_recent += not_used.too_recent;
    }
    let mut advices: Vec<Advice> =
        indexes_to_create(collections, operations).into_iter().map(|each| Advice::Create(Box::new(each))).collect();
    advices
        .extend(largest_first(redundant, |each| &each.index).into_iter().map(|each| Advice::Redundant(Box::new(each))));
    advices.extend(largest_first(unused, |each| &each.index).into_iter().map(|each| Advice::Unused(Box::new(each))));
    AdviceResult { advices, too_recent }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::parts::index_replies::read_indexes_of;
    use crate::advisor::parts::sources::summary_text;
    use crate::advisor::read_indexes::ScopeIndexes;
    use crate::advisor::read_slow_operations::scope_slow_operations;
    use crate::advisor::testing::{DAY, MEGABYTE, OperationGiven, collection_of, id_index, index, operation, recorded};
    use crate::connection::testing::assert_json;
    use crate::monitor::parts::ejson::int;
    use datardo_shared::js::date_utc;
    use serde_json::json;

    fn now() -> f64 {
        date_utc(2026, 10, 18, 12)
    }

    fn ids(result: &AdviceResult) -> Vec<String> {
        result.advices.iter().map(|each| each.id().to_owned()).collect()
    }

    /// The worked example: `shop.orders` with five indexes and one index to create.
    fn example() -> AdviceResult {
        let now = now();
        let orders = collection_of(
            "shop.orders",
            vec![
                id_index(),
                index(
                    "status_1",
                    &json!({ "status": 1 }),
                    &json!({ "size": 2.0 * MEGABYTE, "uses": 0, "since": now - 12.0 * DAY }),
                ),
                index(
                    "status_1_createdAt_-1",
                    &json!({ "status": 1, "createdAt": -1 }),
                    &json!({ "size": 5.0 * MEGABYTE, "uses": 80, "since": now - 12.0 * DAY }),
                ),
                index(
                    "note_1",
                    &json!({ "note": 1 }),
                    &json!({ "size": 9.0 * MEGABYTE, "uses": 0, "since": now - 30.0 * DAY }),
                ),
                index(
                    "old_1",
                    &json!({ "old": 1 }),
                    &json!({ "size": MEGABYTE, "hidden": true, "uses": 0, "since": now - 30.0 * DAY }),
                ),
            ],
        );
        let filter = OperationGiven { filter: Some(json!({ "customerId": int(42.0) })), ..OperationGiven::default() };
        advice(&[orders], &[operation(&filter)], now)
    }

    mod advisor_analyze {
        use super::*;

        #[test]
        fn the_worked_example_gives_the_index_to_create_status_1_as_redundant_then_note_1_and_old_1() {
            assert_eq!(
                ids(&example()),
                [
                    "create:shop.orders:{ customerId: 1 }",
                    "redundant:shop.orders:status_1",
                    "unused:shop.orders:note_1",
                    "hidden:shop.orders:old_1",
                ]
            );
        }

        #[test]
        fn the_summary_of_the_worked_example_says_4_suggestions() {
            let result = example();
            let indexes = ScopeIndexes {
                databases: vec!["shop".to_owned()],
                profiled: vec![],
                collections: vec![],
                failed: vec![],
            };
            assert_eq!(
                summary_text(&indexes, result.advices.len()),
                "0 collections · 0 indexes · 0 B of indexes · 4 suggestions"
            );
        }

        #[test]
        fn two_indexes_to_create_of_4_200_ms_and_9_000_ms_are_listed_with_the_one_of_9_000_ms_first() {
            let orders = collection_of("shop.orders", vec![id_index()]);
            let operations = [
                operation(&OperationGiven {
                    filter: Some(json!({ "a": int(1.0) })),
                    millis: Some(4200.0),
                    ..OperationGiven::default()
                }),
                operation(&OperationGiven {
                    filter: Some(json!({ "b": int(1.0) })),
                    millis: Some(9000.0),
                    ..OperationGiven::default()
                }),
            ];
            assert_eq!(
                ids(&advice(&[orders], &operations, now())),
                ["create:shop.orders:{ b: 1 }", "create:shop.orders:{ a: 1 }"]
            );
        }

        #[test]
        fn the_same_collections_and_operations_analyzed_twice_give_the_same_identifiers() {
            assert_eq!(ids(&example()), ids(&example()));
        }

        #[test]
        fn with_no_collection_and_no_operation_the_result_is_no_advice_and_0_indexes_too_recent() {
            assert_json(&advice(&[], &[], now()), &json!({ "advices": [], "tooRecent": 0 }));
        }

        #[test]
        fn the_redundant_and_the_unused_indexes_are_the_largest_first_an_unknown_size_counts_as_0_bytes() {
            let now = now();
            let orders = collection_of(
                "shop.orders",
                vec![
                    id_index(),
                    index("a_1", &json!({ "a": 1 }), &json!({ "uses": 0, "since": now - 30.0 * DAY })),
                    index(
                        "b_1",
                        &json!({ "b": 1 }),
                        &json!({ "size": MEGABYTE, "uses": 0, "since": now - 30.0 * DAY }),
                    ),
                    index(
                        "c_1",
                        &json!({ "c": 1 }),
                        &json!({ "size": 3.0 * MEGABYTE, "uses": 0, "since": now - 30.0 * DAY }),
                    ),
                ],
            );
            assert_eq!(
                ids(&advice(&[orders], &[], now)),
                ["unused:shop.orders:c_1", "unused:shop.orders:b_1", "unused:shop.orders:a_1"]
            );
        }

        #[test]
        fn the_replies_recorded_from_mongodb_8_2_two_days_later_give_the_advice_of_each_kind() {
            let replies: Vec<_> = ["list-indexes", "index-stats", "coll-stats", "estimated-document-count"]
                .into_iter()
                .map(recorded)
                .collect();
            let orders = read_indexes_of("shop", "orders", &replies);
            let slow = scope_slow_operations(
                &[recorded("profile-status"), recorded("system-profile"), recorded("get-log")],
                &json!({ "databases": ["shop"], "profiled": ["shop"], "collections": ["shop.orders"] }),
            );
            let since = orders.indexes.iter().map(|each| each.since.unwrap_or(0.0)).fold(f64::NEG_INFINITY, f64::max);
            let ids = ids(&advice(&[orders], &slow.operations, since + 2.0 * DAY));
            let mut created: Vec<&String> = ids.iter().filter(|id| id.starts_with("create:")).collect();
            created.sort();
            assert_eq!(
                created,
                [
                    "create:shop.orders:{ customerId: 1, createdAt: -1 }",
                    "create:shop.orders:{ customerId: 1, total: -1 }",
                    "create:shop.orders:{ total: 1 }",
                ]
            );
            for id in [
                "redundant:shop.orders:status_1",
                "hidden:shop.orders:total_1",
                "unused:shop.orders:customerId_1",
                "unused:shop.orders:note_1",
                "unused:shop.orders:name_1",
            ] {
                assert!(ids.iter().any(|each| each == id), "{id} is missing");
            }
            assert_eq!(ids.len(), 8);
        }
    }

    mod advisor_show {
        use super::*;
        use crate::advisor::testing::{by_customer, orders};
        use crate::monitor::testing::NOW;

        #[test]
        fn once_the_index_exists_the_next_analysis_has_no_advice_for_it() {
            let mut indexes = orders().indexes;
            indexes.push(index("customerId_1_createdAt_-1", &json!({ "customerId": 1, "createdAt": -1 }), &json!({})));
            let with_index = collection_of("shop.orders", indexes);
            let created: Vec<_> = advice(&[with_index], &by_customer(), NOW)
                .advices
                .into_iter()
                .filter(|each| matches!(each, Advice::Create(_)))
                .collect();
            assert!(created.is_empty());
        }
    }
}
