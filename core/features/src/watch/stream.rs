//! Ported from `src/features/watch/stream.ts`
//! Feature: watch.stream
//!
//! Opens the change stream on what is watched, with the pipeline of **Filter** (`watch.pipeline`) and the options of
//! the page, and turns each batch it gives into the change events of the list (`watch.event-summary`).
//!
//! [`request`] gives the stream to open: `watch` on the collection, on the database, or, with the database `admin`
//! and no collection, on the whole deployment (`db.getMongo().watch()`: a stream cannot be opened on `admin` itself).
//! When the version of the server is not known yet, it first asks `buildInfo` alone, and [`parse`] gives the version
//! back: the stream is then asked again with it (`serverVersion`). The app's change-stream driver keeps the stream
//! open: it asks again each time the server answers, hands the change events to [`parse`] at most every
//! [`FLUSH_MS`] milliseconds, and turns an error into the card's refusal with [`stream_error`].
//!
//! What the driver does, in order (as `src/main/watch-streams.ts` does in TypeScript):
//!
//! 1. The read `watch.stream` ([`feature`]) answers, from a page's control, the app read [`OPEN_STREAM_ACTION`] with
//!    the arguments of the stream ([`StreamArgs`], read back with [`stream_args_of`]).
//! 2. The driver calls [`request`] with them: a refusal is said on the page; a `runCommand` (`buildInfo`) is sent, its
//!    reply given to [`parse`], which gives [`StreamBatch::Version`], and [`request`] is called again with
//!    [`StreamArgs::server_version`] set; a `watch` is the stream to open.
//! 3. Each answer of the server is given to [`parse`] (or [`batch_of`]) with the number of the next change event and
//!    the moment it was received: [`StreamBatch::Events`], whose change events, resume token and invalidation go to
//!    the page's state as the event `received`.

use super::event_summary::event_summary;
use super::page::state::WatchPage;
use super::pipeline::watch_pipeline;
use super::text::stream_text;
use super::types::WatchEvent;
use crate::connection::server_info::is_version_at_least;
use crate::history::oplog_window::{Refusal, error_facts};
use crate::history::types::{number_of, object_of};
use datardo_shared::connection::{MongoTopology, ServerInfo};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, Outcome, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the server waits for a change before answering with nothing, in milliseconds.
pub const AWAIT_MS: u64 = 1000;

/// How often, at most, the change events received are handed to the list, in milliseconds.
pub const FLUSH_MS: u64 = 150;

/// What the stream is opened with, as JSON: what is watched (the fields of `Watched`), the tab of the page, and the
/// options of the page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamArgs {
    /// The tab of the page.
    pub tab: String,
    /// The connection.
    pub connection: String,
    /// The database, unless the whole deployment is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collection, when one is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The text of **Filter**.
    pub filter: String,
    /// **Current document on update**.
    pub full_document: bool,
    /// The number of the next change event of the page.
    pub next_number: u64,
    /// The resume token to go on after (`watch.resume`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_after: Option<Json>,
    /// The resume token to start after, after an `invalidate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_after: Option<Json>,
    /// The version of the server, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// For [`parse`]: when the batch was received, in milliseconds since 1970.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub received_at: Option<f64>,
}

/// What one answer gives: the version of the server, or a batch of change events.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StreamBatch {
    /// The version of the server, from the reply of `buildInfo`.
    Version {
        /// The version: `8.2.5`.
        version: String,
    },
    /// A batch of change events.
    Events {
        /// The change events, numbered.
        events: Vec<WatchEvent>,
        /// The resume token after the batch, which moves also when no change event passes the filter.
        #[serde(rename = "resumeToken", default, skip_serializing_if = "Option::is_none")]
        resume_token: Option<Json>,
        /// The batch ends with an `invalidate`: the stream is closed.
        invalidated: bool,
    },
}

/// Where a stream starts from: now, or after the last resume token of the page (`watch.resume`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamFrom {
    /// From now.
    #[default]
    Now,
    /// After the last resume token.
    Last,
}

/// The arguments of the stream of a page, from now, or after a resume token (`watch.resume`): `startAfter` when the
/// token is that of an `invalidate`, `resumeAfter` otherwise.
#[must_use]
pub fn stream_args(tab: &str, page: &WatchPage, from: StreamFrom) -> StreamArgs {
    let token = if from == StreamFrom::Last { page.resume_token.clone() } else { None };
    let after_invalidate = page.after_invalidate == Some(true);
    let (resume_after, start_after) = match token {
        None => (None, None),
        Some(token) if after_invalidate => (None, Some(token)),
        Some(token) => (Some(token), None),
    };
    StreamArgs {
        tab: tab.to_owned(),
        connection: page.watched.connection.clone(),
        database: page.watched.database.clone(),
        collection: page.watched.collection.clone(),
        filter: page.filter.clone(),
        full_document: page.full_document,
        next_number: page.next_number,
        resume_after,
        start_after,
        server_version: None,
        received_at: None,
    }
}

/// A whole count from 0, as a JSON number.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn count_of(value: &Json) -> Option<u64> {
    let number = value.as_f64()?;
    (number >= 0.0 && number.fract() == 0.0 && number <= 9_007_199_254_740_991.0).then_some(number as u64)
}

/// The arguments as given to a feature; `None` when they are not those of a stream: `tab`, `connection` and `filter`
/// texts, `fullDocument` a boolean and `nextNumber` a number (here a whole count from 0). The other fields are read
/// when they have their type; a resume token that is there is kept, `null` included.
#[must_use]
pub fn stream_args_of(args: &Json) -> Option<StreamArgs> {
    let fields = args.as_object()?;
    let text = |key: &str| fields.get(key).and_then(Json::as_str).map(str::to_owned);
    Some(StreamArgs {
        tab: text("tab")?,
        connection: text("connection")?,
        database: text("database"),
        collection: text("collection"),
        filter: text("filter")?,
        full_document: fields.get("fullDocument").and_then(Json::as_bool)?,
        next_number: fields.get("nextNumber").and_then(count_of)?,
        resume_after: fields.get("resumeAfter").cloned(),
        start_after: fields.get("startAfter").cloned(),
        server_version: text("serverVersion"),
        received_at: fields.get("receivedAt").and_then(Json::as_f64),
    })
}

/// Whether the server asks for the document before: from MongoDB 6.0.
#[must_use]
pub fn asks_before(version: &str) -> bool {
    is_version_at_least(version, &[6.0, 0.0])
}

/// The options of the stream: `maxAwaitTimeMS`, `fullDocument: "updateLookup"` with **Current document on update**,
/// `fullDocumentBeforeChange: "whenAvailable"` from MongoDB 6.0, and the resume token to go on after.
#[must_use]
pub fn stream_options(args: &StreamArgs, version: &str) -> JsonObject {
    let mut options = JsonObject::new();
    options.insert("maxAwaitTimeMS".to_owned(), json!({ "$numberInt": AWAIT_MS.to_string() }));
    if args.full_document {
        options.insert("fullDocument".to_owned(), json!("updateLookup"));
    }
    if asks_before(version) {
        options.insert("fullDocumentBeforeChange".to_owned(), json!("whenAvailable"));
    }
    if let Some(token) = &args.resume_after {
        options.insert("resumeAfter".to_owned(), token.clone());
    }
    if let Some(token) = &args.start_after {
        options.insert("startAfter".to_owned(), token.clone());
    }
    options
}

/// The stream to open: `watch` on the collection, the database, or the deployment (the database `admin`).
#[must_use]
pub fn stream_request(args: &StreamArgs, stages: &[JsonObject], version: &str) -> MongoRequest {
    let pipeline = Json::Array(stages.iter().cloned().map(Json::Object).collect());
    MongoRequest {
        database: args.database.clone().unwrap_or_else(|| "admin".to_owned()),
        collection: args.database.as_ref().and(args.collection.clone()),
        method: "watch".to_owned(),
        arguments: vec![pipeline, Json::Object(stream_options(args, version))],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// `db.adminCommand({ buildInfo: 1 })`.
#[must_use]
pub fn build_info_request() -> MongoRequest {
    MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "buildInfo": { "$numberInt": "1" } })],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// Feature: watch.stream — the stream to open; `buildInfo` first when the version is not known; or a refusal: a
/// filter that cannot be read (`watch.stream/invalid-filter`), a standalone server (`watch.stream/standalone`).
///
/// # Errors
/// The arguments are not those of a stream.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let Some(stream) = stream_args_of(args) else {
        return Err(Failure::new("watch.stream needs the arguments of a page."));
    };
    let stages = match watch_pipeline(&stream.filter) {
        Ok(stages) => stages,
        Err(message) => return Ok(ReadStart::Outcome(refuse("watch.stream/invalid-filter", message))),
    };
    let server = context.state.connections.live.get(&stream.connection).and_then(|live| live.server.as_ref());
    let mongo = match server {
        Some(ServerInfo::Mongodb(info)) => Some(info),
        _ => None,
    };
    if mongo.is_some_and(|info| info.topology == MongoTopology::Standalone) {
        return Ok(ReadStart::Outcome(refuse("watch.stream/standalone", stream_text::STANDALONE)));
    }
    let version = mongo.map(|info| info.version.clone()).or_else(|| stream.server_version.clone());
    let sent = match version {
        None => build_info_request(),
        Some(version) => stream_request(&stream, &stages, &version),
    };
    let connection = ConnectionId::from(stream.connection.as_str());
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection, request: EngineRequest::Mongodb(sent) }],
        failed_requests: None,
    }))
}

/// The change events of one answer of the stream, numbered from `next_number`, received at `received_at` (in
/// milliseconds since 1970): its `events`, and its `resumeToken`, or the token of its last change event.
#[must_use]
pub fn batch_of(reply: Option<&Json>, next_number: u64, received_at: f64) -> StreamBatch {
    let fields = object_of(reply);
    if let (Some(Json::String(version)), None) = (fields.get("version"), fields.get("events")) {
        return StreamBatch::Version { version: version.clone() };
    }
    let changes = fields.get("events").and_then(Json::as_array).map_or(&[][..], Vec::as_slice);
    let events: Vec<WatchEvent> = changes
        .iter()
        .filter(|change| change.is_object())
        .enumerate()
        .map(|(index, change)| event_summary(change, next_number + index as u64, received_at))
        .collect();
    let resume_token =
        fields.get("resumeToken").cloned().or_else(|| events.last().and_then(|event| event.token.clone()));
    let invalidated = events.iter().any(|event| event.r#type == "invalidate");
    StreamBatch::Events { events, resume_token, invalidated }
}

/// Feature: watch.stream — the version of the server, or the change events of a batch, numbered from `nextNumber`
/// of the arguments (1 when it has none), received at their `receivedAt` (0 when they have none).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn parse(replies: &[Json], args: &Json) -> StreamBatch {
    let stream = object_of(Some(args));
    let first = number_of(stream.get("nextNumber")).unwrap_or(1.0);
    let received_at = number_of(stream.get("receivedAt")).unwrap_or(0.0);
    batch_of(replies.first(), first as u64, received_at)
}

/// The refusal of an error of the stream when the server is a standalone (40573); `None` for any other. The error
/// is the JSON of what was thrown: `{ code, message }`.
#[must_use]
pub fn stream_error(error: &Json) -> Option<Refusal> {
    let facts = error_facts(error);
    let standalone = facts.code == Some(40573.0) || folded(&facts.text).contains("only supported on replica sets");
    standalone.then(|| Refusal::new("watch.stream/standalone", stream_text::STANDALONE))
}

/// A text as `/…/iu` compares it: lower case, and `ſ` (which folds to `s`) as `s`.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('ſ', "s")
}

/// The action of the app that opens the stream of a page and keeps it open (the change-stream driver).
pub const OPEN_STREAM_ACTION: &str = "watch.open-stream";

/// Feature: watch.stream — as a control of the page starts it: a filter that cannot be read is refused at once, and
/// the stream the page had stays as it was; otherwise the app action that opens the stream and keeps it open, asking
/// again each time the server answers. The driver asks [`request`] again, says its other refusals on the page (a
/// standalone server), sends what it builds, and reads each answer with [`parse`]; the read itself answers once the
/// stream has answered for the first time.
///
/// # Errors
/// The arguments are not those of a stream.
pub fn page_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = request(context, args)?;
    if let ReadStart::Outcome(Outcome::Refuse { code, .. }) = &asked
        && code.as_str() == "watch.stream/invalid-filter"
    {
        return Ok(asked);
    }
    Ok(ReadStart::Request(ReadRequest::App { action: OPEN_STREAM_ACTION.to_owned(), args: args.clone() }))
}

/// What the read answers: the first reply (what the driver answered), or `null`.
fn feature_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// The feature, as the runner starts it: from a page, the stream the driver keeps open.
#[must_use]
pub fn feature() -> ReadFeature {
    ReadFeature { id: "watch.stream", request: page_request, parse: feature_parse, after: None }
}

/// The arguments of a stream as JSON, as features start `watch.stream` with them.
#[must_use]
pub fn stream_args_json(args: &StreamArgs) -> Json {
    datardo_shared::json::to_json(args)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    mod watch_stream {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of};
        use crate::history::testing::mongo_state;
        use crate::watch::page::state::{PageMessage, StreamStatus, WatchPageEvent, WatchPages, end_pause};
        use crate::watch::page::state::{default_memory, reduce_watch_pages};
        use crate::watch::testing::{
            TAB, change_event_of, mongo_state_of, orders, page_of_watched, page_with, read_start_json, recorded,
            typescript_read,
        };
        use crate::watch::types::Watched;
        use datardo_shared::ids::TabId;
        use datardo_shared::json::to_json;
        use datardo_shared::target::Target;

        const STANDALONE_MESSAGE: &str = "Change streams need a replica set or a sharded cluster: this server is a standalone. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)";

        fn on_tab() -> Target {
            Target::Tab { tab: TabId::from(TAB) }
        }

        /// The request sent for these arguments on a replica set of this version, or on a server not known.
        fn sent_on(args: &StreamArgs, version: &str, known: bool) -> Option<Json> {
            let state = if known { mongo_state_of("replica-set", version) } else { mongo_state("unknown") };
            let started = request(&context_of("watch.stream", state, on_tab()), &stream_args_json(args)).unwrap();
            match started {
                ReadStart::Request(ReadRequest::Engine { requests, .. }) => {
                    requests.first().map(|each| to_json(&each.request))
                }
                _ => None,
            }
        }

        fn sent(args: &StreamArgs) -> Json {
            sent_on(args, "8.2.5", true).unwrap()
        }

        fn args() -> StreamArgs {
            stream_args(TAB, &page_with(&json!({})), StreamFrom::Now)
        }

        fn opened() -> WatchPages {
            let pages = reduce_watch_pages(
                WatchPages::new(),
                &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
            );
            reduce_watch_pages(pages, &WatchPageEvent::Starting { tab: TAB.to_owned() })
        }

        fn received(pages: WatchPages, events: Vec<WatchEvent>, token: Option<Json>, invalidated: bool) -> WatchPages {
            reduce_watch_pages(
                pages,
                &WatchPageEvent::Received { tab: TAB.to_owned(), events, resume_token: token, invalidated },
            )
        }

        #[test]
        fn opens_the_stream_on_the_collection_with_the_options_of_the_page() {
            let context = context_of("watch.stream", mongo_state("replica-set"), on_tab());
            let given = stream_args_json(&args());
            assert_eq!(read_start_json(&request(&context, &given).unwrap()), typescript_read("stream watch"));
            assert_eq!(read_start_json(&page_request(&context, &given).unwrap()), typescript_read("stream page"));
            assert_eq!(
                sent(&args()),
                json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "collection": "orders",
                    "method": "watch",
                    "arguments": [
                        [],
                        {
                            "maxAwaitTimeMS": { "$numberInt": "1000" },
                            "fullDocument": "updateLookup",
                            "fullDocumentBeforeChange": "whenAvailable",
                        },
                    ],
                })
            );
        }

        #[test]
        fn asks_only_the_changed_fields_with_current_document_on_update_off_and_no_document_before_on_mongodb_5_0() {
            let off = stream_args(TAB, &page_with(&json!({ "fullDocument": false })), StreamFrom::Now);
            let sent = sent_on(&off, "5.0.24", true).unwrap();
            assert_eq!(sent["arguments"][1], json!({ "maxAwaitTimeMS": { "$numberInt": "1000" } }));
        }

        #[test]
        fn watches_a_database_or_the_whole_deployment() {
            let shop = Watched { connection: orders().connection, database: Some("shop".to_owned()), collection: None };
            let database =
                stream_args(TAB, &crate::watch::page::state::new_page(shop, default_memory()), StreamFrom::Now);
            assert_match(&sent(&database), &json!({ "database": "shop", "method": "watch" }));
            assert!(sent(&database).get("collection").is_none());
            let all = Watched { connection: orders().connection, database: None, collection: None };
            let deployment =
                stream_args(TAB, &crate::watch::page::state::new_page(all, default_memory()), StreamFrom::Now);
            assert_match(&sent(&deployment), &json!({ "database": "admin", "method": "watch" }));
        }

        #[test]
        fn asks_the_version_of_the_server_first_when_it_is_not_known() {
            assert_match(
                &sent_on(&args(), "8.2.5", false).unwrap(),
                &json!({ "method": "runCommand", "arguments": [{ "buildInfo": { "$numberInt": "1" } }] }),
            );
            let context = context_of("watch.stream", mongo_state("unknown"), on_tab());
            let started = request(&context, &stream_args_json(&args())).unwrap();
            assert_eq!(read_start_json(&started), typescript_read("stream build info"));
            let version = parse(&[recorded("buildInfo")], &stream_args_json(&args()));
            assert_match(&to_json(&version), &json!({ "kind": "version" }));
            let known = StreamArgs { server_version: Some("8.2.5".to_owned()), ..args() };
            assert_match(&sent_on(&known, "8.2.5", false).unwrap(), &json!({ "method": "watch" }));
        }

        #[test]
        fn refuses_on_a_standalone_server_and_a_filter_that_cannot_be_read() {
            let context = context_of("watch.stream", mongo_state("standalone"), on_tab());
            let outcome = request(&context, &stream_args_json(&args())).unwrap();
            assert_eq!(
                outcome,
                ReadStart::Outcome(refuse("watch.stream/standalone", STANDALONE_MESSAGE)),
                "{outcome:?}"
            );
            let refusal = stream_error(
                &json!({ "code": 40573, "message": "The $changeStream stage is only supported on replica sets" }),
            );
            assert_eq!(
                refusal.map(|refusal| refusal.code.as_str().to_owned()).as_deref(),
                Some("watch.stream/standalone")
            );
            assert_eq!(
                stream_error(&json!({ "code": 13, "message": "not authorized on shop to execute command" })),
                None
            );
            let bad = StreamArgs { filter: "{ status: ".to_owned(), ..args() };
            let context = context_of("watch.stream", mongo_state("replica-set"), Target::App);
            match request(&context, &stream_args_json(&bad)).unwrap() {
                ReadStart::Outcome(Outcome::Refuse { code, .. }) => {
                    assert_eq!(code.as_str(), "watch.stream/invalid-filter")
                }
                other => panic!("Expected a refusal, got {other:?}"),
            }
        }

        #[test]
        fn sends_the_pipeline_of_filter() {
            let deletes =
                stream_args(TAB, &page_with(&json!({ "filter": "{ operationType: \"delete\" }" })), StreamFrom::Now);
            assert_eq!(sent(&deletes)["arguments"][0], json!([{ "$match": { "operationType": "delete" } }]));
        }

        #[test]
        fn numbers_the_change_events_of_a_batch_and_keeps_every_type_as_received() {
            let changes = recorded("watch-change-events");
            let mut given = stream_args_json(&args());
            given["nextNumber"] = json!(41);
            let batch = parse(&[json!({ "events": changes, "resumeToken": { "_data": "after" } })], &given);
            let StreamBatch::Events { events, resume_token, invalidated } = batch else {
                panic!("Expected change events, got {batch:?}");
            };
            let numbers: Vec<u64> = events.iter().map(|event| event.number).collect();
            assert_eq!(numbers, [41, 42, 43, 44, 45, 46]);
            assert_eq!(
                events[0].after.as_ref().unwrap()["when"],
                json!({ "$date": { "$numberLong": "1794960000000" } })
            );
            assert_eq!(events[1].updated.as_ref().unwrap()["total"], json!({ "$numberLong": "5" }));
            assert_eq!(resume_token, Some(json!({ "_data": "after" })));
            assert!(invalidated);
        }

        #[test]
        fn goes_on_after_the_last_resume_token_resume_after_after_stop_start_after_after_an_invalidate() {
            let stopped = page_with(&json!({ "resumeToken": { "_data": "last" } }));
            assert_match(
                &sent(&stream_args(TAB, &stopped, StreamFrom::Last))["arguments"][1],
                &json!({ "resumeAfter": { "_data": "last" } }),
            );
            let invalidated = page_with(&json!({ "resumeToken": { "_data": "inv" }, "afterInvalidate": true }));
            let options = sent(&stream_args(TAB, &invalidated, StreamFrom::Last))["arguments"][1].clone();
            assert_match(&options, &json!({ "startAfter": { "_data": "inv" } }));
            assert!(options.get("resumeAfter").is_none());
            let deployment = page_of_watched(
                &json!({ "resumeToken": { "_data": "inv" }, "afterInvalidate": true, "fullDocument": false }),
                Watched { connection: orders().connection, database: None, collection: None },
            );
            let context = context_of("watch.stream", mongo_state("replica-set"), on_tab());
            let given = stream_args_json(&stream_args(TAB, &deployment, StreamFrom::Last));
            assert_eq!(
                read_start_json(&request(&context, &given).unwrap()),
                typescript_read("stream deployment after")
            );
        }

        #[test]
        fn says_starting_until_the_first_answer_then_watching_an_invalidate_stops_it_with_its_message() {
            let mut pages = opened();
            assert_eq!(pages.get(TAB).unwrap().status, StreamStatus::Starting);
            pages = received(pages, vec![], Some(json!({ "_data": "a" })), false);
            assert_match(
                &to_json(pages.get(TAB).unwrap()),
                &json!({ "status": "watching", "resumeToken": { "_data": "a" } }),
            );
            pages = received(
                pages,
                vec![change_event_of(1, "insert", &json!({})), change_event_of(2, "invalidate", &json!({}))],
                None,
                true,
            );
            assert_match(
                &to_json(pages.get(TAB).unwrap()),
                &json!({
                    "status": "stopped",
                    "message": { "kind": "invalidated" },
                    "nextNumber": 3,
                    "afterInvalidate": true,
                }),
            );
            assert_eq!(pages.get(TAB).unwrap().events.len(), 2);
        }

        #[test]
        fn keeps_the_change_events_received_before_an_error() {
            let opened = reduce_watch_pages(
                WatchPages::new(),
                &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
            );
            let mut pages = received(opened, vec![change_event_of(1, "insert", &json!({}))], None, false);
            pages = reduce_watch_pages(
                pages,
                &WatchPageEvent::Failed {
                    tab: TAB.to_owned(),
                    message: PageMessage::Error { text: "not authorized".to_owned() },
                },
            );
            let page = pages.get(TAB).unwrap();
            assert_match(
                &to_json(page),
                &json!({ "status": "error", "message": { "kind": "error", "text": "not authorized" } }),
            );
            assert_eq!(page.events.len(), 1);
            assert_eq!(&end_pause(page.clone()), page);
        }
    }
}
