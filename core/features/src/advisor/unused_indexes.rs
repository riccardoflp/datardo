//! Ported from `src/features/advisor/unused-indexes.ts`
//! Feature: advisor.unused-indexes
//!
//! The indexes that were not used since their statistics started, when that is at least a day ago, and the hidden
//! ones. Unique and TTL indexes work without being read by queries and are never listed; an index whose uses are not
//! known (no privilege for `$indexStats`) is never listed either. Ported from Mongoster's `src/shared/advisor.ts`
//! (`unusedCandidate`, `observedLongEnough`, `UNUSED_AFTER_MS`).

use super::redundant_indexes::RedundantIndex;
use super::types::{AdvisorCollection, AdvisorIndex, UnusedAdvice, UnusedKind, collection_namespace};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// How long the statistics of an index must cover before it is called unused: 24 hours, in milliseconds.
pub const UNUSED_AFTER_MS: f64 = 24.0 * 3600.0 * 1000.0;

/// The unused and hidden indexes of a collection, and how many unused ones are too recent to tell.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnusedIndexes {
    /// The *unused* and *hidden* advices, in the server's order.
    pub advices: Vec<UnusedAdvice>,
    /// The unused indexes whose statistics started less than a day ago.
    pub too_recent: u64,
}

fn is_candidate(index: &AdvisorIndex) -> bool {
    index.uses == Some(0.0) && !index.unique && index.expire_after_seconds.is_none()
}

fn advice_of(kind: UnusedKind, collection: &AdvisorCollection, index: &AdvisorIndex) -> UnusedAdvice {
    UnusedAdvice {
        kind,
        id: format!(
            "{}:{}:{}",
            kind.as_str(),
            collection_namespace(&collection.database, &collection.collection),
            index.name
        ),
        database: collection.database.clone(),
        collection: collection.collection.clone(),
        index: index.clone(),
    }
}

/// Feature: advisor.unused-indexes — the *unused* and *hidden* advices of a collection, in the server's order.
#[must_use]
pub fn unused_indexes(collection: &AdvisorCollection, redundant: &[RedundantIndex], now: f64) -> UnusedIndexes {
    let skipped: HashSet<&str> = redundant.iter().map(|each| each.index.name.as_str()).collect();
    let mut advices = Vec::new();
    let mut too_recent = 0;
    for index in &collection.indexes {
        if index.name == "_id_" || skipped.contains(index.name.as_str()) || index.building {
            continue;
        }
        if index.hidden {
            advices.push(advice_of(UnusedKind::Hidden, collection, index));
        } else if is_candidate(index) {
            let long_enough = index.since.is_some_and(|since| now - since >= UNUSED_AFTER_MS);
            if long_enough {
                advices.push(advice_of(UnusedKind::Unused, collection, index));
            } else {
                too_recent += 1;
            }
        }
    }
    UnusedIndexes { advices, too_recent }
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/unused-indexes.test.ts`.

    mod advisor_unused_indexes {
        use super::super::*;
        use crate::advisor::analyze::advice;
        use crate::advisor::parts::advice_items::{ItemsInput, unused_item};
        use crate::advisor::parts::index_replies::read_indexes_of;
        use crate::advisor::parts::reading::AnalysisRead;
        use crate::advisor::read_indexes::ScopeIndexes;
        use crate::advisor::read_slow_operations::{LogSource, ScopeSlowOperations};
        use crate::advisor::redundant_indexes::redundant_indexes;
        use crate::advisor::show::{AdvisorPageState, view};
        use crate::advisor::testing::{DAY, HOUR, collection_of, id_index, index, recorded};
        use crate::advisor::types::{Advice, AdvisorConnection, Scope};
        use crate::connection::testing::assert_match;
        use crate::monitor::testing::{failed, local};
        use datardo_shared::js::date_utc;
        use datardo_shared::json::{Json, to_json};
        use datardo_shared::zone::LocalZone;
        use serde_json::json;

        fn items_input(scope: Scope) -> ItemsInput {
            ItemsInput {
                connection: local().saved.id,
                read_only: false,
                scope,
                now: now(),
                expanded: vec![],
                zone: LocalZone::UTC,
            }
        }

        /// 2026-11-18 12:00, UTC: the time of the worked examples.
        fn now() -> f64 {
            date_utc(2026, 10, 18, 12)
        }

        fn october() -> f64 {
            date_utc(2026, 9, 1, 0)
        }

        fn result_of(one: AdvisorIndex) -> (Vec<UnusedKind>, u64) {
            let collection = collection_of("shop.orders", vec![id_index(), one]);
            let result = unused_indexes(&collection, &redundant_indexes(&collection.indexes), now());
            (result.advices.iter().map(|each| each.kind).collect(), result.too_recent)
        }

        fn note(more: &Json) -> AdvisorIndex {
            index("note_1", &json!({ "note": 1 }), more)
        }

        #[test]
        fn each_case() {
            let mut id_used = id_index();
            id_used.uses = Some(0.0);
            id_used.since = Some(october());
            let cases: Vec<(&str, AdvisorIndex, Vec<UnusedKind>, u64)> = vec![
                (
                    "note_1, 0 uses since 12 days ago",
                    note(&json!({ "uses": 0, "since": now() - 12.0 * DAY })),
                    vec![UnusedKind::Unused],
                    0,
                ),
                (
                    "note_1, 0 uses for exactly 24 hours",
                    note(&json!({ "uses": 0, "since": now() - DAY })),
                    vec![UnusedKind::Unused],
                    0,
                ),
                ("note_1, 0 uses since 09:00", note(&json!({ "uses": 0, "since": now() - 3.0 * HOUR })), vec![], 1),
                ("note_1, 3 uses", note(&json!({ "uses": 3, "since": october() })), vec![], 0),
                (
                    "email_1 unique",
                    index("email_1", &json!({ "email": 1 }), &json!({ "unique": true, "uses": 0, "since": october() })),
                    vec![],
                    0,
                ),
                (
                    "at_1 TTL",
                    index(
                        "at_1",
                        &json!({ "at": 1 }),
                        &json!({ "expireAfterSeconds": 60, "uses": 0, "since": october() }),
                    ),
                    vec![],
                    0,
                ),
                (
                    "old_1 hidden, 40 uses",
                    index("old_1", &json!({ "old": 1 }), &json!({ "hidden": true, "uses": 40, "since": october() })),
                    vec![UnusedKind::Hidden],
                    0,
                ),
                ("note_1, uses not known", note(&json!({})), vec![], 0),
                ("_id_, 0 uses", id_used, vec![], 0),
            ];
            for (name, one, kinds, too_recent) in cases {
                assert_eq!(result_of(one), (kinds, too_recent), "{name}");
            }
        }

        #[test]
        fn a_redundant_index_is_not_listed_here_it_is_in_the_redundant_list() {
            let collection = collection_of(
                "shop.orders",
                vec![
                    index("status_1", &json!({ "status": 1 }), &json!({ "uses": 0, "since": october() })),
                    index(
                        "status_1_createdAt_-1",
                        &json!({ "status": 1, "createdAt": -1 }),
                        &json!({ "uses": 9, "since": october() }),
                    ),
                ],
            );
            assert!(unused_indexes(&collection, &redundant_indexes(&collection.indexes), now()).advices.is_empty());
        }

        #[test]
        fn note_1_unused_since_12_days_ago_says_so_on_the_page() {
            let collection =
                collection_of("shop.orders", vec![note(&json!({ "uses": 0, "since": now() - 12.0 * DAY }))]);
            let advices = unused_indexes(&collection, &[], now()).advices;
            let item = unused_item(&items_input(Scope::Database { database: "shop".to_owned() }), &advices[0]);
            let line = &item.lines[0];
            assert!(line.starts_with("Not used by any query since 12 days ago (") && line.ends_with(")."), "{line}");
            assert!(line.len() > "Not used by any query since 12 days ago ().".len(), "{line}");
        }

        #[test]
        fn two_candidates_of_3_hours_and_5_hours_give_no_advice_the_count_2_and_the_page_says_so() {
            let collection = collection_of(
                "shop.orders",
                vec![
                    id_index(),
                    index("a_1", &json!({ "a": 1 }), &json!({ "uses": 0, "since": now() - 3.0 * HOUR })),
                    index("b_1", &json!({ "b": 1 }), &json!({ "uses": 0, "since": now() - 5.0 * HOUR })),
                ],
            );
            assert_eq!(unused_indexes(&collection, &[], now()), UnusedIndexes { advices: vec![], too_recent: 2 });
            let connection = local();
            let shown = view(&AdvisorPageState {
                connection: AdvisorConnection {
                    id: connection.saved.id,
                    name: connection.saved.name,
                    read_only: false,
                },
                scope: Scope::Database { database: "shop".to_owned() },
                now: now(),
                analyzing: false,
                analyzed_at: None,
                read: Some(AnalysisRead::Read {
                    indexes: ScopeIndexes {
                        databases: vec!["shop".to_owned()],
                        profiled: vec![],
                        collections: vec![collection],
                        failed: vec![],
                    },
                    slow: ScopeSlowOperations {
                        operations: vec![],
                        profilers: vec![],
                        log: LogSource::Read { operations: 0 },
                        threshold: None,
                        oldest: None,
                    },
                }),
                expanded: vec![],
                zone: LocalZone::UTC,
            });
            let unused = shown.lists.map(|lists| lists.unused);
            let note = unused.as_ref().map(|unused| unused.note.as_str()).unwrap_or_default();
            assert!(
                note.contains(
                    "2 more indexes weren’t used yet, but their statistics started less than a day ago: check again later."
                ),
                "{note}"
            );
            assert_eq!(
                unused.and_then(|unused| unused.list.empty).as_deref(),
                Some("No index has been unused for a day or more.")
            );
        }

        #[test]
        fn without_the_privilege_for_index_stats_no_index_is_listed_as_unused_and_hidden_indexes_still_are() {
            let replies = [
                recorded("list-indexes"),
                failed("not authorized on shop to execute command", Some(13)),
                recorded("coll-stats"),
                recorded("estimated-document-count"),
            ];
            let collection = read_indexes_of("shop", "orders", &replies);
            let result = advice(&[collection], &[], now() + 365.0 * DAY);
            let of_kind = |kind: UnusedKind| -> Vec<String> {
                result
                    .advices
                    .iter()
                    .filter(|each| matches!(each, Advice::Unused(unused) if unused.kind == kind))
                    .map(|each| each.id().to_owned())
                    .collect()
            };
            assert!(of_kind(UnusedKind::Unused).is_empty());
            assert_eq!(of_kind(UnusedKind::Hidden), vec!["hidden:shop.orders:total_1".to_owned()]);
            assert_eq!(result.too_recent, 0);
        }

        #[test]
        fn an_index_hidden_from_the_page_is_listed_as_hidden_at_the_next_analysis_with_unhide() {
            let collection = collection_of(
                "shop.orders",
                vec![index("note_1", &json!({ "note": 1 }), &json!({ "hidden": true, "uses": 0, "since": october() }))],
            );
            let advices = unused_indexes(&collection, &[], now()).advices;
            assert_eq!(advices[0].id, "hidden:shop.orders:note_1");
            let item = unused_item(&items_input(Scope::Connection), &advices[0]);
            let labels: Vec<Json> = item.buttons.iter().map(|each| to_json(each)["label"].clone()).collect();
            assert_eq!(labels, vec![json!("Unhide"), json!("Drop…")]);
            assert_match(
                &item.buttons[0],
                &json!({ "feature": "index.hide", "args": { "index": "note_1", "hidden": false } }),
            );
        }
    }
}
