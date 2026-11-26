//! Ported from `src/features/history/oplog-window.ts`
//! Feature: history.oplog-window
//!
//! Checks that the writes of a document can be read from an oplog, and reads the oplog's first and last oplog entry:
//! `db.adminCommand({ hello: 1 })`, `db.getSiblingDB("shop").getCollectionInfos({ name: "orders" })`, and the first
//! and the last entry of `local.oplog.rs` in natural order, with their timestamp and wall clock time only.
//!
//! Started with `{ connection, database, collection }`. A connection whose server is already known as a standalone or
//! a mongos is refused before anything is sent; otherwise `parse` says it, from `hello`. A user who cannot read the
//! `local` database gets an error from the server, which [`oplog_read_refusal`] turns into the card's refusal.

use super::document_writes::{date_of, timestamp_of};
use super::text::oplog_text;
use super::types::{is_record, object_of};
use datardo_shared::connection::{MongoTopology, ServerInfo};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::ids::{ConnectionId, RefusalCode};
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long each request may take on the server (Datardo's choice).
pub const OPLOG_WINDOW_TIME_LIMIT_MS: u64 = 10_000;

/// The collection the history is of.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HistoryPlace {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// One oplog entry's place in time: its timestamp, and its wall clock time (or the seconds of its timestamp).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct OplogPoint {
    /// The seconds of its timestamp.
    #[serde(serialize_with = "serialize_js_number")]
    pub t: f64,
    /// The order within them.
    #[serde(serialize_with = "serialize_js_number")]
    pub i: f64,
    /// In milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
}

/// The oplog's first and last oplog entry; neither for an empty oplog.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct OplogEnds {
    /// The first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<OplogPoint>,
    /// The last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<OplogPoint>,
}

/// A refusal, as a Read gives it back in its result: `{ kind: "refuse", code, message }`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "refuse")]
pub struct Refusal {
    /// The code, written whole where it is raised.
    pub code: RefusalCode,
    /// What the user is shown.
    pub message: String,
}

impl Refusal {
    /// A refusal with its code written whole.
    #[must_use]
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: RefusalCode::from(code), message: message.into() }
    }
}

/// What `parse` gives: the first and the last oplog entry (neither for an empty oplog), or a refusal.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum OplogWindow {
    /// The oplog's ends.
    Window {
        /// The first oplog entry.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first: Option<OplogPoint>,
        /// The last oplog entry.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last: Option<OplogPoint>,
    },
    /// Why there is no oplog to read.
    Refused {
        /// The refusal.
        refusal: Refusal,
    },
}

/// The place a read of the history is started on, from its arguments; `None` when they do not name one.
#[must_use]
pub fn place_of(args: &Json) -> Option<HistoryPlace> {
    let fields = object_of(Some(args));
    let text = |key: &str| fields.get(key).and_then(Json::as_str).map(str::to_owned);
    Some(HistoryPlace { connection: text("connection")?, database: text("database")?, collection: text("collection")? })
}

fn standalone() -> Refusal {
    Refusal::new("history.oplog-window/standalone", oplog_text::STANDALONE)
}

fn sharded() -> Refusal {
    Refusal::new("history.oplog-window/sharded", oplog_text::SHARDED)
}

/// The query of the first (`1`) or the last (`-1`) oplog entry.
#[must_use]
pub fn oplog_end_request(order: i32) -> MongoRequest {
    MongoRequest {
        database: "local".to_owned(),
        collection: Some("oplog.rs".to_owned()),
        method: "find".to_owned(),
        arguments: vec![
            json!({}),
            json!({
                "projection": { "ts": { "$numberInt": "1" }, "wall": { "$numberInt": "1" } },
                "sort": { "$natural": { "$numberInt": order.to_string() } },
            }),
        ],
        limit: Some(1),
        time_limit_ms: Some(OPLOG_WINDOW_TIME_LIMIT_MS),
        session: None,
    }
}

/// The four requests, in the order `parse` reads their replies.
#[must_use]
pub fn oplog_window_requests(place: &HistoryPlace) -> Vec<MongoRequest> {
    vec![
        MongoRequest {
            database: "admin".to_owned(),
            collection: None,
            method: "runCommand".to_owned(),
            arguments: vec![json!({ "hello": { "$numberInt": "1" } })],
            limit: None,
            time_limit_ms: Some(OPLOG_WINDOW_TIME_LIMIT_MS),
            session: None,
        },
        MongoRequest {
            database: place.database.clone(),
            collection: None,
            method: "listCollections".to_owned(),
            arguments: vec![json!({ "name": place.collection }), json!({ "nameOnly": false })],
            limit: None,
            time_limit_ms: Some(OPLOG_WINDOW_TIME_LIMIT_MS),
            session: None,
        },
        oplog_end_request(1),
        oplog_end_request(-1),
    ]
}

/// The refusal as the outcome a Read's `request` returns.
fn refused(refusal: Refusal) -> ReadStart {
    ReadStart::Outcome(refuse(refusal.code.as_str(), refusal.message))
}

/// Feature: history.oplog-window — the four requests; a refusal when the server is known to have no oplog.
///
/// # Errors
///
/// The arguments do not name a connection, a database and a collection.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let Some(place) = place_of(args) else {
        return Err(Failure::new("history.oplog-window needs a connection, a database and a collection."));
    };
    let server = context.state.connections.live.get(&place.connection).and_then(|live| live.server.as_ref());
    if let Some(ServerInfo::Mongodb(info)) = server {
        match info.topology {
            MongoTopology::Standalone => return Ok(refused(standalone())),
            MongoTopology::Sharded => return Ok(refused(sharded())),
            MongoTopology::ReplicaSet { .. } => {}
        }
    }
    let connection = ConnectionId::from(place.connection.as_str());
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: oplog_window_requests(&place)
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(each) })
            .collect(),
        failed_requests: None,
    }))
}

/// The place in time of an oplog entry as the oplog gives it.
#[must_use]
pub fn oplog_point(entry: Option<&Json>) -> Option<OplogPoint> {
    let entry = entry.filter(|entry| is_record(Some(entry)))?;
    let ts = entry.get("ts")?;
    let (t, i) = timestamp_of(Some(ts));
    Some(OplogPoint { t, i, time: date_of(entry.get("wall")).unwrap_or(t * 1000.0) })
}

fn first_of(reply: Option<&Json>) -> Option<&Json> {
    reply.and_then(Json::as_array).and_then(|items| items.first())
}

fn is_view(reply: Option<&Json>) -> bool {
    let info = first_of(reply);
    is_record(info) && object_of(info).get("type").and_then(Json::as_str) == Some("view")
}

/// The oplog's first and last oplog entry, or why there is no oplog to read, from the four replies as JSON.
#[must_use]
pub fn oplog_window(replies: &[Json], args: &Json) -> OplogWindow {
    let said = object_of(replies.first());
    if said.get("msg").and_then(Json::as_str) == Some("isdbgrid") {
        return OplogWindow::Refused { refusal: sharded() };
    }
    if !matches!(said.get("setName"), Some(Json::String(_))) {
        return OplogWindow::Refused { refusal: standalone() };
    }
    if is_view(replies.get(1)) {
        let collection = place_of(args).map(|place| place.collection).unwrap_or_default();
        return OplogWindow::Refused {
            refusal: Refusal::new("history.oplog-window/view", oplog_text::view(&collection)),
        };
    }
    OplogWindow::Window { first: oplog_point(first_of(replies.get(2))), last: oplog_point(first_of(replies.get(3))) }
}

/// Feature: history.oplog-window — the oplog's first and last oplog entry, or why there is no oplog to read.
///
/// # Errors
///
/// None: every reply is read.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&oplog_window(&replies, args)))
}

/// The code and the text of an error, whatever threw it.
#[derive(Clone, PartialEq, Debug)]
pub struct ErrorFacts {
    /// Its code, when it has a number for one.
    pub code: Option<f64>,
    /// Its message.
    pub text: String,
}

/// The code and the text of an error, given as the JSON of what was thrown: `{ code, message }`.
#[must_use]
pub fn error_facts(error: &Json) -> ErrorFacts {
    let Some(record) = error.as_object() else {
        if error.is_array() {
            return ErrorFacts { code: None, text: String::new() };
        }
        return ErrorFacts { code: None, text: json_text(error) };
    };
    let text = record.get("message").and_then(Json::as_str).unwrap_or_default().to_owned();
    let code = record.get("code").and_then(Json::as_f64);
    ErrorFacts { code, text }
}

/// Whether an error says the user may not read what was asked: code 13, or *not authorized*.
#[must_use]
pub fn is_not_authorized(error: &Json) -> bool {
    let facts = error_facts(error);
    // `/not authorized|unauthorized/iu`: no other character folds to the letters of these words.
    let text = facts.text.to_ascii_lowercase();
    facts.code == Some(13.0) || text.contains("not authorized") || text.contains("unauthorized")
}

/// The refusal of an error of reading the oplog, when it is that the user may not; `None` otherwise.
#[must_use]
pub fn oplog_read_refusal(error: &Json) -> Option<Refusal> {
    is_not_authorized(error).then(|| Refusal::new("history.oplog-window/not-authorized", oplog_text::NOT_AUTHORIZED))
}

/// The feature, as the runner starts it.
#[must_use]
pub fn feature() -> ReadFeature {
    ReadFeature { id: "history.oplog-window", request, parse, after: None }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_oplog_window {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of, started};
        use crate::history::testing::{local, mongo_state, recorded};
        use datardo_shared::target::Target;

        fn place() -> Json {
            json!({ "connection": local().saved.id.as_str(), "database": "history-record", "collection": "orders" })
        }

        fn window() -> Json {
            recorded("history-oplog-window")
        }

        #[test]
        fn refuses_a_server_known_as_a_standalone_or_a_mongos_before_sending_anything() {
            for (topology, code) in
                [("standalone", "history.oplog-window/standalone"), ("sharded", "history.oplog-window/sharded")]
            {
                let context = context_of("history.oplog-window", mongo_state(topology), Target::App);
                assert_match(&started(request(&context, &place())), &json!({ "kind": "refuse", "code": code }));
            }
            let context = context_of("history.oplog-window", mongo_state("standalone"), Target::App);
            assert_match(
                &started(request(&context, &place())),
                &json!({ "message": "A standalone server has no oplog, so there is no history of the writes: it needs a replica set. A single-node one is enough (mongod --replSet rs0, then rs.initiate())." }),
            );
        }

        #[test]
        fn asks_hello_the_collection_and_the_first_and_last_oplog_entry() {
            let context = context_of("history.oplog-window", mongo_state("replica-set"), Target::App);
            let outcome = started(request(&context, &place()));
            assert_eq!(outcome["kind"], "engine");
            let methods: Vec<Json> = outcome["requests"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|each| each["request"]["method"].clone())
                .collect();
            assert_eq!(methods, vec![json!("runCommand"), json!("listCollections"), json!("find"), json!("find")]);
        }

        #[test]
        fn reads_the_first_and_the_last_oplog_entry_of_the_recorded_replica_set() {
            let window = window();
            let replies =
                [window["hello"].clone(), window["infos"].clone(), window["first"].clone(), window["last"].clone()];
            let OplogWindow::Window { first, last } = oplog_window(&replies, &place()) else {
                unreachable!("expected a window");
            };
            let last_t = last.map_or(0.0, |last| last.t);
            assert!(first.is_some_and(|first| first.t <= last_t));
            assert!(last.is_some_and(|last| last.time > 0.0));
        }

        #[test]
        fn says_a_mongos_a_standalone_and_a_view_from_the_replies() {
            let sharded = recorded("sharded-hello");
            let standalone = recorded("standalone-hello");
            let empty = json!([]);
            assert_match(
                &oplog_window(&[sharded, empty.clone(), empty.clone(), empty.clone()], &place()),
                &json!({ "refusal": { "code": "history.oplog-window/sharded" } }),
            );
            assert_match(
                &oplog_window(&[standalone, empty.clone(), empty.clone(), empty.clone()], &place()),
                &json!({ "refusal": { "code": "history.oplog-window/standalone" } }),
            );
            let view = json!([{ "name": "orders", "type": "view" }]);
            assert_match(
                &oplog_window(&[window()["hello"].clone(), view, empty.clone(), empty], &place()),
                &json!({ "refusal": {
                    "code": "history.oplog-window/view",
                    "message": "orders is a view: its documents are written in its source collection. Open the history from there.",
                } }),
            );
        }

        #[test]
        fn turns_an_error_of_permission_into_its_refusal_and_leaves_any_other() {
            assert_eq!(
                oplog_read_refusal(&json!({ "code": 13, "message": "not authorized on local" }))
                    .map(|refusal| refusal.code.as_str().to_owned()),
                Some("history.oplog-window/not-authorized".to_owned())
            );
            assert_eq!(oplog_read_refusal(&json!({ "code": 2, "message": "BadValue" })), None);
        }
    }
}
