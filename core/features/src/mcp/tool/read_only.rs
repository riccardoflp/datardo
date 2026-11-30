//! Ported from `src/features/mcp/tool/read-only.ts`
//! The last guard of the MCP server's promise (`mcp.server`, R5.6): what the main process lets a tool send. The tools
//! are written to read only; this checks each request again before it leaves, whatever arguments a client crafted, so
//! that nothing a tool sends can write, kill an operation or change a server setting. A MongoDB request is one of the
//! methods that read, a command of `runCommand` one that reads (`profile` only as `-1`, which reads the level), a
//! pipeline without `$out` or `$merge`; a Redis command is one of those the cards list in **Reads**. An app action is one
//! of those the tools ask the main process, and a tab opened is never a console or a playground.

use crate::mcp::refuse_write_stages::write_stage_anywhere;
use crate::mcp::types::MCP_ACTIONS;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::js::js_entries;
use datardo_shared::json::{Json, JsonObject};

/// The methods of MongoDB a tool may call: they read.
const MONGO_METHODS: [&str; 10] = [
    "find",
    "findOne",
    "aggregate",
    "countDocuments",
    "estimatedDocumentCount",
    "distinct",
    "listCollections",
    "listIndexes",
    "watch",
    "runCommand",
];

/// The commands of `runCommand` a tool may send: they read.
const MONGO_COMMANDS: [&str; 12] = [
    "hello",
    "buildInfo",
    "listDatabases",
    "serverStatus",
    "dbStats",
    "replSetGetStatus",
    "replSetGetConfig",
    "currentOp",
    "getLog",
    "profile",
    "explain",
    "ping",
];

/// The commands `explain` may wrap.
const EXPLAINED_COMMANDS: [&str; 4] = ["find", "aggregate", "count", "distinct"];

/// The Redis commands a tool may send, with the subcommands they need when they have some.
const REDIS_COMMANDS: [(&str, Option<&[&str]>); 22] = [
    ("SCAN", None),
    ("TYPE", None),
    ("PTTL", None),
    ("STRLEN", None),
    ("HLEN", None),
    ("LLEN", None),
    ("SCARD", None),
    ("ZCARD", None),
    ("XLEN", None),
    ("GETRANGE", None),
    ("HSCAN", None),
    ("LRANGE", None),
    ("SSCAN", None),
    ("ZRANGE", None),
    ("XRANGE", None),
    ("INFO", None),
    ("PING", None),
    ("OBJECT", Some(&["ENCODING"])),
    ("MEMORY", Some(&["USAGE", "STATS", "DOCTOR"])),
    ("SLOWLOG", Some(&["GET", "LEN"])),
    ("CLIENT", Some(&["LIST"])),
    ("CONFIG", Some(&["GET"])),
];

/// The one parameter `CONFIG GET` may read: no password of the configuration is ever read.
const CONFIG_READ: &str = "slowlog-log-slower-than";

fn record_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// The first key of an object, in the order `Object.keys` gives them.
fn first_key(object: &JsonObject) -> Option<&str> {
    js_entries(object).first().map(|(key, _)| key.as_str())
}

/// Whether a pipeline has no stage that writes: no `$out`, no `$merge`, spaces around the name ignored, at the top nor
/// in the pipelines nested in `$facet`, `$lookup` and `$unionWith`. `None` (no pipeline) reads.
#[must_use]
pub fn is_reading_pipeline(pipeline: Option<&Json>) -> bool {
    let Some(pipeline) = pipeline else {
        return true;
    };
    let Json::Array(stages) = pipeline else {
        return false;
    };
    stages.iter().all(Json::is_object) && write_stage_anywhere(pipeline).is_none()
}

fn is_reading_command(command: Option<&JsonObject>) -> bool {
    let Some(command) = command else {
        return false;
    };
    let Some(name) = first_key(command).filter(|name| MONGO_COMMANDS.contains(name)) else {
        return false;
    };
    if name == "profile" {
        let level = command.get("profile");
        return level.and_then(Json::as_f64) == Some(-1.0)
            || record_of(level).and_then(|record| record.get("$numberInt")).and_then(Json::as_str) == Some("-1");
    }
    if name == "explain" {
        let Some(inner) = record_of(command.get("explain")) else {
            return false;
        };
        return first_key(inner).is_some_and(|inner_name| EXPLAINED_COMMANDS.contains(&inner_name))
            && is_reading_pipeline(inner.get("pipeline"));
    }
    true
}

/// Whether a request to MongoDB reads only.
#[must_use]
pub fn is_reading_mongo_request(request: &MongoRequest) -> bool {
    if !MONGO_METHODS.contains(&request.method.as_str()) {
        return false;
    }
    let first = request.arguments.first();
    match request.method.as_str() {
        // `first ?? []`: no pipeline, or `null`, is an empty one.
        "aggregate" | "watch" => {
            first.filter(|first| !first.is_null()).is_none_or(|first| is_reading_pipeline(Some(first)))
        }
        "runCommand" => is_reading_command(record_of(first)),
        _ => true,
    }
}

/// A word of a command as `TextDecoder` reads it: invalid sequences replaced, a byte order mark at the start dropped.
fn text_decode(word: &[u8]) -> String {
    let text = String::from_utf8_lossy(word);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// Whether a command to Redis is one of those the tools read with.
#[must_use]
pub fn is_reading_redis_request(request: &RedisRequest) -> bool {
    let words: Vec<String> = request.command.iter().map(|word| text_decode(word.as_slice())).collect();
    let name = words.first().map(|word| word.to_uppercase()).unwrap_or_default();
    let sub = words.get(1).map(|word| word.to_uppercase()).unwrap_or_default();
    let Some((_, subcommands)) = REDIS_COMMANDS.iter().find(|(command, _)| *command == name) else {
        return false;
    };
    if let Some(subcommands) = subcommands
        && !subcommands.contains(&sub.as_str())
    {
        return false;
    }
    if name == "CONFIG" {
        return words.len() == 3 && words.get(2).is_some_and(|word| word == CONFIG_READ);
    }
    true
}

/// Whether a request a tool asks to send reads only.
#[must_use]
pub fn is_reading_request(request: &ConnectionRequest) -> bool {
    match &request.request {
        EngineRequest::Mongodb(asked) => is_reading_mongo_request(asked),
        EngineRequest::Redis(asked) => is_reading_redis_request(asked),
    }
}

/// The app actions the main process answers for the tools; any other is refused.
pub const TOOL_ACTIONS: [&str; 9] = [
    MCP_ACTIONS.connect,
    MCP_ACTIONS.undo_history,
    MCP_ACTIONS.undo_write,
    MCP_ACTIONS.open_tab,
    "saved-query.list",
    // The advice of the Index advisor, from reads only (`advisor.read-indexes`, `advisor.read-slow-operations`).
    "advisor.analyze",
    // The reads of the Sharding section through a mongos, for `sharding_status`: it never starts or stops the balancer.
    "monitor.sharding",
    // The references of a database sampled again for `describe_relations` (`relation.detect`): reads only, kept for the
    // tabs as a diagram's sample is.
    "relation.detect",
    // The query of `open_query` and `open_explain` put in a collection tab already open (`saved-query.load`), with
    // Collation and Hint emptied: it writes nothing to a deployment.
    "saved-query.load",
];

/// The kinds of tab no tool opens: a console or a playground, where a command or a script would run.
const CLOSED_KINDS: [&str; 2] = ["console", "playground"];

/// Whether the intent of `mcp.open-tab` opens a tab the tools may open: `tab.open`, never a console or a playground.
#[must_use]
pub fn is_tool_tab(intent: Option<&Json>) -> bool {
    let record = record_of(intent);
    let args = record_of(record.and_then(|record| record.get("args")));
    let shows = record_of(args.and_then(|args| args.get("shows")));
    let kind = shows.and_then(|shows| shows.get("kind")).and_then(Json::as_str);
    record.and_then(|record| record.get("feature")).and_then(Json::as_str) == Some("tab.open")
        && kind.is_some_and(|kind| !CLOSED_KINDS.contains(&kind))
}

/// The sentence a tool gets for a request the guard did not send.
#[must_use]
pub fn not_sent_sentence(request: &ConnectionRequest) -> String {
    let what = match &request.request {
        EngineRequest::Mongodb(asked) if asked.method == "runCommand" => record_of(asked.arguments.first())
            .and_then(first_key)
            .map_or_else(|| "runCommand".to_owned(), str::to_owned),
        EngineRequest::Mongodb(asked) => asked.method.clone(),
        EngineRequest::Redis(asked) => {
            let name = asked.command.first().map(|word| text_decode(word.as_slice())).unwrap_or_default();
            if name.is_empty() { "the command".to_uppercase() } else { name.to_uppercase() }
        }
    };
    format!("Datardo's MCP server only reads: {what} was not sent.")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_server {
        use super::super::*;
        use crate::mcp::testing::{cache, local};
        use datardo_shared::engine_request::redis_command;
        use serde_json::json;

        fn mongo_in(method: &str, args: Vec<Json>, collection: Option<&str>) -> ConnectionRequest {
            ConnectionRequest {
                connection: local().saved.id,
                request: EngineRequest::Mongodb(MongoRequest {
                    database: "shop".to_owned(),
                    collection: collection.map(str::to_owned),
                    method: method.to_owned(),
                    arguments: args,
                    limit: None,
                    time_limit_ms: None,
                    session: None,
                }),
            }
        }

        fn mongo(method: &str, args: Vec<Json>) -> ConnectionRequest {
            mongo_in(method, args, Some("orders"))
        }

        fn command(body: Json) -> ConnectionRequest {
            mongo_in("runCommand", vec![body], None)
        }

        fn redis(words: &[&str]) -> ConnectionRequest {
            ConnectionRequest { connection: cache().saved.id, request: EngineRequest::Redis(redis_command(0, words)) }
        }

        #[test]
        fn the_promise_no_method_of_mongodb_that_writes_passes_whatever_its_arguments() {
            for method in [
                "insertOne",
                "insertMany",
                "updateOne",
                "updateMany",
                "replaceOne",
                "deleteOne",
                "deleteMany",
                "findOneAndUpdate",
                "findOneAndDelete",
                "findOneAndReplace",
                "bulkWrite",
                "createIndex",
                "dropIndex",
                "drop",
                "dropDatabase",
                "renameCollection",
                "createCollection",
                "eval",
            ] {
                assert!(!is_reading_request(&mongo(method, vec![json!({}), json!({})])), "{method}");
            }
            for method in ["find", "findOne", "countDocuments", "estimatedDocumentCount", "distinct", "listIndexes"] {
                assert!(is_reading_request(&mongo(method, vec![json!({})])), "{method}");
            }
        }

        #[test]
        fn the_promise_no_command_that_writes_kills_or_changes_a_setting_passes() {
            for body in [
                json!({ "insert": "orders", "documents": [{}] }),
                json!({ "update": "orders", "updates": [] }),
                json!({ "delete": "orders", "deletes": [] }),
                json!({ "findAndModify": "orders", "remove": true }),
                json!({ "drop": "orders" }),
                json!({ "dropDatabase": 1 }),
                json!({ "killOp": 1, "op": 12 }),
                json!({ "killCursors": "orders", "cursors": [] }),
                json!({ "killSessions": [] }),
                json!({ "setParameter": 1, "logLevel": 5 }),
                json!({ "setFeatureCompatibilityVersion": "8.0" }),
                json!({ "setProfilingLevel": 2 }),
                json!({ "profile": 2 }),
                json!({ "profile": 0 }),
                json!({ "profile": { "$numberInt": "1" } }),
                json!({ "replSetStepDown": 60 }),
                json!({ "shutdown": 1 }),
                json!({ "fsync": 1, "lock": true }),
                json!({ "createUser": "eve", "pwd": "x", "roles": [] }),
                json!({ "explain": { "delete": "orders", "deletes": [] } }),
                json!({ "explain": { "update": "orders", "updates": [] } }),
                json!({ "explain": { "findAndModify": "orders", "remove": true } }),
                json!({ "explain": { "aggregate": "orders", "pipeline": [{ "$out": "copy" }], "cursor": {} } }),
                json!({ "explain": { "aggregate": "orders", "pipeline": [{ " $merge ": { "into": "copy" } }], "cursor": {} } }),
                json!({ "aggregate": "orders", "pipeline": [], "cursor": {} }),
                json!({}),
                json!([]),
            ] {
                assert!(!is_reading_request(&command(body.clone())), "{body}");
            }
            for body in [
                json!({ "hello": 1 }),
                json!({ "serverStatus": 1 }),
                json!({ "currentOp": 1, "$all": true }),
                json!({ "profile": -1 }),
                json!({ "profile": { "$numberInt": "-1" } }),
                json!({ "explain": { "find": "orders", "filter": {} }, "verbosity": "executionStats" }),
                json!({ "explain": { "aggregate": "orders", "pipeline": [{ "$match": {} }], "cursor": {} } }),
            ] {
                assert!(is_reading_request(&command(body.clone())), "{body}");
            }
        }

        #[test]
        fn the_promise_a_pipeline_with_out_or_merge_spaced_or_nested_as_a_stage_never_passes() {
            assert!(!is_reading_pipeline(Some(&json!([{ "$match": {} }, { "$out": "copy" }]))));
            assert!(!is_reading_pipeline(Some(&json!([{ " $out ": "copy" }]))));
            assert!(!is_reading_pipeline(Some(&json!([{ "$merge": { "into": "copy" } }]))));
            assert!(!is_reading_pipeline(Some(&json!("[{ $out: \"copy\" }]"))));
            assert!(!is_reading_pipeline(Some(&json!([5]))));
            assert!(!is_reading_pipeline(Some(&json!([{ "$facet": { "a": [{ "$out": "copy" }] } }]))));
            assert!(!is_reading_pipeline(Some(&json!([{
                "$lookup": {
                    "from": "x",
                    "as": "y",
                    "pipeline": [{ "$unionWith": { "coll": "z", "pipeline": [{ "$merge": { "into": "w" } }] } }],
                },
            }]))));
            assert!(!is_reading_request(&mongo("aggregate", vec![json!([{ "$out": "copy" }])])));
            assert!(!is_reading_request(&mongo("watch", vec![json!([{ "$merge": { "into": "copy" } }])])));
            assert!(is_reading_request(&mongo(
                "aggregate",
                vec![json!([{ "$match": {} }, { "$group": { "_id": "$a" } }])]
            )));
        }

        #[test]
        fn the_promise_only_the_redis_commands_the_tools_read_with_pass_in_any_case_and_config_get_of_one_parameter() {
            let refused: [&[&str]; 27] = [
                &["SET", "k", "v"],
                &["set", "k", "v"],
                &["DEL", "k"],
                &["UNLINK", "k"],
                &["FLUSHALL"],
                &["FLUSHDB"],
                &["EXPIRE", "k", "1"],
                &["RENAME", "k", "j"],
                &["EVAL", "return 1", "0"],
                &["FUNCTION", "FLUSH"],
                &["SCRIPT", "FLUSH"],
                &["CONFIG", "SET", "slowlog-log-slower-than", "0"],
                &["CONFIG", "GET", "requirepass"],
                &["CONFIG", "GET", "*"],
                &["CONFIG", "GET", "slowlog-log-slower-than", "requirepass"],
                &["CONFIG", "RESETSTAT"],
                &["CLIENT", "KILL", "ID", "1"],
                &["CLIENT", "PAUSE", "1000"],
                &["SLOWLOG", "RESET"],
                &["MEMORY", "PURGE"],
                &["OBJECT", "FREQ", "k"],
                &["SELECT", "1"],
                &["SHUTDOWN"],
                &["DEBUG", "SLEEP", "1"],
                &["MULTI"],
                &["GET", "k"],
                &[],
            ];
            for words in refused {
                assert!(!is_reading_request(&redis(words)), "{}", words.join(" "));
            }
            let read: [&[&str]; 10] = [
                &["SCAN", "0", "MATCH", "orders:*"],
                &["scan", "0"],
                &["TYPE", "k"],
                &["OBJECT", "encoding", "k"],
                &["MEMORY", "USAGE", "k"],
                &["SLOWLOG", "GET", "20"],
                &["CLIENT", "LIST"],
                &["CONFIG", "GET", "slowlog-log-slower-than"],
                &["INFO", "memory"],
                &["GETRANGE", "k", "0", "99"],
            ];
            for words in read {
                assert!(is_reading_request(&redis(words)), "{}", words.join(" "));
            }
        }

        #[test]
        fn says_a_request_that_was_not_sent_in_one_sentence() {
            assert_eq!(
                not_sent_sentence(&redis(&["flushall"])),
                "Datardo's MCP server only reads: FLUSHALL was not sent."
            );
            assert_eq!(
                not_sent_sentence(&command(json!({ "dropDatabase": 1 }))),
                "Datardo's MCP server only reads: dropDatabase was not sent."
            );
            assert_eq!(
                not_sent_sentence(&mongo("deleteMany", vec![json!({})])),
                "Datardo's MCP server only reads: deleteMany was not sent."
            );
        }

        #[test]
        fn answers_only_the_app_actions_the_tools_ask_and_opens_no_console_or_playground() {
            let mut actions = TOOL_ACTIONS.to_vec();
            actions.sort_unstable();
            assert_eq!(
                actions,
                vec![
                    "advisor.analyze",
                    "mcp.connect",
                    "mcp.open-tab",
                    "mcp.undo-history",
                    "mcp.undo-write",
                    "monitor.sharding",
                    "relation.detect",
                    "saved-query.list",
                    "saved-query.load",
                ]
            );
            assert!(is_tool_tab(Some(
                &json!({ "feature": "tab.open", "args": { "shows": { "kind": "collection" } } })
            )));
            assert!(!is_tool_tab(Some(&json!({ "feature": "tab.open", "args": { "shows": { "kind": "console" } } }))));
            assert!(!is_tool_tab(Some(
                &json!({ "feature": "tab.open", "args": { "shows": { "kind": "playground" } } })
            )));
            assert!(!is_tool_tab(Some(
                &json!({ "feature": "document.delete", "args": { "shows": { "kind": "collection" } } })
            )));
            assert!(!is_tool_tab(Some(&Json::Null)));
        }
    }
}
