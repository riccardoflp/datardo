//! Ported from `src/features/monitor/group-slow-queries.ts`
//! Feature: monitor.group-slow-queries
//!
//! Slow operations grouped by namespace, kind and query shape, with their totals, their slowest run and whether an
//! index could help: the rows of **By query** in the Slow queries section, and what the Index advisor starts from.
//! Ported from Mongoster's `src/shared/profile.ts › groupOps`.

use super::parts::suggested_index::{indexable_query, suggested_index};
use super::types::{SlowQuery, SuggestedIndex};
use datardo_shared::js::{json_text, math_max};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;

/// How many documents examined per document returned make a group ask for an index (rule 4).
pub const EXAMINED_PER_RETURNED: f64 = 10.0;

/// The slow operations of one namespace, kind and query shape (glossary, "query shape").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowQueryGroup {
    /// What tells the groups apart: the namespace, the kind and the shape.
    pub key: String,
    /// The namespace.
    pub namespace: String,
    /// The kind.
    pub kind: String,
    /// The query shape.
    pub shape: String,
    /// The runs, `getMore` batches included.
    pub count: u64,
    /// The `getMore` batches.
    pub get_mores: u64,
    /// The time of every run.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_millis: f64,
    /// The slowest run.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_millis: f64,
    /// The average run.
    #[serde(serialize_with = "serialize_js_number")]
    pub average_millis: f64,
    /// The documents examined.
    #[serde(serialize_with = "serialize_js_number")]
    pub docs_examined: f64,
    /// The keys examined.
    #[serde(serialize_with = "serialize_js_number")]
    pub keys_examined: f64,
    /// The documents returned.
    #[serde(serialize_with = "serialize_js_number")]
    pub returned: f64,
    /// The distinct plans, in order of appearance.
    pub plans: Vec<String>,
    /// The distinct applications, in order of appearance.
    pub applications: Vec<String>,
    /// Whether a plan scans the whole collection.
    pub collection_scan: bool,
    /// Whether a run sorted in memory.
    pub in_memory_sort: bool,
    /// The time of the last run, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub last: f64,
    /// The slowest run that is not a `getMore`; a `getMore` only when the group has nothing else.
    pub example: SlowQuery,
    /// The operations of the group, in the order they were given.
    pub operations: Vec<SlowQuery>,
    /// The index that could serve it, when it asks for one and its query gives a field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<SuggestedIndex>,
}

/// What tells whether a group asks for an index.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ExaminedTotals {
    /// Whether a plan scans the whole collection.
    pub collection_scan: bool,
    /// Whether a run sorted in memory.
    pub in_memory_sort: bool,
    /// The documents examined.
    pub docs_examined: f64,
    /// The documents returned.
    pub returned: f64,
}

/// Whether a run is a better example than the one kept: not a `getMore` first, then the slowest.
fn is_better_example(candidate: &SlowQuery, kept: &SlowQuery) -> bool {
    if candidate.get_more != kept.get_more {
        return !candidate.get_more;
    }
    candidate.millis > kept.millis
}

fn distinct<'a>(values: impl Iterator<Item = Option<&'a String>>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for value in values.flatten() {
        if !kept.contains(value) {
            kept.push(value.clone());
        }
    }
    kept
}

/// Whether a group asks for an index: a collection scan, a sort in memory, or many documents examined (rule 4).
#[must_use]
pub fn asks_for_index(totals: &ExaminedTotals) -> bool {
    let per_returned = totals.docs_examined / math_max(totals.returned, 1.0);
    totals.collection_scan || totals.in_memory_sort || per_returned >= EXAMINED_PER_RETURNED
}

fn sum(operations: &[SlowQuery], read: impl Fn(&SlowQuery) -> Option<f64>) -> f64 {
    operations.iter().fold(0.0, |total, operation| total + read(operation).unwrap_or(0.0))
}

fn largest(operations: &[SlowQuery], read: impl Fn(&SlowQuery) -> f64) -> f64 {
    operations.iter().fold(f64::NEG_INFINITY, |most, operation| math_max(most, read(operation)))
}

/// The group of operations of one key, given in order; `None` for no operations.
fn group_of(key: String, operations: Vec<SlowQuery>) -> Option<SlowQueryGroup> {
    let first = operations.first()?;
    let example = operations
        .iter()
        .fold(first, |kept, operation| if is_better_example(operation, kept) { operation } else { kept });
    let total_millis = sum(&operations, |operation| Some(operation.millis));
    let plans = distinct(operations.iter().map(|operation| operation.plan.as_ref()));
    let totals = ExaminedTotals {
        collection_scan: plans.iter().any(|plan| plan.contains("COLLSCAN")),
        in_memory_sort: operations.iter().any(|operation| operation.in_memory_sort),
        docs_examined: sum(&operations, |operation| operation.docs_examined),
        returned: sum(&operations, |operation| operation.returned),
    };
    let query = indexable_query(&example.kind, &example.query);
    let suggestion =
        if asks_for_index(&totals) { suggested_index(query.filter.as_ref(), query.sort.as_ref()) } else { None };
    let count = operations.len() as u64;
    #[allow(clippy::cast_precision_loss, reason = "a count of operations")]
    let average_millis = total_millis / operations.len() as f64;
    Some(SlowQueryGroup {
        key,
        namespace: first.namespace.clone(),
        kind: first.kind.clone(),
        shape: first.shape.clone(),
        count,
        get_mores: operations.iter().filter(|operation| operation.get_more).count() as u64,
        total_millis,
        max_millis: largest(&operations, |operation| operation.millis),
        average_millis,
        docs_examined: totals.docs_examined,
        keys_examined: sum(&operations, |operation| operation.keys_examined),
        returned: totals.returned,
        plans,
        applications: distinct(operations.iter().map(|operation| operation.application.as_ref())),
        collection_scan: totals.collection_scan,
        in_memory_sort: totals.in_memory_sort,
        last: largest(&operations, |operation| operation.time),
        example: example.clone(),
        suggestion,
        operations,
    })
}

/// The key of the group of an operation: its namespace, its kind and its shape.
#[must_use]
pub fn group_key(operation: &SlowQuery) -> String {
    json_text(&Json::Array(vec![
        Json::String(operation.namespace.clone()),
        Json::String(operation.kind.clone()),
        Json::String(operation.shape.clone()),
    ]))
}

/// Feature: monitor.group-slow-queries — the groups, the largest total time first, then the one with more runs.
#[must_use]
pub fn slow_query_groups(operations: &[SlowQuery]) -> Vec<SlowQueryGroup> {
    let mut by_key: Vec<(String, Vec<SlowQuery>)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for operation in operations {
        let key = group_key(operation);
        match places.get(&key) {
            Some(&place) => {
                if let Some((_, list)) = by_key.get_mut(place) {
                    list.push(operation.clone());
                }
            }
            None => {
                places.insert(key.clone(), by_key.len());
                by_key.push((key, vec![operation.clone()]));
            }
        }
    }
    let mut groups: Vec<SlowQueryGroup> = by_key.into_iter().filter_map(|(key, list)| group_of(key, list)).collect();
    groups.sort_by(|one, other| match other.total_millis.partial_cmp(&one.total_millis) {
        Some(Ordering::Equal) | None => other.count.cmp(&one.count),
        Some(order) => order,
    });
    groups
}

#[cfg(test)]
mod tests {
    mod monitor_group_slow_queries {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::testing::slow_query;
        use serde_json::json;

        fn sorted() -> Json {
            json!({ "filter": { "status": "paid" }, "sort": { "createdAt": -1 } })
        }

        #[test]
        fn makes_one_group_of_three_find_of_one_shape_with_its_totals_its_example_and_its_suggestion() {
            let runs: Vec<SlowQuery> = [120, 300, 90]
                .iter()
                .enumerate()
                .map(|(index, millis)| {
                    slow_query(&json!({
                        "millis": millis,
                        "query": sorted(),
                        "docsExamined": 5000,
                        "returned": if index == 2 { 10 } else { 20 },
                        "plan": "COLLSCAN",
                        "time": 1000 + index,
                    }))
                })
                .collect();
            let groups = slow_query_groups(&runs);
            assert_eq!(groups.len(), 1);
            assert_match(
                &groups[0],
                &json!({
                    "namespace": "shop.orders",
                    "kind": "find",
                    "shape": "{ status: ? } · sort { createdAt: -1 }",
                    "count": 3,
                    "getMores": 0,
                    "totalMillis": 510,
                    "averageMillis": 170,
                    "maxMillis": 300,
                    "docsExamined": 15000,
                    "returned": 50,
                    "plans": ["COLLSCAN"],
                    "collectionScan": true,
                    "last": 1002,
                    "suggestion": [
                        { "field": "status", "value": 1 },
                        { "field": "createdAt", "value": -1 },
                    ],
                }),
            );
            assert_eq!(groups[0].example.millis, 300.0);
        }

        #[test]
        fn counts_the_get_more_batches_with_their_find_which_stays_the_example() {
            let find = slow_query(&json!({ "millis": 40 }));
            let mut runs = vec![find.clone()];
            runs.extend([900, 700].iter().map(|millis| slow_query(&json!({ "millis": millis, "getMore": true }))));
            let groups = slow_query_groups(&runs);
            assert_match(&groups[0], &json!({ "count": 3, "getMores": 2, "totalMillis": 1640 }));
            assert_eq!(groups[0].example, find);
        }

        #[test]
        fn suggests_customer_id_1_date_1_total_1_for_an_aggregate_that_sorted_in_memory() {
            let pipeline =
                json!([{ "$match": { "customerId": 7, "total": { "$gt": 100 } } }, { "$sort": { "date": -1 } }]);
            let groups = slow_query_groups(&[slow_query(&json!({
                "kind": "aggregate", "query": { "pipeline": pipeline }, "inMemorySort": true
            }))]);
            assert_match(
                &groups[0].suggestion,
                &json!([
                    { "field": "customerId", "value": 1 },
                    { "field": "date", "value": -1 },
                    { "field": "total", "value": 1 },
                ]),
            );
        }

        #[test]
        fn suggests_nothing_for_an_aggregate_that_starts_with_group_even_on_a_collection_scan() {
            let pipeline = json!([{ "$group": { "_id": "$status", "n": { "$sum": 1 } } }]);
            let groups = slow_query_groups(&[slow_query(&json!({
                "kind": "aggregate", "query": { "pipeline": pipeline }, "plan": "COLLSCAN"
            }))]);
            assert!(groups[0].collection_scan);
            assert_eq!(groups[0].suggestion, None);
        }

        #[test]
        fn suggests_nothing_for_an_index_scan_examining_4_documents_per_document_returned() {
            let run = slow_query(&json!({ "plan": "IXSCAN { status: 1 }", "docsExamined": 80, "returned": 20 }));
            assert_eq!(slow_query_groups(&[run])[0].suggestion, None);
        }

        #[test]
        fn makes_two_groups_of_one_shape_on_two_collections() {
            let groups =
                slow_query_groups(&[slow_query(&json!({})), slow_query(&json!({ "namespace": "shop.customers" }))]);
            let mut namespaces: Vec<&str> = groups.iter().map(|group| group.namespace.as_str()).collect();
            namespaces.sort_unstable();
            assert_eq!(namespaces, vec!["shop.customers", "shop.orders"]);
        }

        #[test]
        fn suggests_an_index_for_100_documents_examined_and_none_returned() {
            let groups = slow_query_groups(&[slow_query(&json!({ "docsExamined": 100, "returned": 0 }))]);
            assert_match(&groups[0].suggestion, &json!([{ "field": "status", "value": 1 }]));
        }

        #[test]
        fn gives_the_groups_by_total_time_the_largest_first_then_the_one_with_more_runs() {
            let groups = slow_query_groups(&[
                slow_query(&json!({ "millis": 50, "query": { "filter": { "a": 1 } } })),
                slow_query(&json!({ "millis": 900, "query": { "filter": { "b": 1 } } })),
                slow_query(&json!({ "millis": 25, "query": { "filter": { "c": 1 } } })),
                slow_query(&json!({ "millis": 25, "query": { "filter": { "c": 2 } } })),
            ]);
            let shown: Vec<(&str, f64, u64)> =
                groups.iter().map(|group| (group.shape.as_str(), group.total_millis, group.count)).collect();
            assert_eq!(shown, vec![("{ b: ? }", 900.0, 1), ("{ c: ? }", 50.0, 2), ("{ a: ? }", 50.0, 1)]);
        }
    }
}
