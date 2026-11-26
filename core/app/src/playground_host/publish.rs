//! Ported from `src/main/playground/publish.ts`
//!
//! The writes to documents of a script on a connection that publishes for redis-oplog (`playground.writes`,
//! `oplog.playground-writes`): before the write, what `read_before` says is read (in the write's session), the write
//! runs restricted to the document found, and what was learned is published at once, or kept with its transaction
//! until the commit (`playground.sessions`). A failure to publish is a warning; the write stays done (R4.5).
//!
//! The runner of the Rust core has no queue of the events of redis-oplog yet (`PublishQueue` of
//! `src/runner/oplog-queue.ts`): the events of a run's writes go out here, in the order of the writes, through the
//! runner's [`datardo_runner::ports::OplogClients`], in pipelines of at most 1,000 commands, as that queue sends them.

use super::run_context::{CallError, RunContext, call_error, send, sent};
use datardo_features::oplog::playground_writes::{
    PlaygroundWrite as LearnedWrite, ReadBefore, read_before, restricted_filter,
};
use datardo_features::oplog::publish::{PUBLISH_PIPELINE, bulk_write_ids};
use datardo_features::oplog::types::{Publishing, publishing_of};
use datardo_features::playground::sessions::book::written;
use datardo_features::playground::writes::PlaygroundWrite;
use datardo_runner::decide::{Decided, Hook};
use datardo_runner::log::LogEntry;
use datardo_runner::ports::CancellationToken;
use datardo_runner::{Runner, Thrown};
use datardo_shared::engine_request::{EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::feature::{Answers, Context, StartedBy, Step};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::js_entries;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

/// The feature that plans what a write of a script publishes.
const PLAYGROUND_WRITES: &str = "oplog.playground-writes";

/// The feature the Log's lines of what was sent are written under.
const PUBLISH_FEATURE: &str = "oplog.publish";

/// How long the plan of what a write publishes may take.
const DECIDING: Duration = Duration::from_secs(30);

/// What a timed out plan of a write says, as `AbortSignal.timeout` did.
const TIMED_OUT: &str = "The operation was aborted due to timeout";

/// As many documents as a read before a write may give: all those the write may change (`Number.MAX_SAFE_INTEGER`).
const EVERY_DOCUMENT: u64 = 9_007_199_254_740_991;

fn fields_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// The `_id` of a document, when it has one that is not `null`.
fn id_of(document: Option<&Json>) -> Option<Json> {
    fields_of(document).and_then(|fields| fields.get("_id")).filter(|id| !id.is_null()).cloned()
}

/// A document with an `_id`, as the driver would give it, so that the `_id` is known: `{ _id, ...document }`.
fn identified(document: &Json) -> Json {
    if id_of(Some(document)).is_some() {
        return document.clone();
    }
    let mut with_id = JsonObject::new();
    with_id.insert("_id".to_owned(), datardo_engines::mongodb::new_object_id());
    if let Some(fields) = fields_of(Some(document)) {
        for (key, value) in js_entries(fields) {
            with_id.insert(key.clone(), value.clone());
        }
    }
    Json::Object(with_id)
}

/// The documents of an insert, each with an `_id`, as the driver would give them, so that the `_id`s are known.
pub(crate) fn with_ids(request: MongoRequest) -> MongoRequest {
    let mut arguments = request.arguments.clone();
    match (request.method.as_str(), arguments.first_mut()) {
        ("insertOne", Some(first)) => *first = identified(first),
        ("insertMany", Some(Json::Array(documents))) => {
            for document in documents.iter_mut() {
                *document = identified(document);
            }
        }
        _ => return request,
    }
    MongoRequest { arguments, ..request }
}

/// A read before or after a write, on its collection and in its session.
fn read_request(request: &MongoRequest, method: &str, arguments: Vec<Json>, limit: Option<u64>) -> MongoRequest {
    MongoRequest {
        database: request.database.clone(),
        collection: request.collection.clone(),
        method: method.to_owned(),
        arguments,
        limit,
        time_limit_ms: None,
        session: request.session.clone(),
    }
}

async fn documents_by_id(context: &RunContext, request: &MongoRequest, ids: &[Json]) -> Result<Vec<Json>, CallError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let filter = json!({ "_id": { "$in": ids } });
    let reply = send(context, read_request(request, "find", vec![filter], Some(EVERY_DOCUMENT))).await?;
    Ok(reply.as_array().cloned().unwrap_or_default())
}

/// The `_id`s a bulk write's reply says it inserted or upserted.
pub(crate) fn bulk_reply_ids(reply: &Json) -> Vec<Json> {
    let values = |name: &str| {
        fields_of(reply.get(name)).map(|fields| js_entries(fields).into_iter().map(|(_, id)| id.clone()).collect())
    };
    let mut ids: Vec<Json> = values("insertedIds").unwrap_or_default();
    ids.extend(values("upsertedIds").unwrap_or_default());
    ids
}

/// What was learned of a write, and the error it ended with, if any.
struct Ran {
    learned: LearnedWrite,
    error: Option<Thrown>,
}

/// The write sent: its reply, or what it threw.
async fn sent_write(context: &RunContext, request: &MongoRequest) -> (Option<Json>, Option<Thrown>) {
    match sent(context, request.clone(), &context.cancel).await {
        Ok(reply) => (Some(reply), None),
        Err(error) => (None, Some(error)),
    }
}

async fn ran_one(
    context: &RunContext,
    request: &MongoRequest,
    filter: &Json,
    sort: Option<&Json>,
    whole: bool,
) -> Result<Ran, CallError> {
    let mut options = JsonObject::new();
    if let Some(sort) = sort {
        options.insert("sort".to_owned(), sort.clone());
    }
    if !whole {
        options.insert("projection".to_owned(), json!({ "_id": 1 }));
    }
    let found =
        send(context, read_request(request, "findOne", vec![filter.clone(), Json::Object(options)], None)).await?;
    let id = id_of(Some(&found));
    let restricted = match &id {
        None => request.clone(),
        Some(id) => {
            let mut arguments = request.arguments.clone();
            if let Some(first) = arguments.first_mut() {
                *first = restricted_filter(filter, id);
            } else {
                arguments.push(restricted_filter(filter, id));
            }
            MongoRequest { arguments, ..request.clone() }
        }
    };
    let (reply, error) = sent_write(context, &restricted).await;
    let options_at = if request.method == "findOneAndDelete" { 1 } else { 2 };
    let upsert = fields_of(request.arguments.get(options_at)).and_then(|options| options.get("upsert"))
        == Some(&Json::Bool(true));
    let after = if error.is_none() && id.is_none() && upsert {
        Some(vec![send(context, read_request(request, "findOne", vec![filter.clone()], None)).await?])
    } else {
        None
    };
    let learned = LearnedWrite {
        method: request.method.clone(),
        arguments: request.arguments.clone(),
        found: id.map(|_| found),
        result: reply,
        after,
        ..LearnedWrite::default()
    };
    Ok(Ran { learned, error })
}

async fn ran_many(context: &RunContext, request: &MongoRequest, filter: &Json) -> Result<Ran, CallError> {
    let arguments = vec![filter.clone(), json!({ "projection": { "_id": 1 } })];
    let matched = send(context, read_request(request, "find", arguments, Some(EVERY_DOCUMENT))).await?;
    let ids =
        matched.as_array().map(|all| all.iter().filter_map(|each| id_of(Some(each))).collect()).unwrap_or_default();
    let (reply, error) = sent_write(context, request).await;
    let learned = LearnedWrite {
        method: request.method.clone(),
        arguments: request.arguments.clone(),
        matched: Some(ids),
        result: reply,
        ..LearnedWrite::default()
    };
    Ok(Ran { learned, error })
}

async fn ran_bulk(context: &RunContext, request: &MongoRequest) -> Result<Ran, CallError> {
    let named = bulk_write_ids(request);
    let before = documents_by_id(context, request, &named).await?;
    let (reply, error) = sent_write(context, request).await;
    let mut ids: Vec<Json> = before.iter().filter_map(|each| id_of(Some(each))).collect();
    ids.extend(named.iter().filter(|id| !id.is_null()).cloned());
    ids.extend(reply.as_ref().map(bulk_reply_ids).unwrap_or_default());
    // The same `_id` once, where it came first (`new Map(ids.map((id) => [JSON.stringify(id), id]))`).
    let mut unique: Vec<(String, Json)> = Vec::new();
    for id in ids {
        let key = id.to_string();
        match unique.iter_mut().find(|(seen, _)| *seen == key) {
            Some(kept) => kept.1 = id,
            None => unique.push((key, id)),
        }
    }
    let unique: Vec<Json> = unique.into_iter().map(|(_, id)| id).collect();
    let after = documents_by_id(context, request, &unique).await?;
    let learned = LearnedWrite {
        method: request.method.clone(),
        arguments: request.arguments.clone(),
        before: Some(before),
        after: Some(after),
        result: reply,
        ..LearnedWrite::default()
    };
    Ok(Ran { learned, error })
}

async fn ran_insert(context: &RunContext, request: &MongoRequest) -> Ran {
    let (reply, error) = sent_write(context, request).await;
    let failed = error.as_ref().and_then(Thrown::failed_operations);
    match (&error, failed) {
        // An insert that failed without saying which documents did not go in published nothing.
        (Some(_), None) => {
            Ran { learned: LearnedWrite { method: request.method.clone(), ..LearnedWrite::default() }, error }
        }
        (_, failed) => {
            #[allow(clippy::cast_precision_loss)]
            let failed = failed.map(|indexes| indexes.into_iter().map(|index| index as f64).collect());
            let learned = LearnedWrite {
                method: request.method.clone(),
                arguments: request.arguments.clone(),
                result: reply,
                failed,
                ..LearnedWrite::default()
            };
            Ran { learned, error }
        }
    }
}

async fn ran(context: &RunContext, request: &MongoRequest) -> Result<Ran, CallError> {
    match read_before(&request.method, &request.arguments) {
        ReadBefore::One { filter, sort, whole } => ran_one(context, request, &filter, sort.as_ref(), whole).await,
        ReadBefore::Many { filter } => ran_many(context, request, &filter).await,
        ReadBefore::Bulk => ran_bulk(context, request).await,
        ReadBefore::None => Ok(ran_insert(context, request).await),
    }
}

/// Runs a write to documents on a connection that publishes: the reads before it, the write, then its publishing now,
/// or at the commit of its transaction. The script gets the server's reply, or its error.
pub(crate) async fn published_write(
    context: &RunContext,
    request: MongoRequest,
    write: &PlaygroundWrite,
) -> Result<Json, CallError> {
    let request = with_ids(request);
    let Ran { learned, error } = ran(context, &request).await?;
    let made =
        PlaygroundWrite { arguments: request.arguments.clone(), learned: Some(to_json(&learned)), ..write.clone() };
    let kept = written(&context.book(), made);
    context.set_book(kept.book);
    if let Some(now) = kept.publish_now {
        context.publishing.publish(vec![now]);
    }
    if let Some(error) = error {
        return Err(call_error(&error));
    }
    Ok(learned.result.unwrap_or(Json::Null))
}

/// The publishing of a run's writes, one after the other so that they go out in order; it goes on after the run, until
/// every write given to it is published.
pub(crate) struct Publisher(Option<mpsc::UnboundedSender<PlaygroundWrite>>);

impl Publisher {
    /// Starts the publishing of the writes of a run on `connection`.
    pub fn start(runner: Arc<Runner>, connection: ConnectionId) -> Self {
        let (sender, mut receiver) = mpsc::unbounded_channel::<PlaygroundWrite>();
        let started = crate::services::spawn(async move {
            while let Some(write) = receiver.recv().await {
                publish_one(&runner, &connection, write).await;
            }
        });
        Self(started.map(|_| sender))
    }

    /// Publishes writes of the run, after those before them.
    pub fn publish(&self, writes: Vec<PlaygroundWrite>) {
        if let Some(sender) = &self.0 {
            for write in writes {
                let _ = sender.send(write);
            }
        }
    }
}

fn context_of(runner: &Runner, connection: &ConnectionId, database: &str, collection: &str) -> Context {
    let ports = runner.ports();
    Context {
        feature: FeatureId::from(PLAYGROUND_WRITES),
        now: ports.now(),
        platform: ports.platform,
        started_by: StartedBy::User,
        place: None,
        target: Target::Collection {
            connection: connection.clone(),
            database: database.to_owned(),
            collection: collection.to_owned(),
        },
        state: ports.state.get(),
        zone: ports.zone,
    }
}

/// The commands to Redis of a plan's engine steps.
fn redis_requests(steps: &[Step]) -> Vec<RedisRequest> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Engine(step) => match &step.request {
                EngineRequest::Redis(request) => Some(request.clone()),
                EngineRequest::Mongodb(_) => None,
            },
            _ => None,
        })
        .collect()
}

/// Plans what one write publishes (`oplog.playground-writes`) and sends it; what fails is a warning.
async fn publish_one(runner: &Runner, connection: &ConnectionId, write: PlaygroundWrite) {
    let Publishing::Publishes { linked, .. } = publishing_of(&runner.ports().state.get(), connection) else { return };
    let Some(learned) = write.learned else { return };
    let hook = Hook {
        context: context_of(runner, connection, &write.database, &write.collection),
        cancel: CancellationToken::new(),
        answered: None,
    };
    let mut answers = Answers::new();
    answers.insert(
        "args".to_owned(),
        json!({ "connection": connection, "database": write.database, "collection": write.collection, "write": learned }),
    );
    let decided = tokio::time::timeout(DECIDING, runner.decide(&hook, PLAYGROUND_WRITES, answers)).await;
    let plan = match decided {
        Ok(Ok(Decided::Plan { plan, .. })) => plan,
        Ok(Ok(_)) => return,
        Ok(Err(error)) => return runner.warn_publishing(connection, &error.text(), &[]),
        Err(_) => {
            hook.cancel.cancel();
            return runner.warn_publishing(connection, TIMED_OUT, &[]);
        }
    };
    send_events(runner, connection, &linked.saved.id, &redis_requests(&plan.steps)).await;
}

/// Sends the events of one write, in pipelines of at most 1,000 commands; a failure is the warning of
/// `oplog.publish-error`, and the events of the failed pipeline are not sent again.
async fn send_events(runner: &Runner, mongo: &ConnectionId, linked: &ConnectionId, requests: &[RedisRequest]) {
    let ports = runner.ports();
    let Some(clients) = ports.oplog.as_ref().filter(|_| !requests.is_empty()) else { return };
    for pipeline in requests.chunks(PUBLISH_PIPELINE) {
        if let Err(error) = clients.send(mongo, linked, pipeline).await {
            runner.warn_publishing(mongo, &error.text(), &clients.secrets(linked));
            return;
        }
        let text = format!("sent {} PUBLISH to {}", pipeline.len(), ports.connections.name(linked));
        runner.log(vec![LogEntry::new(PUBLISH_FEATURE, LogKind::Info, text).on(Some(ports.connections.name(mongo)))]);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn insert(method: &str, arguments: Vec<Json>) -> MongoRequest {
        MongoRequest {
            database: "shop".into(),
            collection: Some("orders".into()),
            method: method.into(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }
    }

    mod the_writes_published {
        use super::*;

        #[test]
        fn give_each_document_inserted_an_id_first_and_keep_those_they_have() {
            let one = with_ids(insert("insertOne", vec![json!({ "status": "new" })]));
            let document = one.arguments[0].as_object().unwrap();
            assert_eq!(document.keys().collect::<Vec<_>>(), ["_id", "status"]);
            assert!(document["_id"]["$oid"].as_str().is_some_and(|id| id.len() == 24));
            let many = with_ids(insert("insertMany", vec![json!([{ "_id": 1 }, { "a": 2 }])]));
            assert_eq!(many.arguments[0][0], json!({ "_id": 1 }));
            assert!(many.arguments[0][1]["_id"]["$oid"].is_string());
            let update = insert("updateOne", vec![json!({}), json!({ "$set": { "a": 1 } })]);
            assert_eq!(with_ids(update.clone()), update);
        }

        #[test]
        fn read_the_ids_a_bulk_write_inserted_or_upserted() {
            let reply = json!({ "insertedIds": { "1": "b", "0": "a" }, "upsertedIds": { "2": { "$oid": "65f1c0ffee0000000000a2c1" } } });
            assert_eq!(
                bulk_reply_ids(&reply),
                vec![json!("a"), json!("b"), json!({ "$oid": "65f1c0ffee0000000000a2c1" })]
            );
            assert_eq!(bulk_reply_ids(&json!({ "ok": 1 })), Vec::<Json>::new());
        }
    }
}
