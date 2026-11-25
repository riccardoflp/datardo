//! Ported from `src/features/playground/runtime/calls.ts`
//! What passes between the process of a run and the main process (`playground.run`, D40, T6): the script's calls to
//! the database, each answered by the main process, the lines it prints, and how it ends. The process has the names
//! of `playground.runtime` and nothing else of Datardo; every value crosses as canonical Extended JSON, so that a value
//! read keeps its BSON type through the script and back (R5.5).

use crate::query::mongosh::ejson::js_entries;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::playgrounds::{RunError, RunValue};
use serde::{Deserialize, Serialize};

/// The object of the runtime a method is called on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Receiver {
    /// `db`, or a database of `getSiblingDB`, `getMongo().getDB` or a session.
    Database,
    /// A collection.
    Collection,
    /// A cursor of `find` or `aggregate`.
    Cursor,
    /// `db.getMongo()`.
    Mongo,
    /// A session.
    Session,
}

/// The step of a cursor's shape: `sort({ total: -1 })`, `limit(5)`. `map` stays in the process.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorShape {
    /// The shaping method.
    pub method: String,
    /// Its arguments, canonical Extended JSON.
    pub arguments: Vec<Json>,
}

/// The call that made a cursor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorOf {
    /// `find`.
    Find,
    /// `aggregate`.
    Aggregate,
}

/// A cursor of the script, which sends nothing until it is read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorCall {
    /// Its number in the run: the main process keeps the driver's cursor by it between reads (`next`, `hasNext`).
    pub id: u64,
    /// The call that made it.
    pub of: CursorOf,
    /// The database.
    pub database: String,
    /// Absent for `db.aggregate(…)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The arguments of `find` or `aggregate`.
    pub arguments: Vec<Json>,
    /// The steps of its shape.
    pub shape: Vec<CursorShape>,
}

/// A call of the script to the database, as the process sends it. The check of `playground.writes` is made on it in
/// the main process, so a script that redefines `db`, or calls `db["orders"]["deleteMany"]`, reaches the same check.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaygroundCall {
    /// The object the method is called on.
    pub on: Receiver,
    /// The database of the object the method is called on: `db`, `getSiblingDB`, `getMongo().getDB` or a session's.
    pub database: String,
    /// For a method of a collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The method.
    pub method: String,
    /// Its arguments, canonical Extended JSON.
    pub arguments: Vec<Json>,
    /// The script's current database at the call, which the step of a drop leaves out.
    pub script_database: String,
    /// The line of the call in the script, from 1, when the process knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The number of the session of the run the object belongs to (`session.getDatabase(…)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<u64>,
    /// For a read of a cursor: the cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<CursorCall>,
}

/// The first message of a run, from the main process: what to run.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStart {
    /// The rewritten text (`playground.rewrite`).
    pub code: String,
    /// The playground's default database, or the one of the last `use("…")` before a selection or a statement.
    pub database: String,
    /// The line of the script on which the text run starts, from 1: errors are reported on the script's lines.
    pub first_line: u64,
}

/// What the main process sends to the process of a run.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ToRun {
    /// What to run.
    Start(RunStart),
    /// The answer to the call `id`: its value.
    Reply {
        /// The number of the call.
        id: u64,
        /// What the call gives the script.
        value: Json,
    },
    /// The answer to the call `id`: the error the script gets.
    Throw {
        /// The number of the call.
        id: u64,
        /// The error.
        error: RunError,
        /// The server's error labels (`TransientTransactionError`), which `withTransaction` reads.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<Vec<String>>,
    },
}

/// What the process of a run sends to the main process.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FromRun {
    /// A call of the script to the database, answered with `id`.
    Call {
        /// The number of the call.
        id: u64,
        /// The call.
        call: PlaygroundCall,
    },
    /// A line the script printed.
    Print {
        /// The line.
        line: String,
    },
    /// The script ended with a value.
    Done {
        /// The value of its last expression.
        value: RunValue,
        /// The script's current database at its end.
        database: String,
    },
    /// The script ended with an error.
    Failed {
        /// The error.
        error: RunError,
        /// The script's current database at its end.
        database: String,
    },
}

/// How many documents of a cursor are shown as the result, and read (one more tells whether there are others).
pub const RESULT_DOCUMENTS: usize = 200;

/// The first key of a document, in JavaScript's order (`Object.keys(value)[0]`).
fn first_key(value: Option<&Json>) -> Option<&str> {
    match value {
        Some(Json::Object(object)) => js_entries(object).first().map(|(key, _)| key.as_str()),
        _ => None,
    }
}

/// A command given to `runCommand` or `adminCommand`, as an object: `"dropDatabase"` is `{ dropDatabase: 1 }`.
#[must_use]
pub fn command_document(argument: Option<&Json>) -> Json {
    match argument {
        Some(Json::String(name)) => {
            let mut one = JsonObject::new();
            one.insert("$numberInt".to_owned(), Json::String("1".to_owned()));
            let mut command = JsonObject::new();
            command.insert(name.clone(), Json::Object(one));
            Json::Object(command)
        }
        // `argument ?? {}`: nothing and null are an empty command.
        None | Some(Json::Null) => Json::Object(JsonObject::new()),
        Some(other) => other.clone(),
    }
}

/// The name of a command given to `runCommand` or `adminCommand`: its first key, or the name given alone.
#[must_use]
pub fn command_name(argument: Option<&Json>) -> String {
    match argument {
        Some(Json::String(name)) => name.clone(),
        other => first_key(other).unwrap_or("").to_owned(),
    }
}

fn database_command(database: &str, command: Json) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![command],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// The value as a document, when it is a document, not a list or a value.
fn plain_document(value: Option<&Json>) -> Option<&JsonObject> {
    match value {
        Some(Json::Object(object)) => Some(object),
        _ => None,
    }
}

/// `filter ?? {}`: nothing and null are an empty filter.
fn or_empty(value: Option<&Json>) -> Json {
    match value {
        None | Some(Json::Null) => Json::Object(JsonObject::new()),
        Some(other) => other.clone(),
    }
}

/// mongosh writes `find(filter, projection, options)`; the engine takes `[filter, options]`, with the projection among
/// the options.
#[must_use]
pub fn find_arguments(args: &[Json]) -> Vec<Json> {
    let Some(projection) = args.get(1) else {
        return args.to_vec();
    };
    let given: JsonObject = plain_document(args.get(2)).cloned().unwrap_or_default();
    let options = if plain_document(Some(projection)).is_some() {
        // `{ ...given, projection }`, its keys in JavaScript's order.
        let mut options: JsonObject =
            js_entries(&given).into_iter().map(|(key, item)| (key.clone(), item.clone())).collect();
        options.insert("projection".to_owned(), projection.clone());
        options
    } else {
        js_entries(&given).into_iter().map(|(key, item)| (key.clone(), item.clone())).collect()
    };
    vec![or_empty(args.first()), Json::Object(options)]
}

/// The request the main process sends for a call of a database or a collection, the method as mongosh names it
/// (engine-request, `MongoRequest.method`). Cursors and sessions are kept by the main process for the run and are not
/// single requests. `count` is `countDocuments`, `insert` one of the two inserts, `adminCommand` a command to `admin`.
#[must_use]
pub fn call_request(call: &PlaygroundCall) -> MongoRequest {
    let first = call.arguments.first();
    let request = |method: &str, arguments: Vec<Json>| MongoRequest {
        database: call.database.clone(),
        collection: call.collection.clone(),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    };
    match call.method.as_str() {
        "count" => request("countDocuments", call.arguments.clone()),
        "insert" => {
            let method = if matches!(first, Some(Json::Array(_))) { "insertMany" } else { "insertOne" };
            request(method, call.arguments.clone())
        }
        "adminCommand" => database_command("admin", command_document(first)),
        "runCommand" => database_command(&call.database, command_document(first)),
        "find" | "findOne" => request(&call.method, find_arguments(&call.arguments)),
        _ => request(&call.method, call.arguments.clone()),
    }
}

/// The pipeline of a call that runs one: `aggregate` on a collection or on `db`, or the command `aggregate`.
#[must_use]
pub fn pipeline_of(call: &PlaygroundCall) -> Option<Vec<Json>> {
    let first = call.arguments.first();
    if call.method == "aggregate" && matches!(call.on, Receiver::Collection | Receiver::Database) {
        // mongosh also takes the stages as separate arguments.
        return Some(match first {
            Some(Json::Array(stages)) => stages.clone(),
            _ => call.arguments.clone(),
        });
    }
    if call.on == Receiver::Cursor
        && let Some(cursor) = call.cursor.as_ref().filter(|cursor| cursor.of == CursorOf::Aggregate)
    {
        return Some(match cursor.arguments.first() {
            Some(Json::Array(pipeline)) => pipeline.clone(),
            _ => cursor.arguments.clone(),
        });
    }
    if (call.method == "runCommand" || call.method == "adminCommand") && command_name(first) == "aggregate" {
        return match command_document(first).get("pipeline") {
            Some(Json::Array(pipeline)) => Some(pipeline.clone()),
            _ => None,
        };
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn call(overrides: Json) -> PlaygroundCall {
        let mut base = json!({
            "on": "collection",
            "database": "shop",
            "collection": "orders",
            "method": "find",
            "arguments": [],
            "scriptDatabase": "shop",
        });
        if let (Some(fields), Json::Object(given)) = (base.as_object_mut(), overrides) {
            fields.extend(given);
        }
        serde_json::from_value(base).unwrap()
    }

    fn sent(request: MongoRequest) -> Json {
        to_json(&EngineRequest::Mongodb(request))
    }

    mod playground_runtime {
        use super::*;

        #[test]
        fn takes_the_stages_of_aggregate_as_separate_arguments() {
            let stages = json!([{ "$match": { "status": "paid" } }, { "$count": "n" }]);
            let separate = pipeline_of(&call(json!({ "method": "aggregate", "arguments": stages })));
            assert_eq!(separate.map(Json::from), Some(stages.clone()));
            let together = pipeline_of(&call(json!({ "method": "aggregate", "arguments": [stages] })));
            assert_eq!(together.map(Json::from), Some(stages));
        }

        #[test]
        fn counts_with_count_documents_and_inserts_with_one_of_the_two_inserts() {
            assert_eq!(call_request(&call(json!({ "method": "count", "arguments": [{}] }))).method, "countDocuments");
            assert_eq!(
                call_request(&call(json!({ "method": "insert", "arguments": [[{ "a": 1 }]] }))).method,
                "insertMany"
            );
            assert_eq!(
                call_request(&call(json!({ "method": "insert", "arguments": [{ "a": 1 }] }))).method,
                "insertOne"
            );
        }

        #[test]
        fn puts_the_projection_of_find_and_find_one_among_the_options_as_the_engine_takes_it() {
            let find_one = call_request(&call(json!({ "method": "findOne", "arguments": [{}, { "name": 1 }] })));
            assert_eq!(Json::from(find_one.arguments), json!([{}, { "projection": { "name": 1 } }]));
            let find = call_request(&call(
                json!({ "method": "find", "arguments": [{ "a": 1 }, { "name": 1 }, { "limit": 5 }] }),
            ));
            assert_eq!(Json::from(find.arguments), json!([{ "a": 1 }, { "limit": 5, "projection": { "name": 1 } }]));
            let plain = call_request(&call(json!({ "method": "find", "arguments": [{ "a": 1 }] })));
            assert_eq!(Json::from(plain.arguments), json!([{ "a": 1 }]));
        }

        #[test]
        fn sends_a_command_by_its_name_and_admin_command_to_admin() {
            let ping: PlaygroundCall = serde_json::from_value(json!({
                "on": "database",
                "database": "shop",
                "method": "runCommand",
                "arguments": ["ping"],
                "scriptDatabase": "shop",
            }))
            .unwrap();
            assert_eq!(
                sent(call_request(&ping)),
                json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "method": "runCommand",
                    "arguments": [{ "ping": { "$numberInt": "1" } }],
                })
            );
            let admin =
                call(json!({ "on": "database", "method": "adminCommand", "arguments": [{ "listDatabases": 1 }] }));
            assert_eq!(call_request(&admin).database, "admin");
        }

        #[test]
        fn reads_db_get_sibling_db_archive_orders_in_archive() {
            let request = call_request(&call(json!({ "database": "archive", "method": "countDocuments" })));
            assert_eq!(request.database, "archive");
            assert_eq!(request.collection.as_deref(), Some("orders"));
        }

        #[test]
        fn shows_200_documents_of_a_cursor() {
            assert_eq!(RESULT_DOCUMENTS, 200);
        }
    }

    mod calls {
        use super::*;

        #[test]
        fn reads_the_pipeline_of_an_aggregation_cursor_and_of_the_command() {
            let cursor = call(json!({
                "on": "cursor",
                "method": "toArray",
                "cursor": {
                    "id": 1,
                    "of": "aggregate",
                    "database": "shop",
                    "collection": "orders",
                    "arguments": [[{ "$limit": 1 }], { "allowDiskUse": true }],
                    "shape": [],
                },
            }));
            assert_eq!(pipeline_of(&cursor).map(Json::from), Some(json!([{ "$limit": 1 }])));
            let command = call(json!({
                "on": "database",
                "method": "runCommand",
                "arguments": [{ "aggregate": "orders", "pipeline": [{ "$out": "x" }], "cursor": {} }],
            }));
            assert_eq!(pipeline_of(&command).map(Json::from), Some(json!([{ "$out": "x" }])));
            let named = call(json!({ "on": "database", "method": "adminCommand", "arguments": ["aggregate"] }));
            assert_eq!(pipeline_of(&named), None);
            assert_eq!(pipeline_of(&call(json!({ "method": "find" }))), None);
        }

        #[test]
        fn names_a_command_by_its_first_key_in_javascript_order() {
            assert_eq!(command_name(Some(&json!({ "b": 1, "2": 1 }))), "2");
            assert_eq!(command_name(Some(&json!("ping"))), "ping");
            assert_eq!(command_name(Some(&json!([1]))), "");
            assert_eq!(command_name(None), "");
            assert_eq!(command_document(None), json!({}));
            assert_eq!(command_document(Some(&Json::Null)), json!({}));
            assert_eq!(command_document(Some(&json!(5))), json!(5));
        }

        #[test]
        fn keeps_the_arguments_of_find_without_a_projection_and_empties_a_null_filter() {
            assert_eq!(find_arguments(&[]), Vec::<Json>::new());
            assert_eq!(Json::from(find_arguments(&[Json::Null, json!(3)])), json!([{}, {}]));
            assert_eq!(
                Json::from(find_arguments(&[json!({}), json!({ "a": 1 }), json!({ "projection": 1, "limit": 2 })])),
                json!([{}, { "projection": { "a": 1 }, "limit": 2 }])
            );
        }

        #[test]
        fn crosses_as_the_messages_of_typescript() {
            let start = ToRun::Start(RunStart { code: "1".to_owned(), database: "shop".to_owned(), first_line: 3 });
            assert_eq!(to_json(&start), json!({ "kind": "start", "code": "1", "database": "shop", "firstLine": 3 }));
            let thrown = ToRun::Throw { id: 2, error: RunError { message: "no".to_owned(), line: None }, labels: None };
            assert_eq!(to_json(&thrown), json!({ "kind": "throw", "id": 2, "error": { "message": "no" } }));
            let done: FromRun = serde_json::from_value(json!({
                "kind": "done",
                "value": { "kind": "value", "value": { "$numberInt": "1" } },
                "database": "shop",
            }))
            .unwrap();
            assert_eq!(
                to_json(&done),
                json!({ "kind": "done", "value": { "kind": "value", "value": { "$numberInt": "1" } }, "database": "shop" })
            );
            let called = FromRun::Call { id: 1, call: call(json!({ "line": 2 })) };
            assert_eq!(
                to_json(&called),
                json!({
                    "kind": "call",
                    "id": 1,
                    "call": {
                        "on": "collection",
                        "database": "shop",
                        "collection": "orders",
                        "method": "find",
                        "arguments": [],
                        "scriptDatabase": "shop",
                        "line": 2,
                    },
                })
            );
        }
    }
}
