//! What a UI test of the runner needs and the product never has, added to the runner's ports only when the test bridge
//! runs with `DATARDO_TEST=1`. Ported from `src/main/test-features.ts` and `src/main/test-plans.ts`:
//!
//! - `test.destroy` asks a name, reads how many keys it has (`test.count`, always 3), then deletes three keys after the
//!   user types the name; `test.sent` reads the commands the test connections were sent;
//! - the connections of the tests, which only record what they are sent: `test-local` (*Test*), `test-read-only`
//!   (*Production*, read-only) and `test-slow` (*Slow*, whose steps take 1.5 s);
//! - plans of test steps on documents and on keys, each naming what the undo history keeps: `test.update-documents`,
//!   `test.insert-documents`, `test.delete-documents` and `test.write-keys`.

use crate::stores::lock;
use datardo_features::undo::types::key_name_of;
use datardo_runner::Thrown;
use datardo_runner::ports::{
    AppAction, AppActions, CancellationToken, Connections, EngineReply, Engines, Features, PortFuture, RunnerPorts,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{
    Answers, Context, Decided, OperationFeature, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply,
    RunnableFeature, args_of, ask, need_read, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The connections of the tests, by identifier, with their names.
const TEST_CONNECTIONS: [(&str, &str); 3] =
    [("test-local", "Test"), ("test-read-only", "Production"), ("test-slow", "Slow")];

fn is_test(connection: &ConnectionId) -> bool {
    TEST_CONNECTIONS.iter().any(|(id, _)| connection.as_str() == *id)
}

fn text_arg(args: &Json, name: &str, otherwise: &str) -> String {
    args.get(name).and_then(Json::as_str).unwrap_or(otherwise).to_owned()
}

/// What a value of the TypeScript is, read as the Rust type it is.
fn from_json<T: serde::de::DeserializeOwned>(value: Json) -> Decided<T> {
    serde_json::from_value(value).map_err(|error| datardo_shared::feature::Failure::new(error.to_string()))
}

fn plan_of(value: Json) -> Decided<Outcome> {
    Ok(run(from_json::<Plan>(value)?))
}

fn redis_request(database: u64, words: &[&str]) -> Json {
    let words: Vec<Json> = words.iter().map(|word| json!(datardo_shared::json::Bytes::from_text(word))).collect();
    json!({ "engine": "redis", "database": database, "command": words })
}

/// `test.destroy`: asks a name, reads how many keys it has, then deletes three keys after the user types the name.
fn destroy(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = answers.get("args").cloned().unwrap_or(Json::Null);
    let connection = text_arg(&args, "connection", "test-local");
    let Some(name) = answers.get("name").and_then(Json::as_str) else {
        let question: Question = from_json(json!({
            "title": "Destroy test keys",
            "text": "The keys of this name are deleted.",
            "button": "Choose",
            "fields": [{
                "kind": "text",
                "key": "name",
                "label": "Name",
                "default": "orders",
                "rules": [{ "kind": "not-empty", "message": "Enter a name." }],
            }],
        }))?;
        return Ok(ask(question));
    };
    let Some(count) = answers.get("count").filter(|count| count.is_number()) else {
        return Ok(need_read("count", "test.count", json!({ "name": name })));
    };
    let steps: Vec<Json> = (1..=3)
        .map(|index| {
            let key = format!("{name}:{index}");
            json!({
                "kind": "engine",
                "connection": connection,
                "writes": true,
                "request": redis_request(0, &["DEL", &key]),
                "text": format!("DEL {key}"),
            })
        })
        .collect();
    plan_of(json!({
        "title": "Destroy test keys",
        "steps": steps,
        "danger": { "kind": "destructive", "text": format!("Delete the keys of {name}?"), "button": "Delete", "name": name },
        "touches": format!("{count} keys"),
        "undo": { "cannot": "Test keys are not kept in the undo history." },
        "publishes": false,
        "after": [{ "kind": "notify", "level": "success", "text": format!("Deleted 3 keys of {name}.") }],
    }))
}

fn count_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "test.count".to_owned(), args: args.clone() }))
}

fn sent_request(_context: &Context, _args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "test.sent".to_owned(), args: Json::Null }))
}

fn first_reply(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map(Reply::to_json).unwrap_or(Json::Null))
}

/// Where a plan on documents writes: the connection, the database and the collection of its arguments.
fn collection_of(fields: &Json) -> (String, String, String) {
    (text_arg(fields, "connection", ""), text_arg(fields, "database", ""), text_arg(fields, "collection", ""))
}

fn documents_plan(fields: &Json, method: &str, arguments: &Json, keeps: &Json, done: &str) -> Decided<Outcome> {
    let (connection, database, collection) = collection_of(fields);
    let title =
        Some(text_arg(fields, "title", "")).filter(|title| !title.is_empty()).unwrap_or_else(|| done.to_owned());
    plan_of(json!({
        "title": title,
        "steps": [{
            "kind": "engine",
            "connection": connection,
            "writes": true,
            "request": { "engine": "mongodb", "database": database, "collection": collection, "method": method, "arguments": arguments },
            "text": format!("db.{collection}.{method}(…)"),
        }],
        "danger": { "kind": "confirm", "text": format!("{done} in {database}.{collection}?"), "button": "Continue" },
        "undo": { "keeps": keeps },
        "publishes": true,
        "after": [
            { "kind": "notify", "level": "success", "text": format!("{done}.") },
            { "kind": "refresh", "connection": connection },
        ],
    }))
}

fn list_of(fields: &Json, name: &str) -> Vec<Json> {
    fields.get(name).and_then(Json::as_array).cloned().unwrap_or_default()
}

/// `test.update-documents`, `args` `{ connection, database, collection, ids, set }`: `updateMany` on those `_id`s.
fn update_documents(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let fields = args_of(answers);
    let ids = list_of(fields, "ids");
    let (_, database, collection) = collection_of(fields);
    let set = fields.get("set").cloned().unwrap_or_else(|| json!({}));
    let keeps = json!({ "kind": "ids", "database": database, "collection": collection, "ids": ids });
    let arguments = json!([{ "_id": { "$in": ids } }, { "$set": set }]);
    documents_plan(fields, "updateMany", &arguments, &keeps, &format!("Update {} documents", ids.len()))
}

/// `test.insert-documents`, `args` `{ connection, database, collection, documents }`: `insertMany`, each with its `_id`.
fn insert_documents(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let fields = args_of(answers);
    let documents = list_of(fields, "documents");
    let ids: Vec<Json> = documents.iter().map(|document| document.get("_id").cloned().unwrap_or(Json::Null)).collect();
    let (_, database, collection) = collection_of(fields);
    let keeps = json!({ "kind": "inserted", "database": database, "collection": collection, "ids": ids });
    let arguments = json!([documents]);
    documents_plan(fields, "insertMany", &arguments, &keeps, &format!("Insert {} documents", documents.len()))
}

/// `test.delete-documents`, `args` `{ connection, database, collection, filter }`: `deleteMany(filter)`.
fn delete_documents(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let fields = args_of(answers);
    let filter = fields.get("filter").cloned().unwrap_or_else(|| json!({}));
    let (_, database, collection) = collection_of(fields);
    let keeps = json!({ "kind": "filter", "database": database, "collection": collection, "filter": filter });
    documents_plan(fields, "deleteMany", &json!([filter]), &keeps, "Delete documents")
}

/// `test.write-keys`, `args` `{ connection, database, keys, value }`: `SET <key> <value>` for each key, or `DEL`.
fn write_keys(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let fields = args_of(answers);
    let connection = text_arg(fields, "connection", "");
    let database = fields.get("database").and_then(Json::as_u64).unwrap_or(0);
    let keys: Vec<String> = list_of(fields, "keys").iter().filter_map(Json::as_str).map(str::to_owned).collect();
    let value = fields.get("value").and_then(Json::as_str);
    let steps: Vec<Json> = keys
        .iter()
        .map(|key| {
            let (request, text) = match value {
                Some(value) => (redis_request(database, &["SET", key, value]), format!("SET {key} {value}")),
                None => (redis_request(database, &["DEL", key]), format!("DEL {key}")),
            };
            json!({ "kind": "engine", "connection": connection, "writes": true, "request": request, "text": text })
        })
        .collect();
    let done = format!("{} {} keys", if value.is_some() { "Set" } else { "Delete" }, keys.len());
    let names: Vec<String> = keys.iter().map(|key| key_name_of(key.as_bytes())).collect();
    plan_of(json!({
        "title": done,
        "steps": steps,
        "danger": { "kind": "confirm", "text": format!("{done} in db{database}?"), "button": "Continue" },
        "undo": { "keeps": { "kind": "keys", "database": database, "keys": names } },
        "publishes": false,
        "after": [
            { "kind": "notify", "level": "success", "text": format!("{done}.") },
            { "kind": "refresh", "connection": connection },
        ],
    }))
}

/// The test features, before the application's.
struct TestFeatures(Arc<dyn Features>);

impl Features for TestFeatures {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        let operation = |plan| Some(RunnableFeature::Operation(OperationFeature { id: leak(id), plan }));
        let read = |request| {
            Some(RunnableFeature::Read(ReadFeature { id: leak(id), request, parse: first_reply, after: None }))
        };
        match id {
            "test.destroy" => operation(destroy),
            "test.update-documents" => operation(update_documents),
            "test.insert-documents" => operation(insert_documents),
            "test.delete-documents" => operation(delete_documents),
            "test.write-keys" => operation(write_keys),
            "test.count" => read(count_request),
            "test.sent" => read(sent_request),
            _ => self.0.get(id),
        }
    }

    fn ids(&self) -> Vec<String> {
        self.0.ids()
    }
}

/// The identifier of a test feature, as the `'static` text a feature has.
fn leak(id: &str) -> &'static str {
    match id {
        "test.destroy" => "test.destroy",
        "test.update-documents" => "test.update-documents",
        "test.insert-documents" => "test.insert-documents",
        "test.delete-documents" => "test.delete-documents",
        "test.write-keys" => "test.write-keys",
        "test.count" => "test.count",
        _ => "test.sent",
    }
}

/// The commands the test connections were sent, as text, in order.
type Sent = Arc<Mutex<Vec<String>>>;

/// The engines, but for the test connections, which record what they are sent and answer 1.
struct TestEngines {
    inner: Arc<dyn Engines>,
    sent: Sent,
}

impl Engines for TestEngines {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        if !is_test(&request.connection) {
            return self.inner.send(request, cancel);
        }
        if let EngineRequest::Redis(redis) = &request.request {
            let words: Vec<String> =
                redis.command.iter().map(|word| String::from_utf8_lossy(&word.0).into_owned()).collect();
            lock(&self.sent).push(words.join(" "));
        }
        let wait = if request.connection.as_str() == "test-slow" { 1500 } else { 10 };
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            Ok(EngineReply::Mongo(json!(1)))
        })
    }
}

/// The app's actions, with `test.count` and `test.sent`.
struct TestActions {
    inner: Arc<dyn AppActions>,
    sent: Sent,
}

impl AppActions for TestActions {
    fn get(&self, name: &str) -> Option<AppAction> {
        match name {
            "test.count" => Some(crate::actions::at_once(|_| Ok(json!(3)))),
            "test.sent" => {
                let sent = Arc::clone(&self.sent);
                Some(crate::actions::at_once(move |_| Ok(json!(*lock(&sent)))))
            }
            _ => self.inner.get(name),
        }
    }
}

/// The connections, with the test connections connected, named, and `test-read-only` read-only.
struct TestConnections(Arc<dyn Connections>);

impl Connections for TestConnections {
    fn is_read_only(&self, connection: &ConnectionId) -> bool {
        connection.as_str() == "test-read-only" || self.0.is_read_only(connection)
    }

    fn name(&self, connection: &ConnectionId) -> String {
        TEST_CONNECTIONS
            .iter()
            .find(|(id, _)| connection.as_str() == *id)
            .map_or_else(|| self.0.name(connection), |(_, name)| (*name).to_owned())
    }

    fn is_view(&self, connection: &ConnectionId, database: &str, collection: &str) -> bool {
        self.0.is_view(connection, database, collection)
    }

    fn is_connected(&self, connection: &ConnectionId) -> bool {
        is_test(connection) || self.0.is_connected(connection)
    }
}

/// The runner's ports with the test features, the test connections and the actions that read what was sent.
pub fn with_test_features(ports: RunnerPorts) -> RunnerPorts {
    let sent: Sent = Arc::new(Mutex::new(Vec::new()));
    RunnerPorts {
        features: Arc::new(TestFeatures(ports.features)),
        engines: Arc::new(TestEngines { inner: ports.engines, sent: Arc::clone(&sent) }),
        app_actions: Arc::new(TestActions { inner: ports.app_actions, sent }),
        connections: Arc::new(TestConnections(ports.connections)),
        ..ports
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use datardo_shared::feature::first_answers;

    fn context() -> Context {
        Context {
            feature: "test.destroy".into(),
            now: 0.0,
            platform: datardo_shared::feature::Platform::Linux,
            started_by: datardo_shared::feature::StartedBy::User,
            place: None,
            target: datardo_shared::target::Target::App,
            state: Arc::new(datardo_shared::state::initial_state()),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    #[test]
    fn destroy_asks_a_name_then_reads_the_count_then_deletes_three_keys() {
        let mut answers = first_answers(json!({ "connection": "test-read-only" }));
        assert!(matches!(destroy(&context(), &answers).unwrap(), Outcome::Ask { .. }));
        answers.insert("name".to_owned(), json!("orders"));
        assert!(matches!(destroy(&context(), &answers).unwrap(), Outcome::Read { .. }));
        answers.insert("count".to_owned(), json!(3));
        let Outcome::Run { plan } = destroy(&context(), &answers).unwrap() else { panic!("a plan") };
        assert_eq!(plan.steps.len(), 3);
        assert_eq!(plan.touches.as_deref(), Some("3 keys"));
    }

    #[test]
    fn the_plans_on_documents_and_keys_say_what_the_undo_history_keeps() {
        let args =
            json!({ "connection": "c1", "database": "shop", "collection": "orders", "ids": ["o1"], "set": { "a": 1 } });
        let Outcome::Run { plan } = update_documents(&context(), &first_answers(args)).unwrap() else {
            panic!("a plan")
        };
        assert_eq!(plan.title, "Update 1 documents");
        let args = json!({ "connection": "c1", "keys": ["k"], "value": "v" });
        let Outcome::Run { plan } = write_keys(&context(), &first_answers(args)).unwrap() else { panic!("a plan") };
        assert_eq!(plan.title, "Set 1 keys");
    }
}
