//! Ported from `src/features/playground/writes.ts`
//! Feature: playground.writes
//!
//! What holds for every write a script makes: refused on a read-only connection, confirmed first when it drops a
//! collection or a database and never otherwise (D40), not recorded in the undo history, and published for
//! redis-oplog when it is a write to documents. The check is made in the core on each call the process of the run
//! sends, before anything is sent: no code of the script can go around it.
//!
//! The writes to publish are given to `oplog.playground-writes` as [`PlaygroundWrite`], which is that card's input:
//! the call as the script made it, with its session and whether a transaction was open.

use super::runtime::calls::{PlaygroundCall, Receiver, call_request, command_document, command_name, pipeline_of};
use super::runtime::methods::{
    WRITE_STAGES, is_collection_write, is_database_write, is_document_write, is_read_command,
};
use super::text::writes as text_writes;
use super::types::json_object;
use crate::query::mongosh::ejson::number_of;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Danger, EngineStep, Plan, Step, Undo};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_entries;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// A MongoDB request as the TypeScript `MongoRequest` writes it: with `engine: "mongodb"`.
pub mod mongo_request_json {
    use datardo_shared::engine_request::{EngineRequest, MongoRequest};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Writes the request with its `engine`.
    ///
    /// # Errors
    ///
    /// The serializer's.
    pub fn serialize<S: Serializer>(request: &MongoRequest, serializer: S) -> Result<S::Ok, S::Error> {
        EngineRequest::Mongodb(request.clone()).serialize(serializer)
    }

    /// Reads the request, its `engine` left aside.
    ///
    /// # Errors
    ///
    /// The deserializer's.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<MongoRequest, D::Error> {
        MongoRequest::deserialize(deserializer)
    }
}

/// The connection of a run, as the check reads it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteConnection {
    /// The connection.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Whether it has a linked connection for redis-oplog (`oplog.scope` then says which collections publish).
    pub publishes: bool,
}

/// A write to documents made with a method of a collection, to publish for redis-oplog: the input of
/// `oplog.playground-writes`. Those of a transaction wait for its commit (`playground.sessions`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaygroundWrite {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The method as the script called it: `insertOne`, `updateMany`, `bulkWrite`…
    pub method: String,
    /// Its arguments as canonical Extended JSON, the options with them.
    pub arguments: Vec<Json>,
    /// The number of the run's session it was made in, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<u64>,
    /// What the core learned running it, as `oplog.playground-writes` takes it (its `PlaygroundWrite`): kept with the
    /// write while its transaction waits for the commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learned: Option<Json>,
}

/// A drop the script reached, which waits for the user's answer.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Drop {
    /// A collection is dropped.
    Collection {
        /// Its database.
        database: String,
        /// The collection.
        collection: String,
        /// The step, as `runner.step-text` writes the call the script made.
        step: String,
        /// The line of the call in the script.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u64>,
    },
    /// A database is dropped.
    Database {
        /// The database.
        database: String,
        /// The step.
        step: String,
        /// The line of the call in the script.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u64>,
    },
}

impl Drop {
    /// The step, as `runner.step-text` writes the call the script made.
    #[must_use]
    pub fn step(&self) -> &str {
        match self {
            Self::Collection { step, .. } | Self::Database { step, .. } => step,
        }
    }

    /// The line of the call in the script.
    #[must_use]
    pub fn line(&self) -> Option<u64> {
        match self {
            Self::Collection { line, .. } | Self::Database { line, .. } => *line,
        }
    }
}

/// What becomes of a call: sent (and published or not), refused with the script's error, or asked about first.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WriteCheck {
    /// The call is sent.
    Send {
        /// The request.
        #[serde(with = "mongo_request_json")]
        request: MongoRequest,
        /// The write to publish, when it is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        publish: Option<PlaygroundWrite>,
    },
    /// The call is refused.
    Refuse {
        /// The script's error.
        message: String,
    },
    /// The user is asked first.
    Ask {
        /// The drop.
        drop: Drop,
        /// The request, sent once confirmed.
        #[serde(with = "mongo_request_json")]
        request: MongoRequest,
    },
}

/// What is known of what a drop deletes, read before the question as `manage.drop-collection` reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DropFacts {
    /// A collection.
    Collection {
        /// Its documents.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        documents: Option<u64>,
        /// Its indexes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indexes: Option<u64>,
    },
    /// A view.
    View,
    /// A database.
    Database {
        /// Its collections.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collections: Option<u64>,
    },
    /// Nothing could be read.
    Unknown,
}

fn stage_name(stage: &Json) -> String {
    match stage {
        Json::Object(object) => js_entries(object).first().map(|(key, _)| (*key).clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// The settings of the profiler that `profile` changes whatever its level, also with `-1`.
const PROFILE_SETTINGS: [&str; 3] = ["slowms", "sampleRate", "filter"];

/// Whether a value of a command is false as the server reads a flag: missing, `false`, `null` or a number that is 0.
fn is_false_flag(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null | Json::Bool(false)) => true,
        other => number_of(other) == Some(0.0),
    }
}

/// The refusal of a command of the reading list used the way it writes: `profile` with a level other than `-1`
/// (which sets the profiler and creates `system.profile`) or with a setting of the profiler, `validate` with
/// `repair`.
fn writing_read_command(name: &str, command: &Json) -> Option<&'static str> {
    let command = json_object(Some(command))?;
    match name {
        "profile" if number_of(command.get("profile")) != Some(-1.0) => Some(text_writes::PROFILE_LEVEL),
        "profile" if PROFILE_SETTINGS.iter().any(|setting| command.contains_key(*setting)) => {
            Some(text_writes::PROFILE_SETTINGS)
        }
        "validate" if !is_false_flag(command.get("repair")) => Some(text_writes::VALIDATE_REPAIR),
        _ => None,
    }
}

fn refusal_on_read_only(call: &PlaygroundCall) -> Option<String> {
    if call.on == Receiver::Collection && is_collection_write(&call.method) {
        return Some(text_writes::read_only(&call.method));
    }
    if call.on == Receiver::Database && is_database_write(&call.method) {
        return Some(text_writes::read_only(&call.method));
    }
    let first = call.arguments.first();
    if call.on == Receiver::Database && (call.method == "runCommand" || call.method == "adminCommand") {
        let name = command_name(first);
        if !is_read_command(&name) {
            return Some(text_writes::command(&name));
        }
        if let Some(refusal) = writing_read_command(&name, &command_document(first)) {
            return Some(refusal.to_owned());
        }
    }
    pipeline_of(call)
        .unwrap_or_default()
        .iter()
        .map(stage_name)
        .find(|name| WRITE_STAGES.contains(&name.as_str()))
        .map(|stage| text_writes::pipeline(&stage))
}

fn drop_step(call: &PlaygroundCall) -> String {
    let request = EngineRequest::Mongodb(MongoRequest {
        database: call.database.clone(),
        collection: call.collection.clone(),
        method: call.method.clone(),
        arguments: call.arguments.clone(),
        limit: None,
        time_limit_ms: None,
        session: None,
    });
    let target = Target::Database { connection: ConnectionId::from(""), database: call.script_database.clone() };
    step_text(StepToWrite::Engine(&request), Some(&target))
}

/// The drop a call is, when it is one of the four calls of D40.
#[must_use]
pub fn drop_of(call: &PlaygroundCall) -> Option<Drop> {
    let step = drop_step(call);
    let line = call.line;
    if call.on == Receiver::Collection
        && call.method == "drop"
        && let Some(collection) = &call.collection
    {
        return Some(Drop::Collection { database: call.database.clone(), collection: collection.clone(), step, line });
    }
    if call.on != Receiver::Database {
        return None;
    }
    if call.method == "dropDatabase" {
        return Some(Drop::Database { database: call.database.clone(), step, line });
    }
    if call.method != "runCommand" && call.method != "adminCommand" {
        return None;
    }
    let database = if call.method == "adminCommand" { "admin".to_owned() } else { call.database.clone() };
    let first = call.arguments.first();
    let name = command_name(first);
    if name == "drop"
        && let Some(Json::String(dropped)) = json_object(first).and_then(|command| command.get("drop"))
    {
        return Some(Drop::Collection { database, collection: dropped.clone(), step, line });
    }
    (name == "dropDatabase").then_some(Drop::Database { database, step, line })
}

/// Feature: playground.writes — of a call the process of a run sends, whether it is sent, refused, or asked about
/// first (a drop, D40), and then with which name; and, for a write to documents on a connection that publishes, the
/// write `oplog.playground-writes` publishes.
#[must_use]
pub fn write_check(call: &PlaygroundCall, connection: &WriteConnection) -> WriteCheck {
    if connection.read_only
        && let Some(message) = refusal_on_read_only(call)
    {
        return WriteCheck::Refuse { message };
    }
    let request = call_request(call);
    let drop = if connection.read_only { None } else { drop_of(call) };
    if let Some(drop) = drop {
        return WriteCheck::Ask { drop, request };
    }
    let Some(collection) = call
        .collection
        .as_ref()
        .filter(|_| connection.publishes && call.on == Receiver::Collection && is_document_write(&call.method))
    else {
        return WriteCheck::Send { request, publish: None };
    };
    let publish = PlaygroundWrite {
        database: call.database.clone(),
        collection: collection.clone(),
        method: call.method.clone(),
        arguments: call.arguments.clone(),
        session: call.session,
        learned: None,
    };
    WriteCheck::Send { request, publish: Some(publish) }
}

/// The read made before a drop of a collection is asked about: `listCollections` with its name as the filter, in the
/// database of the call. An answer with no collection sends the call as it is, unasked; a read that fails asks.
#[must_use]
pub fn exists_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![serde_json::json!({ "name": collection })],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// The name the user types to confirm a drop: the collection's, or the database's.
#[must_use]
pub fn drop_name(drop: &Drop) -> &str {
    match drop {
        Drop::Collection { collection, .. } => collection,
        Drop::Database { database, .. } => database,
    }
}

fn drop_title(drop: &Drop, facts: &DropFacts) -> String {
    match drop {
        Drop::Database { database, .. } => text_writes::drop_database(database),
        Drop::Collection { database, collection, .. } => {
            let namespace = format!("{database}.{collection}");
            if *facts == DropFacts::View {
                text_writes::drop_view(&namespace)
            } else {
                text_writes::drop_collection(&namespace)
            }
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn deletes(facts: &DropFacts) -> String {
    match facts {
        DropFacts::Collection { documents: Some(documents), indexes: Some(indexes) } => {
            text_writes::deletes_documents(*documents as f64, *indexes as f64)
        }
        DropFacts::View => text_writes::VIEW_NOT_AFFECTED.to_owned(),
        DropFacts::Database { collections: Some(collections) } => text_writes::deletes_collections(*collections as f64),
        DropFacts::Collection { .. } | DropFacts::Database { .. } | DropFacts::Unknown => {
            text_writes::CANNOT_UNDO.to_owned()
        }
    }
}

/// Where a drop waits for its answer: the run's playground and its connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DropPlace {
    /// The playground's title.
    pub playground: String,
    /// The connection.
    pub connection: ConnectionId,
}

/// The destructive confirmation of a drop, as `runner.confirm` shows it: a plan of the one call, which the user types
/// the name of to send. **Drop** sends it and the script goes on with its result; **Cancel** sends nothing, and the
/// call throws [`cancelled_message`]. Nothing is recorded in the undo history.
#[must_use]
pub fn drop_plan(drop: &Drop, facts: &DropFacts, place: &DropPlace, request: MongoRequest) -> Plan {
    let step = EngineStep {
        text: drop.step().to_owned(),
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request: EngineRequest::Mongodb(request),
        writes: true,
        fed: None,
    };
    let mut sentences: Vec<String> =
        drop.line().map(|line| text_writes::drops_at(&place.playground, line)).into_iter().collect();
    sentences.push(deletes(facts));
    Plan {
        title: drop_title(drop, facts),
        steps: vec![Step::Engine(step)],
        danger: Danger::Destructive {
            text: sentences.join(" "),
            button: text_writes::DROP.to_owned(),
            name: drop_name(drop).to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text_writes::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// The error a cancelled drop throws in the script.
#[must_use]
pub fn cancelled_message(drop: &Drop) -> String {
    match drop {
        Drop::Collection { database, collection, .. } => {
            text_writes::cancelled_collection(&format!("{database}.{collection}"))
        }
        Drop::Database { database, .. } => text_writes::cancelled_database(database),
    }
}

/// The user's answer to a drop.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DropAnswer {
    /// **Drop**.
    Confirmed,
    /// **Cancel**.
    Cancelled,
}

/// The line of the Log under **Playground** for an answer: `db.orders.drop(): confirmed`.
#[must_use]
pub fn answer_line(drop: &Drop, answer: DropAnswer) -> String {
    match answer {
        DropAnswer::Confirmed => text_writes::confirmed(drop.step()),
        DropAnswer::Cancelled => text_writes::cancelled(drop.step()),
    }
}

#[cfg(test)]
mod tests {
    mod playground_writes {
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn local() -> WriteConnection {
            WriteConnection {
                id: ConnectionId::from("c-local"),
                name: "Local".to_owned(),
                read_only: false,
                publishes: false,
            }
        }

        fn production() -> WriteConnection {
            WriteConnection { name: "Production".to_owned(), read_only: true, ..local() }
        }

        fn publishing() -> WriteConnection {
            WriteConnection { publishes: true, ..local() }
        }

        fn on(collection: &str, method: &str, arguments: Vec<Json>) -> PlaygroundCall {
            PlaygroundCall {
                on: Receiver::Collection,
                database: "shop".to_owned(),
                collection: Some(collection.to_owned()),
                method: method.to_owned(),
                arguments,
                script_database: "shop".to_owned(),
                line: Some(1),
                session: None,
                cursor: None,
            }
        }

        fn on_db(method: &str, arguments: Vec<Json>, database: &str) -> PlaygroundCall {
            PlaygroundCall {
                on: Receiver::Database,
                database: database.to_owned(),
                collection: None,
                method: method.to_owned(),
                arguments,
                script_database: "shop".to_owned(),
                line: Some(4),
                session: None,
                cursor: None,
            }
        }

        const COLLECTION_METHODS: [&str; 21] = [
            "insertOne",
            "insertMany",
            "insert",
            "updateOne",
            "updateMany",
            "replaceOne",
            "deleteOne",
            "deleteMany",
            "findOneAndUpdate",
            "findOneAndReplace",
            "findOneAndDelete",
            "bulkWrite",
            "createIndex",
            "createIndexes",
            "dropIndex",
            "dropIndexes",
            "createSearchIndex",
            "updateSearchIndex",
            "dropSearchIndex",
            "drop",
            "renameCollection",
        ];

        fn asked_drop(call: &PlaygroundCall) -> Drop {
            match write_check(call, &local()) {
                WriteCheck::Ask { drop, .. } => drop,
                other => panic!("Expected a question, got {other:?}"),
            }
        }

        fn check(call: &PlaygroundCall, connection: &WriteConnection) -> Json {
            to_json(&write_check(call, connection))
        }

        fn kind(call: &PlaygroundCall, connection: &WriteConnection) -> Json {
            check(call, connection).get("kind").cloned().unwrap_or(Json::Null)
        }

        fn request(database: &str, collection: Option<&str>, method: &str) -> MongoRequest {
            MongoRequest {
                database: database.to_owned(),
                collection: collection.map(str::to_owned),
                method: method.to_owned(),
                arguments: Vec::new(),
                limit: None,
                time_limit_ms: None,
                session: None,
            }
        }

        fn place() -> DropPlace {
            DropPlace { playground: "Playground 1".to_owned(), connection: local().id }
        }

        fn danger_text(plan: &Plan) -> String {
            match &plan.danger {
                Danger::Destructive { text, .. } => text.clone(),
                _ => String::new(),
            }
        }

        #[test]
        fn refuses_every_write_on_a_read_only_connection_with_its_own_name() {
            for method in COLLECTION_METHODS {
                assert_eq!(
                    check(&on("orders", method, vec![]), &production()),
                    json!({ "kind": "refuse", "message": format!("{method}() is not allowed: the connection is read-only.") })
                );
            }
            for method in ["createCollection", "createView", "dropDatabase"] {
                assert_eq!(
                    check(&on_db(method, vec![], "shop"), &production()),
                    json!({ "kind": "refuse", "message": format!("{method}() is not allowed: the connection is read-only.") })
                );
            }
        }

        #[test]
        fn refuses_a_pipeline_with_out_or_merge_on_a_read_only_connection() {
            assert_eq!(
                check(&on("orders", "aggregate", vec![json!([{ "$match": {} }, { "$out": "copy" }])]), &production()),
                json!({ "kind": "refuse", "message": "A pipeline with $out is not allowed: the connection is read-only." })
            );
            assert_eq!(
                check(&on_db("aggregate", vec![json!([{ "$merge": "copy" }])], "shop"), &production()).get("message"),
                Some(&json!("A pipeline with $merge is not allowed: the connection is read-only."))
            );
            let command = json!({ "aggregate": "orders", "pipeline": [{ "$out": "copy" }], "cursor": {} });
            assert_eq!(
                check(&on_db("runCommand", vec![command], "shop"), &production()).get("message"),
                Some(&json!("A pipeline with $out is not allowed: the connection is read-only."))
            );
        }

        #[test]
        fn runs_only_the_reading_commands_on_a_read_only_connection() {
            assert_eq!(kind(&on_db("runCommand", vec![json!({ "ping": 1 })], "shop"), &production()), json!("send"));
            assert_eq!(
                check(&on_db("runCommand", vec![json!({ "create": "x" })], "shop"), &production()),
                json!({ "kind": "refuse", "message": "The command create is not allowed: the connection is read-only." })
            );
            assert_eq!(
                check(&on_db("runCommand", vec![json!("dropDatabase")], "shop"), &production()),
                json!({
                    "kind": "refuse",
                    "message": "The command dropDatabase is not allowed: the connection is read-only."
                })
            );
        }

        #[test]
        fn refuses_profile_with_a_level_other_than_minus_1_and_validate_with_repair_on_a_read_only_connection() {
            const LEVEL: &str = "Changing the profiler (the command profile with a level other than -1) is not \
                                 allowed: the connection is read-only.";
            const SETTINGS: &str = "Changing the profiler's settings (the command profile with slowms, sampleRate or \
                                    filter) is not allowed: the connection is read-only.";
            const REPAIR: &str = "The command validate with repair is not allowed: the connection is read-only.";
            let message = |method: &str, command: Json| {
                check(&on_db(method, vec![command], "shop"), &production()).get("message").cloned()
            };
            for read in [
                json!({ "profile": { "$numberInt": "-1" } }),
                json!({ "profile": { "$numberDouble": "-1.0" } }),
                json!({ "profile": -1 }),
                json!({ "validate": "orders" }),
                json!({ "validate": "orders", "repair": false }),
                json!({ "validate": "orders", "repair": { "$numberInt": "0" } }),
            ] {
                assert_eq!(
                    kind(&on_db("runCommand", vec![read.clone()], "shop"), &production()),
                    json!("send"),
                    "{read}"
                );
            }
            for level in [
                json!({ "profile": { "$numberInt": "2" } }),
                json!({ "profile": { "$numberInt": "0" }, "slowms": { "$numberInt": "5" } }),
                json!({ "profile": "-1" }),
                json!("profile"),
            ] {
                assert_eq!(message("runCommand", level.clone()), Some(json!(LEVEL)), "{level}");
            }
            assert_eq!(message("adminCommand", json!({ "profile": { "$numberInt": "1" } })), Some(json!(LEVEL)));
            for settings in [
                json!({ "profile": { "$numberInt": "-1" }, "slowms": { "$numberInt": "5" } }),
                json!({ "profile": { "$numberInt": "-1" }, "sampleRate": { "$numberDouble": "0.5" } }),
                json!({ "profile": { "$numberInt": "-1" }, "filter": { "millis": { "$gt": 1 } } }),
            ] {
                assert_eq!(message("runCommand", settings.clone()), Some(json!(SETTINGS)), "{settings}");
            }
            for repair in [
                json!({ "validate": "orders", "repair": true }),
                json!({ "validate": "orders", "repair": { "$numberInt": "1" } }),
                json!({ "validate": "orders", "repair": "yes" }),
            ] {
                assert_eq!(message("runCommand", repair.clone()), Some(json!(REPAIR)), "{repair}");
            }
            // On a connection that is not read-only both are sent as they are.
            let profile = on_db("runCommand", vec![json!({ "profile": { "$numberInt": "2" } })], "shop");
            assert_eq!(kind(&profile, &local()), json!("send"));
            let repair = on_db("runCommand", vec![json!({ "validate": "orders", "repair": true })], "shop");
            assert_eq!(kind(&repair, &local()), json!("send"));
        }

        #[test]
        fn does_not_refuse_reading_and_never_asks_on_a_read_only_connection() {
            assert_eq!(kind(&on("orders", "find", vec![json!({})]), &production()), json!("send"));
            assert_eq!(kind(&on("orders", "drop", vec![]), &production()), json!("refuse"));
        }

        #[test]
        fn asks_before_db_orders_drop_with_the_step_and_the_name_to_type() {
            let drop = asked_drop(&on("orders", "drop", vec![]));
            assert_eq!(
                to_json(&drop),
                json!({
                    "kind": "collection",
                    "database": "shop",
                    "collection": "orders",
                    "step": "db.orders.drop()",
                    "line": 1
                })
            );
            let Drop::Collection { database, collection, .. } = &drop else { panic!("Expected a collection") };
            assert_eq!(
                to_json(&EngineRequest::Mongodb(exists_request(database, collection))),
                json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "method": "listCollections",
                    "arguments": [{ "name": "orders" }]
                })
            );
            let plan = drop_plan(
                &drop,
                &DropFacts::Collection { documents: Some(1234), indexes: Some(2) },
                &place(),
                request("shop", Some("orders"), "drop"),
            );
            assert_eq!(plan.title, "Drop collection shop.orders");
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "destructive",
                    "text": "The script of Playground 1 drops it at line 1. Deletes 1,234 documents and 2 indexes. This cannot be undone.",
                    "button": "Drop",
                    "name": "orders"
                })
            );
            assert_eq!(plan.steps.first().map(Step::text), Some("db.orders.drop()"));
            assert!(!plan.publishes);
        }

        #[test]
        fn says_only_this_cannot_be_undone_when_the_numbers_could_not_be_read() {
            let drop = asked_drop(&on("old", "drop", vec![]));
            let plan = drop_plan(&drop, &DropFacts::Unknown, &place(), request("shop", None, "drop"));
            assert_eq!(danger_text(&plan), "The script of Playground 1 drops it at line 1. This cannot be undone.");
        }

        #[test]
        fn asks_about_a_view_with_its_own_title() {
            let drop = asked_drop(&on("recent", "drop", vec![]));
            let plan = drop_plan(&drop, &DropFacts::View, &place(), request("shop", None, "drop"));
            assert_eq!(plan.title, "Drop view shop.recent");
            assert!(
                danger_text(&plan)
                    .contains("The documents of its source collection are not affected. This cannot be undone.")
            );
        }

        #[test]
        fn asks_before_run_command_drop_orders() {
            let drop = to_json(&asked_drop(&on_db("runCommand", vec![json!({ "drop": "orders" })], "shop")));
            assert_eq!(drop.get("kind"), Some(&json!("collection")));
            assert_eq!(drop.get("collection"), Some(&json!("orders")));
            assert_eq!(drop.get("step"), Some(&json!("db.runCommand({ drop: \"orders\" })")));
        }

        #[test]
        fn asks_before_dropping_a_database_in_any_of_its_ways() {
            let sibling = asked_drop(&on_db("dropDatabase", vec![], "archive"));
            let shown = to_json(&sibling);
            assert_eq!(shown.get("kind"), Some(&json!("database")));
            assert_eq!(shown.get("database"), Some(&json!("archive")));
            assert_eq!(sibling.step(), "db.getSiblingDB(\"archive\").dropDatabase()");
            let database_of = |call: PlaygroundCall| {
                let drop = to_json(&asked_drop(&call));
                (drop.get("kind").cloned(), drop.get("database").cloned())
            };
            assert_eq!(
                database_of(on_db("runCommand", vec![json!({ "dropDatabase": 1 })], "shop")),
                (Some(json!("database")), Some(json!("shop")))
            );
            assert_eq!(
                database_of(on_db("runCommand", vec![json!("dropDatabase")], "shop")),
                (Some(json!("database")), Some(json!("shop")))
            );
            assert_eq!(
                database_of(on_db("adminCommand", vec![json!({ "dropDatabase": 1 })], "shop")).1,
                Some(json!("admin"))
            );
            let plan = drop_plan(
                &sibling,
                &DropFacts::Database { collections: Some(3) },
                &place(),
                request("archive", None, "dropDatabase"),
            );
            assert_eq!(plan.title, "Drop database archive");
            assert_eq!(to_json(&plan.danger).get("name"), Some(&json!("archive")));
        }

        #[test]
        fn asks_nothing_for_the_writes_that_are_not_drops() {
            assert_eq!(kind(&on("orders", "deleteMany", vec![json!({})]), &local()), json!("send"));
            assert_eq!(
                kind(&on("orders", "renameCollection", vec![json!("users"), json!(true)]), &local()),
                json!("send")
            );
            assert_eq!(kind(&on("orders", "dropIndexes", vec![]), &local()), json!("send"));
            assert_eq!(drop_of(&on("orders", "deleteMany", vec![])), None);
        }

        #[test]
        fn gives_the_error_of_a_cancelled_drop_and_the_lines_of_the_log() {
            let drop = asked_drop(&on("orders", "drop", vec![]));
            assert_eq!(cancelled_message(&drop), "Dropping shop.orders was cancelled.");
            assert_eq!(
                cancelled_message(&asked_drop(&on_db("dropDatabase", vec![], "shop"))),
                "Dropping the database shop was cancelled."
            );
            assert_eq!(answer_line(&drop, DropAnswer::Confirmed), "db.orders.drop(): confirmed");
            assert_eq!(answer_line(&drop, DropAnswer::Cancelled), "db.orders.drop(): cancelled");
        }

        #[test]
        fn publishes_the_writes_to_documents_of_a_collection_with_their_session() {
            let update = on("orders", "updateOne", vec![json!({ "_id": 7 }), json!({ "$set": { "status": "paid" } })]);
            let checked = check(&PlaygroundCall { session: Some(1), ..update.clone() }, &publishing());
            assert_eq!(checked.get("kind"), Some(&json!("send")));
            let publish = checked.get("publish").cloned().unwrap_or(Json::Null);
            for (key, value) in [
                ("database", json!("shop")),
                ("collection", json!("orders")),
                ("method", json!("updateOne")),
                ("session", json!(1)),
            ] {
                assert_eq!(publish.get(key), Some(&value), "{key}");
            }
            assert!(check(&update, &local()).get("publish").is_none());
        }

        #[test]
        fn publishes_nothing_of_run_command_of_a_pipeline_or_of_an_index() {
            let insert = on_db("runCommand", vec![json!({ "insert": "orders", "documents": [{ "_id": 8 }] })], "shop");
            assert!(check(&insert, &publishing()).get("publish").is_none());
            assert!(
                check(&on("orders", "aggregate", vec![json!([{ "$out": "copy" }])]), &publishing())
                    .get("publish")
                    .is_none()
            );
            assert!(
                check(&on("orders", "createIndex", vec![json!({ "a": 1 })]), &publishing()).get("publish").is_none()
            );
        }
    }
}
