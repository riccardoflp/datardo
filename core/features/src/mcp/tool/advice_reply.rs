//! Ported from `src/features/mcp/tool/advice-reply.ts`
//! The reply of the app action `advisor.analyze`, which the tool `index_advice` writes (`mcp.performance-tools`): the
//! advice of the Index advisor (`advisor.analyze`) for the indexes and the slow operations its reads gave
//! (`advisor.read-indexes`, `advisor.read-slow-operations`), with the sentences of what could not be read. The main
//! process makes the reads; this puts their results in the shape the tool's text is written from.

use super::advice::{Advice, AdvisedIndex, AdvisorOperations, AdvisorReply, OperationsSource, ServedShape};
use crate::advisor::analyze::advice as advice_of;
use crate::advisor::read_indexes::ScopeIndexes;
use crate::advisor::read_slow_operations::{LogSource, ScopeSlowOperations};
use crate::advisor::text::sources as words;
use crate::advisor::types::{Advice as AdvisorAdvice, AdvisorIndex, AdvisorQuery, UnusedKind};
use crate::monitor::types::IndexKey;
use datardo_shared::json::{Json, JsonObject, to_json};

fn key_record(key: &IndexKey) -> JsonObject {
    key.iter().map(|each| (each.field.clone(), to_json(&each.value))).collect()
}

fn advised_index(index: &AdvisorIndex) -> AdvisedIndex {
    AdvisedIndex {
        name: index.name.clone(),
        key: key_record(&index.key),
        bytes: index.size,
        ops: index.uses,
        since: index.since,
    }
}

#[allow(clippy::cast_precision_loss)]
fn served_shape(query: &AdvisorQuery) -> ServedShape {
    ServedShape {
        kind: query.kind.clone(),
        shape: query.shape.clone(),
        count: query.operations as f64,
        avg_ms: query.average_millis,
        max_ms: query.example.millis,
        docs_examined: query.docs_examined,
        nreturned: query.returned,
        collscan: query.collection_scan,
        sort_stage: query.in_memory_sort,
    }
}

#[allow(clippy::cast_precision_loss)]
fn tool_advice(advice: &AdvisorAdvice) -> Advice {
    match advice {
        AdvisorAdvice::Create(advice) => Advice::Create {
            database: advice.database.clone(),
            collection: advice.collection.clone(),
            keys: advice.keys.iter().map(|each| (each.field.clone(), Json::from(each.value))).collect(),
            queries: advice.queries.iter().map(served_shape).collect(),
            count: advice.operations as f64,
            total_ms: advice.total_millis,
        },
        AdvisorAdvice::Redundant(advice) => Advice::Redundant {
            database: advice.database.clone(),
            collection: advice.collection.clone(),
            index: advised_index(&advice.index),
            by: advised_index(&advice.by),
        },
        AdvisorAdvice::Unused(advice) => {
            let (database, collection, index) =
                (advice.database.clone(), advice.collection.clone(), advised_index(&advice.index));
            match advice.kind {
                UnusedKind::Unused => Advice::Unused { database, collection, index },
                UnusedKind::Hidden => Advice::Hidden { database, collection, index },
            }
        }
    }
}

/// Where the slow operations came from, or the server's message when none could be read.
#[allow(clippy::cast_precision_loss)]
fn operations_of(slow: &ScopeSlowOperations) -> AdvisorOperations {
    let from_profiler: u64 = slow.profilers.iter().map(|each| each.operations).sum();
    if let (0, LogSource::Failed { message }) = (from_profiler, &slow.log) {
        return AdvisorOperations::Error { error: message.clone() };
    }
    AdvisorOperations::Read {
        count: slow.operations.len() as f64,
        source: if from_profiler > 0 { OperationsSource::Profiler } else { OperationsSource::Log },
        since: slow.oldest,
    }
}

/// The sentences of what could not be read: the profilers off, the server log, the profilers and the collections.
fn notes_of(indexes: &ScopeIndexes, slow: &ScopeSlowOperations) -> Vec<String> {
    let off: Vec<&str> = slow
        .profilers
        .iter()
        .filter(|each| each.level == Some(0.0) && each.operations == 0)
        .map(|each| each.database.as_str())
        .collect();
    let mut notes = Vec::new();
    if let LogSource::Failed { message } = &slow.log
        && !slow.operations.is_empty()
    {
        notes.push(words::log_unreadable(message));
    }
    if let Some(only) = off.first() {
        notes.push(if off.len() == 1 { words::profiler_off(only) } else { words::profilers_off(off.len() as u64) });
    }
    notes.extend(
        slow.profilers.iter().filter_map(|each| each.error.as_ref().map(|error| words::failed(&each.database, error))),
    );
    notes.extend(indexes.failed.iter().map(|each| words::failed(&each.namespace, &each.message)));
    notes
}

/// The reply of `advisor.analyze` for what the reads gave, at `now`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn advisor_reply(indexes: &ScopeIndexes, slow: &ScopeSlowOperations, now: f64) -> AdvisorReply {
    let all: Vec<&AdvisorIndex> = indexes.collections.iter().flat_map(|collection| &collection.indexes).collect();
    let result = advice_of(&indexes.collections, &slow.operations, now);
    AdvisorReply {
        collections: indexes.collections.len() as f64,
        indexes: all.len() as f64,
        index_bytes: all.iter().map(|index| index.size.unwrap_or(0.0)).sum(),
        operations: operations_of(slow),
        notes: notes_of(indexes, slow),
        advice: result.advices.iter().map(tool_advice).collect(),
        too_recent: result.too_recent as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advisor::read_slow_operations::ProfilerSource;
    use crate::advisor::testing::{DAY, MEGABYTE, OperationGiven, collection_of, id_index, index, operation};
    use crate::monitor::types::SlowQuery;
    use datardo_shared::js::date_utc;
    use serde_json::json;

    fn now() -> f64 {
        date_utc(2026, 10, 18, 12)
    }

    fn slow(operations: Vec<SlowQuery>, level: f64) -> ScopeSlowOperations {
        let oldest = (!operations.is_empty()).then(|| now() - DAY);
        ScopeSlowOperations {
            profilers: vec![ProfilerSource {
                database: "shop".to_owned(),
                level: Some(level),
                operations: operations.len() as u64,
                error: None,
            }],
            operations,
            log: LogSource::Read { operations: 0 },
            threshold: Some(100.0),
            oldest,
        }
    }

    mod advisor_analyze {
        use super::*;

        /// From `test/unit/advisor/page.test.ts`.
        #[test]
        fn gives_index_advice_the_advice_the_counts_and_where_the_slow_operations_came_from() {
            let indexes = ScopeIndexes {
                databases: vec!["shop".to_owned()],
                profiled: vec!["shop".to_owned()],
                collections: vec![collection_of(
                    "shop.orders",
                    vec![
                        id_index(),
                        index(
                            "note_1",
                            &json!({ "note": 1 }),
                            &json!({ "size": MEGABYTE, "uses": 0, "since": now() - 12.0 * DAY }),
                        ),
                    ],
                )],
                failed: Vec::new(),
            };
            let given = OperationGiven {
                filter: Some(json!({ "customerId": { "$numberInt": "42" } })),
                ..OperationGiven::default()
            };
            let reply = to_json(&advisor_reply(&indexes, &slow(vec![operation(&given)], 1.0), now()));
            assert_eq!(reply["collections"], json!(1));
            assert_eq!(reply["indexes"], json!(2));
            assert_eq!(
                reply["operations"],
                json!({ "count": 1, "source": "profiler", "since": datardo_shared::json::js_number(now() - DAY) })
            );
            assert_eq!(reply["notes"], json!([]));
            assert_eq!(reply["tooRecent"], json!(0));
            let kinds: Vec<_> = reply["advice"].as_array().unwrap().iter().map(|each| each["kind"].clone()).collect();
            assert_eq!(kinds, [json!("create"), json!("unused")]);
            assert_eq!(reply["advice"][0]["database"], json!("shop"));
            assert_eq!(reply["advice"][0]["collection"], json!("orders"));
            assert_eq!(reply["advice"][0]["keys"], json!({ "customerId": 1 }));
        }

        /// From `test/unit/advisor/page.test.ts`.
        #[test]
        fn says_that_the_profiler_is_off_and_that_the_server_log_could_not_be_read() {
            let indexes = ScopeIndexes {
                databases: vec!["shop".to_owned()],
                profiled: vec![],
                collections: vec![],
                failed: vec![],
            };
            let reply = advisor_reply(
                &indexes,
                &ScopeSlowOperations {
                    log: LogSource::Failed { message: "not authorized on admin to execute command".to_owned() },
                    ..slow(Vec::new(), 0.0)
                },
                now(),
            );
            assert_eq!(to_json(&reply.operations), json!({ "error": "not authorized on admin to execute command" }));
            assert!(reply.notes.join(" ").contains("The profiler of shop is off"));
        }
    }
}
