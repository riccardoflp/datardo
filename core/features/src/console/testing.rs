//! What the unit tests of the console area build their inputs from (`test/unit/console/context.ts` and the helpers of
//! `test/unit/connection/context.ts` it uses): the connections Cache local (allows writes) and Cache production
//! (read-only), a console's state, the app's state with consoles, and commands from words.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::types::{CommandArguments, ConsoleSession, ConsoleState, Protocol, Reply};
use datardo_shared::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use datardo_shared::engine_request::{ErrorTag, MapTag, RedisReply};
use datardo_shared::feature::{Context, Decided, Outcome, Plan, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::connections::LiveConnection;
use datardo_shared::state::consoles::ConsoleStatus;
use datardo_shared::state::record::Record;
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// A saved Redis connection named Cache local, changed by `overrides` (fields of the JSON of a `ConnectionView`).
pub(crate) fn redis_connection(overrides: Json) -> ConnectionView {
    let mut view = json!({
        "id": "c-cache",
        "name": "Cache local",
        "engine": "redis",
        "hosts": "cache:6379",
        "readOnly": false,
        "keepsUndo": true,
        "address": "redis://cache",
        "secrets": { "connectionString": true, "password": false, "secretOptions": [], "keyPassword": false,
                     "sshPassword": false, "passphrase": false },
    });
    if let (Some(view), Some(overrides)) = (view.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            view.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(view).expect("a connection view")
}

/// A saved MongoDB connection named Local, with its password saved, changed by `overrides`.
pub(crate) fn mongo_connection(overrides: Json) -> ConnectionView {
    let mut view = json!({
        "id": "c-local",
        "name": "Local",
        "engine": "mongodb",
        "hosts": "db1:27017",
        "readOnly": false,
        "keepsUndo": true,
        "address": "mongodb://ada@db1:27017/app",
        "secrets": { "connectionString": true, "password": true, "secretOptions": [], "keyPassword": false,
                     "sshPassword": false, "passphrase": false },
    });
    if let (Some(view), Some(overrides)) = (view.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            view.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(view).expect("a connection view")
}

/// Cache local, which allows writes, on db0.
pub(crate) fn cache_local() -> ConnectionView {
    redis_connection(json!({}))
}

/// Cache production, which is read-only.
pub(crate) fn cache_production() -> ConnectionView {
    redis_connection(json!({ "id": "c-production", "name": "Cache production", "readOnly": true }))
}

/// The arguments of a command, from words of text.
pub(crate) fn words(parts: &[&str]) -> CommandArguments {
    parts.iter().map(|part| Bytes::from_text(part)).collect()
}

/// The bytes of a list of byte values.
pub(crate) fn bytes(values: &[u8]) -> Bytes {
    Bytes(values.to_vec())
}

/// A session on db0, RESP3, with no transaction.
pub(crate) fn session() -> ConsoleSession {
    ConsoleSession { database: 0, transaction: None, watching: false, protocol: Protocol::Resp3 }
}

/// The console of a connection, ready, on db0.
pub(crate) fn console_on(connection: &ConnectionView) -> ConsoleState {
    ConsoleState {
        connection: connection.saved.id.clone(),
        status: ConsoleStatus::Ready,
        running: None,
        session: session(),
        opened: 1,
        entries: vec![],
        history: vec![],
        last_reply_ms: None,
    }
}

/// The app's state with these connections, each in the state given (not connected otherwise).
pub(crate) fn state_with(saved: Vec<ConnectionView>, states: &[(&str, ConnectionStateName)]) -> AppState {
    let mut state = initial_state();
    state.connections.loaded = true;
    state.connections.keychain = true;
    state.connections.saved = saved;
    state.connections.live = states
        .iter()
        .map(|(id, each)| (*id, LiveConnection { state: *each, reason: None, server: None, latency_ms: None }))
        .collect();
    state
}

/// The app's state with Cache local and Cache production connected to Redis `version`, and these consoles.
pub(crate) fn console_state(consoles: Vec<ConsoleState>, version: &str) -> AppState {
    let mut state = state_with(vec![cache_local(), cache_production()], &[]);
    let server: ServerInfo = serde_json::from_value(
        json!({ "engine": "redis", "product": "Redis", "version": version, "redisVersion": version }),
    )
    .expect("a server");
    let live = |_: ()| LiveConnection {
        state: ConnectionStateName::Connected,
        reason: None,
        server: Some(server.clone()),
        latency_ms: None,
    };
    state.connections.live = Record::new().with("c-cache", live(())).with("c-production", live(()));
    state.consoles = consoles.into_iter().map(|each| (each.connection.0.clone(), each)).collect();
    state
}

/// A context of a console feature started on a connection.
pub(crate) fn console_context(feature: &str, state: AppState, connection: &ConnectionView) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: 1_763_400_000_000.0,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Connection { connection: connection.saved.id.clone() },
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

fn from_json(value: &Json) -> RedisReply {
    match value {
        Json::Null => RedisReply::Null,
        Json::Bool(value) => RedisReply::Bool(*value),
        Json::Number(number) => RedisReply::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => RedisReply::Bytes(Bytes::from_text(text)),
        Json::Array(items) => RedisReply::Array(items.iter().map(from_json).collect()),
        Json::Object(fields) => {
            if let Some(hex) = fields.get("$hex").and_then(Json::as_str) {
                let bytes = (0..hex.len() / 2)
                    .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).expect("hex"))
                    .collect::<Vec<u8>>();
                return RedisReply::Bytes(Bytes(bytes));
            }
            if let Some(message) = fields.get("$error") {
                let message = message.as_str().map_or_else(|| message.to_string(), str::to_owned);
                return RedisReply::Error { kind: ErrorTag::Error, message };
            }
            let entries = fields.get("$map").and_then(Json::as_array).expect("a map");
            RedisReply::Map {
                kind: MapTag::Map,
                entries: entries
                    .iter()
                    .map(|entry| {
                        let pair = entry.as_array().expect("a pair");
                        (from_json(&pair[0]), from_json(&pair[1]))
                    })
                    .collect(),
            }
        }
    }
}

/// A reply recorded from the test Redis (`test/integration/console/record-replies.test.ts`), as the engine gives it:
/// the whole file, or its part named `part`.
pub(crate) fn recorded_reply(file: &str, part: Option<&str>) -> RedisReply {
    let json: Json = serde_json::from_str(file).expect("a recorded reply");
    from_json(part.map_or(&json, |part| &json[part]))
}

/// A bulk string reply of text.
pub(crate) fn bulk(text: &str) -> Reply {
    Reply::Bulk { bytes: Bytes::from_text(text) }
}

/// A simple string reply.
pub(crate) fn simple(text: &str) -> Reply {
    Reply::Simple { text: text.to_owned() }
}

/// The plan of an outcome that runs one.
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}
