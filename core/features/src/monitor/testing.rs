//! What the unit tests of the Monitor page build their inputs from (`test/unit/monitor/context.ts`): the MongoDB
//! connections Local (allows writes), Production (read-only) and Cluster (through a mongos), a context on one of
//! them, the replies recorded from MongoDB 8.2 (`tests/fixtures/monitor/mongodb-8.2-monitor-*.json`) and the values
//! of canonical Extended JSON.

#![allow(dead_code, reason = "the helpers of every test of the area, some used by few")]

use crate::connection::testing::{from_json, mongo_connection, state_with};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    Answers, Context, ContinuingRead, Decided, Outcome, Plan, Platform, ReadNext, ReadRequest, ReadStart, ReadStep,
    Reply, StartedBy,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// Local: a MongoDB connection that allows writes.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(&json!({}))
}

/// Production: a read-only MongoDB connection.
pub(crate) fn production() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-production", "name": "Production", "readOnly": true }))
}

/// Cluster: a MongoDB connection through a mongos.
pub(crate) fn cluster() -> ConnectionView {
    mongo_connection(&json!({ "id": "c-cluster", "name": "Cluster" }))
}

/// The app's state with the three connections connected, Local current; Cluster reaches a mongos.
pub(crate) fn monitor_state() -> AppState {
    let mut state = state_with(
        &[local(), production(), cluster()],
        &[("c-local", "connected"), ("c-production", "connected"), ("c-cluster", "connected")],
        true,
    );
    let server = |topology: &str| {
        json!({ "state": "connected",
            "server": { "engine": "mongodb", "version": "8.2.0", "topology": { "kind": topology }, "hosts": [] } })
    };
    state.connections.live.insert("c-local", from_json(server("standalone")));
    state.connections.live.insert("c-cluster", from_json(server("sharded")));
    state.nav.current = Some(ConnectionId::from("c-local"));
    state
}

/// 14:00:00 on 17 November 2026, UTC: the time of the tests.
pub(crate) const NOW: f64 = 1_794_924_000_000.0;

/// A context of a feature started on a connection, at [`NOW`].
pub(crate) fn context_on(feature: &str, connection: &ConnectionView, state: AppState) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Connection { connection: connection.saved.id.clone() },
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of a feature started on Local, in [`monitor_state`].
pub(crate) fn context_of(feature: &str) -> Context {
    context_on(feature, &local(), monitor_state())
}

/// The arguments a feature is started with, as the answers carry them.
pub(crate) fn started_with(args: Json) -> Answers {
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), args);
    answers
}

/// The value of a feature, or a failure of the test.
#[track_caller]
pub(crate) fn decided<T>(result: Decided<T>) -> T {
    match result {
        Ok(value) => value,
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// The plan of an outcome, or a failure of the test.
#[track_caller]
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match decided(outcome) {
        Outcome::Run { plan } => *plan,
        other => panic!("Expected a plan, got {}", to_json(&other)),
    }
}

/// The requests a Read sends, or a failure of the test.
#[track_caller]
pub(crate) fn requests_of(read: Decided<ReadStart>) -> Vec<MongoRequest> {
    match decided(read) {
        ReadStart::Request(ReadRequest::Engine { requests, .. }) => requests
            .into_iter()
            .map(|each| match each.request {
                EngineRequest::Mongodb(request) => request,
                EngineRequest::Redis(_) => panic!("Expected a request to MongoDB."),
            })
            .collect(),
        ReadStart::Request(ReadRequest::App { .. }) => panic!("Expected requests to the engine, got app."),
        ReadStart::Outcome(outcome) => panic!("Expected requests to the engine, got {}", to_json(&outcome)),
    }
}

/// What a continuing read of the Stats section did, carried through as the runner carries it (D84): the requests of
/// each call, in order, and each delta it sent to the window.
pub(crate) struct StatsContinued {
    /// The requests of each call.
    pub calls: Vec<Vec<MongoRequest>>,
    /// The deltas that were not `null`.
    pub deltas: Vec<Json>,
}

impl StatsContinued {
    /// The result of the intent: the last delta sent.
    #[track_caller]
    pub(crate) fn result(&self) -> &Json {
        self.deltas.last().unwrap_or_else(|| panic!("no delta was sent"))
    }
}

/// Carries a continuing read from `args` to its end, each request answered by `answer`, as the runner would.
#[track_caller]
pub(crate) fn continue_stats(
    read: ContinuingRead,
    args: Json,
    answer: impl Fn(&MongoRequest) -> Json,
) -> StatsContinued {
    let context = context_of(read.read.id);
    let mut continued = StatsContinued { calls: Vec::new(), deltas: Vec::new() };
    let mut args = args;
    for _ in 0..1000 {
        let requests = requests_of((read.read.request)(&context, &args));
        let replies: Vec<Reply> = requests.iter().map(|request| Reply::Mongo(answer(request))).collect();
        continued.calls.push(requests);
        let result = decided((read.read.parse)(&replies, &args));
        let ReadStep { delta, next } = (read.next)(&context, &result, &args);
        if !delta.is_null() {
            continued.deltas.push(delta);
        }
        match next {
            ReadNext::Continue(following) => args = following,
            ReadNext::Pause(_) | ReadNext::End => return continued,
        }
    }
    panic!("the read did not end");
}

/// A reply recorded from MongoDB 8.2 by `test/integration/monitor/record-*.test.ts`: `current-op`, …
#[track_caller]
pub(crate) fn recorded(name: &str) -> Json {
    let text = match name {
        "coll-stats" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-coll-stats.json"),
        "current-op-idle" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-current-op-idle.json"),
        "current-op" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-current-op.json"),
        "db-stats" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-db-stats.json"),
        "get-log" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-get-log.json"),
        "hello-replica-set" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-hello-replica-set.json"),
        "hello-standalone" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-hello-standalone.json"),
        "list-collections" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-list-collections.json"),
        "list-databases" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-list-databases.json"),
        "oplog-coll-stats" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-oplog-coll-stats.json"),
        "oplog-first" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-oplog-first.json"),
        "oplog-last" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-oplog-last.json"),
        "oplog-recent" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-oplog-recent.json"),
        "profile-status" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-profile-status.json"),
        "repl-set-get-config" => {
            include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-repl-set-get-config.json")
        }
        "repl-set-get-status" => {
            include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-repl-set-get-status.json")
        }
        "repl-set-get-status-standalone" => {
            include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-repl-set-get-status-standalone.json")
        }
        "server-status" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-server-status.json"),
        "sharding-state-replica-set" => {
            include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-sharding-state-replica-set.json")
        }
        "system-profile" => include_str!("../../tests/fixtures/monitor/mongodb-8.2-monitor-system-profile.json"),
        _ => panic!("no recorded reply {name}"),
    };
    match serde_json::from_str(text) {
        Ok(reply) => reply,
        Err(error) => panic!("not JSON: {error}"),
    }
}

/// An error reply, as `parse` receives it in place of the reply of a request that failed.
pub(crate) fn failed(message: &str, code: Option<i64>) -> Json {
    match code {
        None => json!({ "kind": "error", "message": message }),
        Some(code) => json!({ "kind": "error", "message": message, "code": code }),
    }
}

/// An Int32 of canonical Extended JSON.
pub(crate) fn int(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// A Long of canonical Extended JSON.
pub(crate) fn long(value: i64) -> Json {
    json!({ "$numberLong": value.to_string() })
}

/// A Double of canonical Extended JSON, written as JavaScript writes the number.
pub(crate) fn double(value: f64) -> Json {
    json!({ "$numberDouble": datardo_shared::text_units::js_number_text(value) })
}

/// A date of canonical Extended JSON, from an ISO text.
#[track_caller]
pub(crate) fn date(iso: &str) -> Json {
    let Some(milliseconds) = crate::monitor::parts::ejson::parsed_date(iso) else {
        panic!("not a date: {iso}");
    };
    json!({ "$date": { "$numberLong": datardo_shared::text_units::js_number_text(milliseconds) } })
}

/// A timestamp of canonical Extended JSON.
pub(crate) fn timestamp(t: i64, i: i64) -> Json {
    json!({ "$timestamp": { "t": t, "i": i } })
}

/// A slow operation built for the tests of the Slow queries section (`test/unit/monitor/slow-query-builder.ts`): the
/// fields given, the others of a `find` of `{ status: "paid" }` on `shop.orders`, its shape made by
/// `monitor.query-shape` unless given.
#[track_caller]
pub(crate) fn slow_query(fields: &Json) -> crate::monitor::types::SlowQuery {
    use crate::connection::testing::merged;
    let kind = fields.get("kind").and_then(Json::as_str).unwrap_or("find").to_owned();
    let query = fields.get("query").cloned().unwrap_or_else(|| json!({ "filter": { "status": "paid" } }));
    let parts: crate::monitor::types::QueryParts = from_json(query.clone());
    let shape = match fields.get("shape").and_then(Json::as_str) {
        Some(shape) => shape.to_owned(),
        None => crate::monitor::query_shape::query_shape(&kind, &parts),
    };
    let base = json!({
        "source": "profiler",
        "time": NOW,
        "namespace": "shop.orders",
        "getMore": false,
        "millis": 100,
        "inMemorySort": false,
        "command": format!("{{ {kind}: \"orders\" }}"),
        "record": { "op": kind },
    });
    from_json(merged(merged(base, fields), &json!({ "kind": kind, "query": query, "shape": shape })))
}
