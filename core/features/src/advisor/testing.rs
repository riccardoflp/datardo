//! What the unit tests of the Index advisor build their inputs from (`test/unit/advisor/context.ts`): indexes and
//! collections as `advisor.read-indexes` returns them, slow operations read from documents of `system.profile` as the
//! server writes them, and the replies recorded from MongoDB 8.2 (`tests/fixtures/advisor/mongodb-8.2-advisor-*.json`).
//! The connections, the context and the values of Extended JSON are the Monitor page's (`monitor::testing`). The
//! states and the advices `test/unit/advisor/show.test.ts` draws the page from are here too, for the tests of the
//! parts of the page.

#![allow(dead_code, reason = "the helpers of every test of the area, some used by few")]

use crate::advisor::analyze::advice;
use crate::advisor::parts::advice_items::ItemsInput;
use crate::advisor::parts::reading::AnalysisRead;
use crate::advisor::read_indexes::ScopeIndexes;
use crate::advisor::read_slow_operations::{LogSource, ProfilerSource, ScopeSlowOperations};
use crate::advisor::show::AdvisorPageState;
use crate::advisor::types::{
    Advice, AdvisorCollection, AdvisorConnection, AdvisorIndex, CreateAdvice, FailedCollection, Scope,
};
use crate::connection::testing::{from_json, merged};
use crate::monitor::parts::ejson::int;
use crate::monitor::parts::slow_query_records::from_profile_document;
use crate::monitor::testing::{NOW, local, production};
use crate::monitor::types::{SlowQuery, index_key_of};
use datardo_shared::js::{date_utc, js_number_text};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::zone::LocalZone;
use serde_json::json;

/// A day, in milliseconds.
pub(crate) const DAY: f64 = 86_400_000.0;

/// An hour, in milliseconds.
pub(crate) const HOUR: f64 = 3_600_000.0;

/// A megabyte, in bytes.
pub(crate) const MEGABYTE: f64 = 1024.0 * 1024.0;

/// A reply recorded from MongoDB 8.2 by `test/integration/advisor/record-replies.test.ts`: `list-indexes`, …
#[track_caller]
pub(crate) fn recorded(name: &str) -> Json {
    let text = match name {
        "coll-stats" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-coll-stats.json"),
        "estimated-document-count" => {
            include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-estimated-document-count.json")
        }
        "get-log" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-get-log.json"),
        "index-stats" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-index-stats.json"),
        "list-collections" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-list-collections.json"),
        "list-databases" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-list-databases.json"),
        "list-indexes" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-list-indexes.json"),
        "profile-status" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-profile-status.json"),
        "system-profile" => include_str!("../../tests/fixtures/advisor/mongodb-8.2-advisor-system-profile.json"),
        _ => panic!("no recorded reply {name}"),
    };
    match serde_json::from_str(text) {
        Ok(reply) => reply,
        Err(error) => panic!("not JSON: {error}"),
    }
}

/// An index with its keys (`{ status: 1, createdAt: -1 }`), plain unless `more` says otherwise.
#[track_caller]
pub(crate) fn index(name: &str, key: &Json, more: &Json) -> AdvisorIndex {
    let plain = AdvisorIndex {
        name: name.to_owned(),
        key: index_key_of(key),
        unique: false,
        sparse: false,
        hidden: false,
        expire_after_seconds: None,
        partial_filter_expression: None,
        collation: None,
        size: None,
        uses: None,
        since: None,
        building: false,
    };
    from_json(merged(to_json(&plain), more))
}

/// `_id_ { _id: 1 }`.
pub(crate) fn id_index() -> AdvisorIndex {
    index("_id_", &json!({ "_id": 1 }), &json!({ "unique": true }))
}

/// A collection of a `shop.orders`-like namespace with its indexes.
pub(crate) fn collection_of(namespace: &str, indexes: Vec<AdvisorIndex>) -> AdvisorCollection {
    let (database, collection) = namespace.split_once('.').unwrap_or((namespace, ""));
    AdvisorCollection { database: database.to_owned(), collection: collection.to_owned(), indexes, documents: None }
}

/// What a slow operation is made of.
#[derive(Clone, Debug, Default)]
pub(crate) struct OperationGiven {
    pub(crate) namespace: Option<String>,
    pub(crate) filter: Option<Json>,
    pub(crate) sort: Option<Json>,
    pub(crate) pipeline: Option<Vec<Json>>,
    pub(crate) millis: Option<f64>,
    pub(crate) examined: Option<f64>,
    pub(crate) returned: Option<f64>,
    pub(crate) plan: Option<String>,
    pub(crate) in_memory_sort: bool,
    /// A `getMore` of the cursor this `find` opened.
    pub(crate) get_more: bool,
    /// When it ran, in milliseconds since 1970.
    pub(crate) time: Option<f64>,
}

fn command_of(collection: &str, given: &OperationGiven) -> Json {
    match &given.pipeline {
        None => {
            let mut command =
                json!({ "find": collection, "filter": given.filter.clone().unwrap_or_else(|| json!({})) });
            if let (Some(sort), Some(fields)) = (&given.sort, command.as_object_mut()) {
                fields.insert("sort".to_owned(), sort.clone());
            }
            command
        }
        Some(pipeline) => json!({ "aggregate": collection, "pipeline": pipeline, "cursor": {} }),
    }
}

/// An Int32 as the tests of the TypeScript write it, `{ $numberInt: String(value) }`: a value that is not whole (the
/// `3000 / 9` ms of a test) keeps its fraction.
fn written_int(value: f64) -> Json {
    json!({ "$numberInt": js_number_text(value) })
}

/// A document of `system.profile` as the server writes it.
pub(crate) fn profile_document(given: &OperationGiven) -> Json {
    let namespace = given.namespace.clone().unwrap_or_else(|| "shop.orders".to_owned());
    let collection = namespace.split_once('.').map_or(namespace.as_str(), |(_, rest)| rest).to_owned();
    let command = command_of(&collection, given);
    let op = if given.get_more {
        "getmore"
    } else if given.pipeline.is_none() {
        "query"
    } else {
        "command"
    };
    let mut document = JsonObject::new();
    let mut put = |name: &str, value: Json| {
        document.insert(name.to_owned(), value);
    };
    put("op", json!(op));
    put("ns", json!(namespace));
    if given.get_more {
        put("command", json!({ "getMore": { "$numberLong": "1" }, "collection": collection }));
        put("originatingCommand", command);
    } else {
        put("command", command);
    }
    put("docsExamined", written_int(given.examined.unwrap_or(0.0)));
    put("nreturned", written_int(given.returned.unwrap_or(0.0)));
    if given.in_memory_sort {
        put("hasSortStage", json!(true));
    }
    put("planSummary", json!(given.plan.clone().unwrap_or_else(|| "COLLSCAN".to_owned())));
    put("millis", written_int(given.millis.unwrap_or(200.0)));
    let time = given.time.unwrap_or_else(|| date_utc(2026, 10, 17, 12));
    put("ts", json!({ "$date": { "$numberLong": js_number_text(time) } }));
    Json::Object(document)
}

/// A slow operation, read from its document of `system.profile`.
pub(crate) fn operation(given: &OperationGiven) -> SlowQuery {
    from_profile_document(&profile_document(given))
}

/// The same operation several times.
pub(crate) fn times(count: usize, given: &OperationGiven) -> Vec<SlowQuery> {
    (0..count).map(|_| operation(given)).collect()
}

/// `shop.orders` with `_id_` and `status_1` of a megabyte: the collection of `test/unit/advisor/show.test.ts`.
pub(crate) fn orders() -> AdvisorCollection {
    collection_of(
        "shop.orders",
        vec![id_index(), index("status_1", &json!({ "status": 1 }), &json!({ "size": MEGABYTE }))],
    )
}

/// The indexes of a scope of `shop`, profiled, with these collections and failures.
pub(crate) fn indexes_of(collections: Vec<AdvisorCollection>, failed: Vec<FailedCollection>) -> ScopeIndexes {
    ScopeIndexes { databases: vec!["shop".to_owned()], profiled: vec!["shop".to_owned()], collections, failed }
}

/// No slow operation: the profiler of `shop` on and empty, the server log read and empty, the threshold 100 ms.
pub(crate) fn slow_of() -> ScopeSlowOperations {
    ScopeSlowOperations {
        operations: vec![],
        profilers: vec![profiler("shop", 1.0, 0)],
        log: LogSource::Read { operations: 0 },
        threshold: Some(100.0),
        oldest: None,
    }
}

/// What the profiler of a database gave.
pub(crate) fn profiler(database: &str, level: f64, operations: u64) -> ProfilerSource {
    ProfilerSource { database: database.to_owned(), level: Some(level), operations, error: None }
}

/// The page of a scope analyzed at [`NOW`], on Local, or on Production when read-only.
pub(crate) fn state_of(
    scope: Scope,
    indexes: ScopeIndexes,
    slow: ScopeSlowOperations,
    read_only: bool,
) -> AdvisorPageState {
    let connection = if read_only { production() } else { local() };
    AdvisorPageState {
        connection: AdvisorConnection { id: connection.saved.id, name: connection.saved.name, read_only },
        scope,
        now: NOW,
        analyzing: false,
        analyzed_at: Some(NOW),
        read: Some(AnalysisRead::Read { indexes, slow }),
        expanded: vec![],
        zone: LocalZone::UTC,
    }
}

/// Seven finds by `customerId` sorted by `createdAt`, of 350 ms each.
pub(crate) fn by_customer() -> Vec<SlowQuery> {
    times(
        7,
        &OperationGiven {
            filter: Some(json!({ "customerId": int(42.0) })),
            sort: Some(json!({ "createdAt": int(-1.0) })),
            millis: Some(350.0),
            ..OperationGiven::default()
        },
    )
}

/// The scope of `shop`.
pub(crate) fn shop() -> Scope {
    Scope::Database { database: "shop".to_owned() }
}

/// What the items are drawn for, at [`NOW`], on Local, or on Production when read-only.
pub(crate) fn items_input(scope: Scope, read_only: bool) -> ItemsInput {
    ItemsInput {
        connection: if read_only { production() } else { local() }.saved.id,
        read_only,
        scope,
        now: NOW,
        expanded: vec![],
        zone: LocalZone::UTC,
    }
}

/// The index to create of [`by_customer`] on [`orders`].
#[track_caller]
pub(crate) fn create_advice() -> CreateAdvice {
    match advice(&[orders()], &by_customer(), NOW).advices.into_iter().next() {
        Some(Advice::Create(first)) => *first,
        _ => panic!("Expected an index to create."),
    }
}
