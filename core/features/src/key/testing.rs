//! What the unit tests of the keys area build their contexts from (`test/unit/key/context.ts`): the connection Cache
//! local, connected to a Redis 7.4, its targets, the words of a step, and the replies recorded from the test Redis
//! (`test/fixtures/replies/redis-7.4-keys.json`); and the worked example of `key.export-text`
//! (`test/unit/key/example.ts`).

use super::export_text::{ExportedKey, ExportedValue, StreamEntry};
use super::types::bytes_of_hex;
use crate::connection::testing::{context_of, from_json, redis_connection, state_with};
use crate::undo::types::key_name_of;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, ErrorTag, MapTag, RedisReply};
use datardo_shared::feature::{Answers, Context, Outcome, Plan, ReadRequest, ReadStart, Step};
use datardo_shared::js::text_decode;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, TabShows};
use datardo_shared::target::Target;
use serde_json::json;

/// Cache local, writable, keeping its undo history.
pub(crate) fn cache() -> ConnectionView {
    redis_connection(&json!({}))
}

/// Cache local, read-only.
pub(crate) fn cache_read_only() -> ConnectionView {
    redis_connection(&json!({ "readOnly": true }))
}

/// The bytes of a name typed as text.
pub(crate) fn name(text: &str) -> Bytes {
    Bytes::from_text(text)
}

/// The app's state with the connection connected to a Redis of this version, with these tabs open.
pub(crate) fn connected(connection: &ConnectionView, redis_version: &str, tabs: Vec<TabShows>) -> AppState {
    let id = connection.saved.id.as_str();
    let mut state = state_with(std::slice::from_ref(connection), &[(id, "connected")], true);
    state.connections.live = from_json(json!({
        id: {
            "state": "connected",
            "server": { "engine": "redis", "product": "Redis", "version": redis_version, "redisVersion": redis_version },
        },
    }));
    state.tabs.tabs = tabs
        .into_iter()
        .enumerate()
        .map(|(index, shows)| {
            from_json::<Tab>(json!({
                "id": format!("t{}", index + 1),
                "shows": datardo_shared::json::to_json(&shows),
                "lastActive": 0,
                "loaded": true,
            }))
        })
        .collect();
    state
}

/// The target of a key of db0 of Cache local.
pub(crate) fn on_key(key: Bytes) -> Target {
    on_key_of(key, &cache(), 0)
}

/// The target of a key.
pub(crate) fn on_key_of(key: Bytes, connection: &ConnectionView, database: u32) -> Target {
    Target::Key { connection: connection.saved.id.clone(), database, key }
}

/// The target of a database of Cache local.
pub(crate) fn on_database(database: u32) -> Target {
    on_database_of(database, &cache())
}

/// The target of a database.
pub(crate) fn on_database_of(database: u32, connection: &ConnectionView) -> Target {
    Target::RedisDatabase { connection: connection.saved.id.clone(), database }
}

/// A context of a feature of the keys area on a target, Cache local connected.
pub(crate) fn key_context(feature: &str, target: Target) -> Context {
    key_context_in(feature, target, connected(&cache(), "7.4.1", vec![]))
}

/// A context of a feature of the keys area on a target, in a state.
pub(crate) fn key_context_in(feature: &str, target: Target, state: AppState) -> Context {
    context_of(feature, state, target)
}

/// The answers of a feature, from JSON.
pub(crate) fn answers(value: Json) -> Answers {
    value.as_object().cloned().unwrap_or_default()
}

/// The plan of an outcome that runs; a failure that says what it was instead.
#[track_caller]
pub(crate) fn plan_of(outcome: &Outcome) -> Plan {
    match outcome {
        Outcome::Run { plan } => (**plan).clone(),
        other => panic!("Expected a plan, got {}", datardo_shared::json::to_json(other)),
    }
}

/// The words of a command, as text.
pub(crate) fn texts_of(command: &[Bytes]) -> Vec<String> {
    command.iter().map(|word| text_decode(word.as_slice())).collect()
}

/// The words of an engine step, as text.
pub(crate) fn words_of(step: &Step) -> Vec<String> {
    match step {
        Step::Engine(step) => match &step.request {
            EngineRequest::Redis(request) => texts_of(&request.command),
            EngineRequest::Mongodb(_) => vec![],
        },
        _ => vec![],
    }
}

/// The commands of the engine steps of a plan, each as one line of words.
pub(crate) fn commands_of(outcome: &Outcome) -> Vec<String> {
    plan_of(outcome).steps.iter().map(|step| words_of(step).join(" ")).collect()
}

/// The words of a request of a read, as text.
pub(crate) fn request_words(request: &ConnectionRequest) -> String {
    match &request.request {
        EngineRequest::Redis(redis) => texts_of(&redis.command).join(" "),
        EngineRequest::Mongodb(_) => String::new(),
    }
}

/// The words of the requests a read sends to an engine; a failure when it sends none.
#[track_caller]
pub(crate) fn sent(start: &ReadStart) -> Vec<String> {
    match start {
        ReadStart::Request(ReadRequest::Engine { requests, .. }) => requests.iter().map(request_words).collect(),
        other => panic!("Expected an engine read, got {other:?}"),
    }
}

fn decoded(value: &Json) -> RedisReply {
    match value {
        Json::Null => RedisReply::Null,
        Json::Bool(value) => RedisReply::Bool(*value),
        Json::Number(number) => RedisReply::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(_) => RedisReply::Null,
        Json::Array(items) => RedisReply::Array(items.iter().map(decoded).collect()),
        Json::Object(tagged) => {
            if let Some(bytes) = tagged.get("bytes").and_then(Json::as_str) {
                return RedisReply::Bytes(Bytes(datardo_shared::js::base64_decode(bytes).unwrap_or_default()));
            }
            if let Some(error) = tagged.get("error").and_then(Json::as_str) {
                return RedisReply::Error { kind: ErrorTag::Error, message: error.to_owned() };
            }
            if let Some(number) = tagged.get("number").and_then(Json::as_str) {
                return RedisReply::Number(datardo_shared::js::string_to_number(number));
            }
            let entries = tagged
                .get("map")
                .and_then(Json::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| {
                            let pair = entry.as_array().cloned().unwrap_or_default();
                            (decoded(pair.first().unwrap_or(&Json::Null)), decoded(pair.get(1).unwrap_or(&Json::Null)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            RedisReply::Map { kind: MapTag::Map, entries }
        }
    }
}

/// The replies recorded for one exchange of `redis-7.4-keys.json`, as the engine gives them.
#[track_caller]
pub(crate) fn recorded_replies(exchange: &str) -> Vec<RedisReply> {
    let recorded: Json =
        serde_json::from_str(include_str!("../../../../test/fixtures/replies/redis-7.4-keys.json")).unwrap();
    let replies = recorded.get(exchange).and_then(Json::as_array).unwrap_or_else(|| panic!("No exchange {exchange}."));
    replies.iter().map(decoded).collect()
}

/// The names the undo history keeps, from the hexadecimal of their bytes (`undo.record`).
pub(crate) fn undo_names(hexes: &[String]) -> Vec<String> {
    hexes.iter().map(|hex| key_name_of(bytes_of_hex(hex).unwrap_or_default().as_slice())).collect()
}

/// The keys of the worked example of the card `key.export-text`.
pub(crate) fn example_keys() -> Vec<ExportedKey> {
    vec![
        ExportedKey {
            name: name("session:1"),
            value: ExportedValue::String { bytes: name("{\"user\":7}") },
            expires_at: Some(1_798_761_600_000.0),
        },
        ExportedKey {
            name: name("user:7"),
            value: ExportedValue::Hash {
                pairs: vec![(name("name"), name("Ada Lovelace")), (name("visits"), name("12"))],
            },
            expires_at: None,
        },
        ExportedKey {
            name: name("queue:mail"),
            value: ExportedValue::List { elements: vec![name("a"), name("c d"), Bytes(vec![0, 0xff])] },
            expires_at: None,
        },
        ExportedKey {
            name: name("board"),
            value: ExportedValue::Zset {
                members: vec![(name("ada"), "1.5".to_owned()), (name("bob"), "3".to_owned())],
            },
            expires_at: None,
        },
        ExportedKey {
            name: name("events"),
            value: ExportedValue::Stream {
                entries: vec![StreamEntry {
                    id: "1700000000000-0".to_owned(),
                    fields: vec![(name("type"), name("signup")), (name("user"), name("7"))],
                }],
            },
            expires_at: None,
        },
    ]
}

/// The file of the worked example.
pub(crate) const EXAMPLE_FILE: &str = concat!(
    "SET session:1 \"{\\\"user\\\":7}\"\n",
    "PEXPIREAT session:1 1798761600000\n",
    "HSET user:7 name \"Ada Lovelace\" visits 12\n",
    "RPUSH queue:mail a \"c d\" \"\\x00\\xff\"\n",
    "ZADD board 1.5 ada 3 bob\n",
    "XADD events 1700000000000-0 type signup user 7",
);
