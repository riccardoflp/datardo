//! Ported from `src/features/advisor/indexes-to-create.ts`
//! Feature: advisor.indexes-to-create
//!
//! From the slow operations, the indexes that would serve them and that no existing index already provides, one
//! advice per index. The operations are grouped as the Slow queries section groups them
//! (`monitor.group-slow-queries`), whose suggestion is the index the Explain section suggests (equality, sort, range);
//! a group an index already serves is dropped, groups that ask for the same keys make one advice, and an advice whose
//! keys start another is merged into it. Ported from Mongoster's `src/shared/advisor.ts` (`analyze`, `served`).

use super::prefix::starts_with;
use super::types::{AdvisorCollection, AdvisorIndex, AdvisorQuery, CreateAdvice, CreateKind, collection_namespace};
use crate::monitor::group_slow_queries::{SlowQueryGroup, slow_query_groups};
use crate::monitor::parts::requests::split_namespace;
use crate::monitor::types::{IndexKey, IndexKeyField, IndexKeyValue, SlowQuery, SuggestedIndex, index_key_text};
use std::collections::HashMap;

/// The keys asked for on one collection, with the queries that ask for them.
struct Asked {
    keys: SuggestedIndex,
    queries: Vec<AdvisorQuery>,
}

/// The keys of a suggested index as the keys of an index: each field with its direction, `1` or `-1`.
#[must_use]
pub fn index_key_of_suggested(keys: &SuggestedIndex) -> IndexKey {
    keys.iter()
        .map(|each| IndexKeyField { field: each.field.clone(), value: IndexKeyValue::Number(f64::from(each.value)) })
        .collect()
}

/// Whether an existing index serves the keys: not hidden, not partial, not sparse, no collation, and starts with
/// them.
#[must_use]
pub fn serving_index<'a>(indexes: &'a [AdvisorIndex], keys: &SuggestedIndex) -> Option<&'a AdvisorIndex> {
    let keys = index_key_of_suggested(keys);
    indexes.iter().find(|index| {
        !index.hidden
            && index.partial_filter_expression.is_none()
            && !index.sparse
            && index.collation.is_none()
            && starts_with(&index.key, &keys)
    })
}

/// A group as a query of an advice (rule 7).
#[allow(clippy::cast_precision_loss)]
fn query_of(group: &SlowQueryGroup) -> AdvisorQuery {
    // `group.count - group.getMores || group.count`: a group of `getMore` batches only counts them.
    let operations = match group.count.saturating_sub(group.get_mores) {
        0 => group.count,
        operations => operations,
    };
    AdvisorQuery {
        kind: group.kind.clone(),
        shape: group.shape.clone(),
        operations,
        total_millis: group.total_millis,
        average_millis: group.total_millis / operations as f64,
        docs_examined: group.docs_examined,
        returned: group.returned,
        collection_scan: group.collection_scan,
        in_memory_sort: group.in_memory_sort,
        example: group.example.clone(),
    }
}

/// The keys asked for per namespace, in the order the namespaces first ask, the groups no index serves (rules 1 to
/// 5).
fn asked_per_namespace(collections: &[AdvisorCollection], operations: &[SlowQuery]) -> Vec<(String, Vec<Asked>)> {
    let by_namespace: HashMap<String, &AdvisorCollection> =
        collections.iter().map(|each| (collection_namespace(&each.database, &each.collection), each)).collect();
    let mut asked: Vec<(String, Vec<Asked>)> = Vec::new();
    for group in slow_query_groups(operations) {
        let (Some(collection), Some(keys)) = (by_namespace.get(&group.namespace), group.suggestion.as_ref()) else {
            continue;
        };
        if serving_index(&collection.indexes, keys).is_some() {
            continue;
        }
        let at = match asked.iter().position(|(namespace, _)| *namespace == group.namespace) {
            Some(at) => at,
            None => {
                asked.push((group.namespace.clone(), Vec::new()));
                asked.len() - 1
            }
        };
        let Some((_, list)) = asked.get_mut(at) else {
            continue;
        };
        match list.iter_mut().find(|each| each.keys == *keys) {
            None => list.push(Asked { keys: keys.clone(), queries: vec![query_of(&group)] }),
            Some(same) => same.queries.push(query_of(&group)),
        }
    }
    asked
}

/// The asked keys of one collection, those that start another merged into it, the longest first (rule 6).
fn merged(list: Vec<Asked>) -> Vec<Asked> {
    let mut longest_first = list;
    // A stable sort keeps keys of the same length in their order.
    longest_first.sort_by_key(|each| std::cmp::Reverse(each.keys.len()));
    let mut kept: Vec<Asked> = Vec::new();
    for each in longest_first {
        let looked = index_key_of_suggested(&each.keys);
        match kept.iter_mut().find(|keeping| starts_with(&index_key_of_suggested(&keeping.keys), &looked)) {
            None => kept.push(each),
            Some(by) => by.queries.extend(each.queries),
        }
    }
    kept
}

/// The larger first, as `other - one` orders them.
fn larger_first(one: f64, other: f64) -> std::cmp::Ordering {
    other.partial_cmp(&one).unwrap_or(std::cmp::Ordering::Equal)
}

fn advice_of(namespace: &str, asked: Asked) -> CreateAdvice {
    let (database, collection) = split_namespace(namespace);
    let mut queries = asked.queries;
    queries.sort_by(|one, other| larger_first(one.total_millis, other.total_millis));
    CreateAdvice {
        kind: CreateKind::Create,
        id: format!("create:{namespace}:{}", index_key_text(&index_key_of_suggested(&asked.keys))),
        database,
        collection,
        keys: asked.keys,
        operations: queries.iter().map(|query| query.operations).sum(),
        total_millis: queries.iter().fold(0.0, |total, query| total + query.total_millis),
        queries,
    }
}

/// Feature: advisor.indexes-to-create — the indexes to create, the one whose queries took the most time first.
#[must_use]
pub fn indexes_to_create(collections: &[AdvisorCollection], operations: &[SlowQuery]) -> Vec<CreateAdvice> {
    let mut advices: Vec<CreateAdvice> = asked_per_namespace(collections, operations)
        .into_iter()
        .flat_map(|(namespace, list)| merged(list).into_iter().map(move |asked| advice_of(&namespace, asked)))
        .collect();
    advices.sort_by(|one, other| larger_first(one.total_millis, other.total_millis));
    advices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::parts::advice_items::query_details;
    use crate::advisor::testing::{OperationGiven, collection_of, id_index, index, operation, times};
    use crate::connection::testing::assert_match;
    use crate::monitor::parts::ejson::int;
    use datardo_shared::json::Json;
    use serde_json::json;

    fn status() -> AdvisorIndex {
        index("status_1", &json!({ "status": 1 }), &json!({}))
    }

    fn filtered(filter: Json) -> OperationGiven {
        OperationGiven { filter: Some(filter), ..OperationGiven::default() }
    }

    /// The keys of each advice on `shop.orders` with `_id_`, `status_1` and the indexes given.
    fn keys_of(operations: &[SlowQuery], more: Vec<AdvisorIndex>) -> Vec<String> {
        let mut indexes = vec![id_index()];
        indexes.extend(more);
        indexes_to_create(&[collection_of("shop.orders", indexes)], operations)
            .iter()
            .map(|each| index_key_text(&index_key_of_suggested(&each.keys)))
            .collect()
    }

    mod advisor_indexes_to_create {
        use super::*;

        #[test]
        fn _7_finds_by_customer_id_sorted_by_created_at_collection_scans_give_customer_id_1_created_at_1_7_operations()
        {
            let operations = times(
                7,
                &OperationGiven {
                    filter: Some(json!({ "customerId": int(42.0) })),
                    sort: Some(json!({ "createdAt": int(-1.0) })),
                    ..OperationGiven::default()
                },
            );
            let advices = indexes_to_create(&[collection_of("shop.orders", vec![id_index(), status()])], &operations);
            let advice = &advices[0];
            assert_eq!(index_key_text(&index_key_of_suggested(&advice.keys)), "{ customerId: 1, createdAt: -1 }");
            assert_eq!(advice.operations, 7);
            assert_eq!(advice.id, "create:shop.orders:{ customerId: 1, createdAt: -1 }");
        }

        #[test]
        fn equality_then_sort_then_range_status_1_created_at_1_total_1() {
            let sorted = operation(&OperationGiven {
                filter: Some(json!({ "status": "paid", "total": { "$gt": int(100.0) } })),
                sort: Some(json!({ "createdAt": int(-1.0) })),
                plan: Some("IXSCAN { status: 1 }".to_owned()),
                in_memory_sort: true,
                ..OperationGiven::default()
            });
            assert_eq!(keys_of(&[sorted], vec![status()]), ["{ status: 1, createdAt: -1, total: 1 }"]);
        }

        #[test]
        fn a_find_that_status_1_serves_gives_nothing_a_hidden_partial_sparse_or_collated_status_1_does_not_serve_it() {
            let paid = operation(&OperationGiven {
                filter: Some(json!({ "status": "paid" })),
                examined: Some(50_000.0),
                returned: Some(20.0),
                plan: Some("IXSCAN { status: 1 }".to_owned()),
                ..OperationGiven::default()
            });
            assert!(keys_of(std::slice::from_ref(&paid), vec![status()]).is_empty());
            for more in [
                json!({ "hidden": true }),
                json!({ "partialFilterExpression": { "a": true } }),
                json!({ "sparse": true }),
                json!({ "collation": "fr" }),
            ] {
                assert_eq!(
                    keys_of(std::slice::from_ref(&paid), vec![index("status_1", &json!({ "status": 1 }), &more)]),
                    ["{ status: 1 }"]
                );
            }
        }

        #[test]
        fn kind_a_and_kind_a_user_7_make_one_advice_kind_1_user_1_with_both_queries() {
            let operations = [
                operation(&filtered(json!({ "kind": "a" }))),
                operation(&filtered(json!({ "kind": "a", "user": int(7.0) }))),
            ];
            let advices = indexes_to_create(&[collection_of("shop.orders", vec![id_index(), status()])], &operations);
            assert_eq!(
                advices.iter().map(|each| index_key_text(&index_key_of_suggested(&each.keys))).collect::<Vec<_>>(),
                ["{ kind: 1, user: 1 }"]
            );
            assert_eq!(advices[0].queries.len(), 2);
        }

        #[test]
        fn user_7_and_kind_a_user_7_make_two_advices() {
            let operations = [
                operation(&filtered(json!({ "user": int(7.0) }))),
                operation(&filtered(json!({ "kind": "a", "user": int(7.0) }))),
            ];
            let mut keys = keys_of(&operations, vec![status()]);
            keys.sort();
            assert_eq!(keys, ["{ kind: 1, user: 1 }", "{ user: 1 }"]);
        }

        #[test]
        fn a_sort_by_created_at_1_with_no_filter_is_served_by_created_at_1_read_backwards() {
            let sorted = operation(&OperationGiven {
                sort: Some(json!({ "createdAt": int(-1.0) })),
                in_memory_sort: true,
                ..OperationGiven::default()
            });
            let more = vec![status(), index("createdAt_1", &json!({ "createdAt": 1 }), &json!({}))];
            assert!(keys_of(&[sorted], more).is_empty());
        }

        #[test]
        fn an_aggregate_with_match_then_sort_gives_customer_id_1_date_1_one_that_starts_with_group_none() {
            let matched = operation(&OperationGiven {
                pipeline: Some(vec![
                    json!({ "$match": { "customerId": int(7.0) } }),
                    json!({ "$sort": { "date": int(-1.0) } }),
                ]),
                ..OperationGiven::default()
            });
            assert_eq!(keys_of(&[matched], vec![status()]), ["{ customerId: 1, date: -1 }"]);
            let grouped = operation(&OperationGiven {
                pipeline: Some(vec![json!({ "$group": { "_id": "$status" } })]),
                ..OperationGiven::default()
            });
            assert!(keys_of(&[grouped], vec![status()]).is_empty());
        }

        #[test]
        fn a_find_of_40_ms_and_its_two_get_more_of_900_and_700_ms_1_operation_1_640_ms_average_1_640_ms() {
            let batch = |millis: f64, get_more: bool| {
                operation(&OperationGiven {
                    filter: Some(json!({ "kind": "a" })),
                    millis: Some(millis),
                    get_more,
                    ..OperationGiven::default()
                })
            };
            let operations = [batch(40.0, false), batch(900.0, true), batch(700.0, true)];
            let advices = indexes_to_create(&[collection_of("shop.orders", vec![id_index()])], &operations);
            assert_match(&advices[0], &json!({ "operations": 1, "totalMillis": 1640 }));
            assert_match(
                &advices[0].queries[0],
                &json!({ "operations": 1, "totalMillis": 1640, "averageMillis": 1640 }),
            );
            assert!(query_details(&advices[0].queries[0]).starts_with("1 time · avg 1.6 s"));
        }

        #[test]
        fn a_find_with_an_ixscan_that_examined_80_and_returned_20_gives_nothing_4_examined_per_returned() {
            let given = OperationGiven {
                filter: Some(json!({ "kind": "a" })),
                plan: Some("IXSCAN { x: 1 }".to_owned()),
                examined: Some(80.0),
                returned: Some(20.0),
                ..OperationGiven::default()
            };
            assert!(keys_of(&[operation(&given)], vec![status()]).is_empty());
        }

        #[test]
        fn kind_1_and_kind_1_user_1_on_two_different_collections_give_two_advices() {
            let operations = [
                operation(&OperationGiven {
                    namespace: Some("shop.orders".to_owned()),
                    ..filtered(json!({ "kind": "a" }))
                }),
                operation(&OperationGiven {
                    namespace: Some("shop.users".to_owned()),
                    ..filtered(json!({ "kind": "a", "user": int(7.0) }))
                }),
            ];
            let collections =
                [collection_of("shop.orders", vec![id_index()]), collection_of("shop.users", vec![id_index()])];
            let mut ids: Vec<String> =
                indexes_to_create(&collections, &operations).into_iter().map(|each| each.id).collect();
            ids.sort();
            assert_eq!(ids, ["create:shop.orders:{ kind: 1 }", "create:shop.users:{ kind: 1, user: 1 }"]);
        }

        #[test]
        fn two_shapes_of_3_and_9_operations_and_1_200_and_3_000_ms_make_12_operations_and_4_200_ms_the_3_000_ms_first()
        {
            let mut operations = times(3, &OperationGiven { millis: Some(400.0), ..filtered(json!({ "kind": "a" })) });
            operations.extend(times(
                9,
                &OperationGiven { millis: Some(3000.0 / 9.0), ..filtered(json!({ "kind": "a", "user": int(7.0) })) },
            ));
            let advices = indexes_to_create(&[collection_of("shop.orders", vec![id_index()])], &operations);
            assert_match(&advices[0], &json!({ "operations": 12, "totalMillis": 4200 }));
            assert_eq!(advices[0].queries.iter().map(|each| each.operations).collect::<Vec<_>>(), [9, 3]);
        }

        #[test]
        fn an_operation_on_a_collection_that_is_not_in_the_scope_gives_no_advice() {
            let operations = [operation(&OperationGiven {
                namespace: Some("shop.customers".to_owned()),
                ..filtered(json!({ "kind": "a" }))
            })];
            assert!(keys_of(&operations, vec![status()]).is_empty());
        }

        #[test]
        fn _100_examined_and_0_returned_ask_for_an_index_90_examined_and_10_returned_do_not() {
            let given = |examined: f64, returned: f64| OperationGiven {
                plan: Some("IXSCAN { x: 1 }".to_owned()),
                examined: Some(examined),
                returned: Some(returned),
                ..filtered(json!({ "kind": "a" }))
            };
            assert_eq!(keys_of(&[operation(&given(100.0, 0.0))], vec![status()]), ["{ kind: 1 }"]);
            assert!(keys_of(&[operation(&given(90.0, 10.0))], vec![status()]).is_empty());
        }

        #[test]
        fn the_advices_are_listed_by_the_total_time_of_their_queries_the_largest_first() {
            let operations = [
                operation(&OperationGiven { millis: Some(4200.0), ..filtered(json!({ "a": int(1.0) })) }),
                operation(&OperationGiven { millis: Some(9000.0), ..filtered(json!({ "b": int(1.0) })) }),
            ];
            assert_eq!(keys_of(&operations, vec![status()]), ["{ b: 1 }", "{ a: 1 }"]);
        }
    }
}
