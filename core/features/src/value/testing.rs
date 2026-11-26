//! What the unit tests of the value area build their contexts from (`test/unit/value/context.ts` and
//! `test/unit/value/replies.ts`): the Redis connection Cache local, a key on it, the server's version, the answers of
//! the reads a write asks for, and the replies recorded from Redis 7.4.

use super::check;
use datardo_shared::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use datardo_shared::engine_request::{EngineRequest, ErrorTag, MapTag, RedisReply};
use datardo_shared::feature::{
    Answers, Context, Danger, Outcome, Plan, Platform, ReadRequest, ReadStart, Reply, StartedBy, Step,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::{base64_decode, string_to_number};
use datardo_shared::json::{Bytes, Json, bytes_json};
use datardo_shared::state::connections::LiveConnection;
use datardo_shared::state::initial_state;
use datardo_shared::state::record::Record;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// The identifier of Cache local.
pub(crate) const CACHE_ID: &str = "c-cache";

/// The saved Redis connection Cache local.
pub(crate) fn cache_connection(read_only: bool) -> ConnectionView {
    serde_json::from_value(json!({
        "id": CACHE_ID,
        "name": "Cache local",
        "engine": "redis",
        "hosts": "cache:6379",
        "readOnly": read_only,
        "keepsUndo": true,
        "address": "redis://cache",
        "secrets": { "connectionString": true, "password": false, "secretOptions": [], "keyPassword": false,
                     "sshPassword": false, "passphrase": false },
    }))
    .expect("a connection view")
}

/// The UTF-8 bytes of a text.
pub(crate) fn utf8(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// The bytes written as pairs of hexadecimal digits: `00 ff`.
pub(crate) fn bytes(pairs: &str) -> Vec<u8> {
    pairs.split_whitespace().map(|pair| u8::from_str_radix(pair, 16).expect("a pair")).collect()
}

/// Bytes as JSON, as the window sends them (a `Uint8Array`).
pub(crate) fn raw(bytes: &[u8]) -> Json {
    bytes_json(bytes)
}

/// A text's bytes as JSON, as the window sends them.
pub(crate) fn raw_text(text: &str) -> Json {
    bytes_json(text.as_bytes())
}

/// A text's bytes as `{ hex }`.
pub(crate) fn hex(text: &str) -> Json {
    json!({ "hex": super::types::hex_of(text.as_bytes()) })
}

/// What a context is built with: the key, whether the connection is read-only, the server's version.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeyContext {
    /// The key; `user:7` by default.
    pub key: Option<Vec<u8>>,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The server's version; `7.4.1` by default.
    pub version: Option<String>,
}

/// A context of the feature on a key of Cache local, connected to a Redis of the version given (7.4 by default).
pub(crate) fn key_context_with(feature: &str, options: &KeyContext) -> Context {
    let key = options.key.clone().unwrap_or_else(|| utf8("user:7"));
    let version = options.version.clone().unwrap_or_else(|| "7.4.1".to_owned());
    let server: ServerInfo = serde_json::from_value(
        json!({ "engine": "redis", "product": "Redis", "version": version, "redisVersion": version }),
    )
    .expect("a server");
    let mut state = initial_state();
    state.connections.loaded = true;
    state.connections.saved = vec![cache_connection(options.read_only)];
    state.connections.live = Record::new().with(
        CACHE_ID,
        LiveConnection { state: ConnectionStateName::Connected, reason: None, server: Some(server), latency_ms: None },
    );
    Context {
        feature: FeatureId::from(feature),
        now: 1_763_400_000_000.0,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Key { connection: CACHE_ID.into(), database: 0, key: Bytes(key) },
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of the feature on `user:7` of Cache local, connected to Redis 7.4.1.
pub(crate) fn key_context(feature: &str) -> Context {
    key_context_with(feature, &KeyContext::default())
}

/// What is typed in an editor or a form: `{ text, format }`.
pub(crate) fn typed(text: &str, format: &str) -> Json {
    json!({ "text": text, "format": format })
}

/// What is typed as **Text**.
pub(crate) fn typed_text(text: &str) -> Json {
    typed(text, "text")
}

/// Answers from a JSON object.
pub(crate) fn answers(value: Json) -> Answers {
    match value {
        Json::Object(fields) => fields,
        _ => Answers::new(),
    }
}

/// The answers of a write once its reads are there: the key's type, then the replies of what it compares.
pub(crate) fn read_answers(type_: &str, current: Option<Vec<Json>>) -> Answers {
    match current {
        None => answers(json!({ "check": { "type": type_ } })),
        Some(current) => answers(json!({ "check": { "type": type_ }, "current": { "replies": current } })),
    }
}

/// The answers with more fields.
pub(crate) fn with(mut answers: Answers, more: Json) -> Answers {
    if let Json::Object(more) = more {
        for (key, value) in more {
            answers.insert(key, value);
        }
    }
    answers
}

/// The plan of an outcome, or a failure that says what the outcome was.
pub(crate) fn plan_of(outcome: &Outcome) -> &Plan {
    match outcome {
        Outcome::Run { plan } => plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// The question of a plan's confirmation: the first line of its text; none for a plan that is not confirmed.
pub(crate) fn question_of(plan: &Plan) -> Option<String> {
    match &plan.danger {
        Danger::None => None,
        Danger::Confirm { text, .. } | Danger::Destructive { text, .. } => {
            Some(text.split('\n').next().unwrap_or_default().to_owned())
        }
    }
}

/// What a plan's confirmation says under its question; empty when nothing.
pub(crate) fn detail_of(plan: &Plan) -> Option<String> {
    match &plan.danger {
        Danger::None => None,
        Danger::Confirm { text, .. } | Danger::Destructive { text, .. } => {
            Some(text.split('\n').skip(1).collect::<Vec<_>>().join("\n"))
        }
    }
}

/// The texts of the steps of a plan, as the confirmation and the Log show them.
pub(crate) fn step_texts(outcome: &Outcome) -> Vec<String> {
    plan_of(outcome).steps.iter().map(|step| step.text().to_owned()).collect()
}

/// The words of each step of a plan, as the engine is sent them.
pub(crate) fn sent_commands(outcome: &Outcome) -> Vec<Vec<Vec<u8>>> {
    plan_of(outcome)
        .steps
        .iter()
        .map(|step| match step {
            Step::Engine(step) => match &step.request {
                EngineRequest::Redis(request) => request.command.iter().map(|word| word.0.clone()).collect(),
                EngineRequest::Mongodb(_) => vec![],
            },
            _ => vec![],
        })
        .collect()
}

/// The words of each step, as UTF-8 text.
pub(crate) fn sent_texts(outcome: &Outcome) -> Vec<Vec<String>> {
    sent_commands(outcome)
        .iter()
        .map(|words| words.iter().map(|word| String::from_utf8_lossy(word).into_owned()).collect())
        .collect()
}

/// The commands a Read sends, each as its words in UTF-8 joined by spaces: `HSCAN user:7 0 COUNT 200`.
pub(crate) fn read_commands(read: &ReadStart) -> Vec<String> {
    let ReadStart::Request(ReadRequest::Engine { requests, .. }) = read else {
        panic!("Expected a read of the engine, got {read:?}");
    };
    requests
        .iter()
        .map(|each| match &each.request {
            EngineRequest::Redis(request) => request
                .command
                .iter()
                .map(|word| String::from_utf8_lossy(&word.0).into_owned())
                .collect::<Vec<_>>()
                .join(" "),
            EngineRequest::Mongodb(_) => String::new(),
        })
        .collect()
}

/// The commands `value.check` sends for the read an outcome asks for, as [`read_commands`] writes them.
pub(crate) fn needed_commands(outcome: &Outcome, context: &Context) -> Vec<String> {
    let Outcome::Read { need } = outcome else {
        panic!("Expected a read of value.check, got {outcome:?}");
    };
    assert_eq!(need.read, "value.check");
    read_commands(&check::request(context, &need.args).expect("a request"))
}

/// The code and message of a refusal, or the kind of the outcome instead.
pub(crate) fn refusal_of(outcome: &Outcome) -> Json {
    match outcome {
        Outcome::Refuse { code, message } => json!({ "code": code.as_str(), "message": message }),
        Outcome::Ask { .. } => json!("ask"),
        Outcome::Read { .. } => json!("read"),
        Outcome::Run { .. } => json!("run"),
    }
}

/// The code and message of the refusal a Read's `request` returns instead of a request.
pub(crate) fn read_refusal(read: &ReadStart) -> Json {
    match read {
        ReadStart::Outcome(outcome) => refusal_of(outcome),
        ReadStart::Request(_) => json!("request"),
    }
}

/// The read an outcome asks for: its key, its Read and its arguments, or the kind of the outcome instead.
pub(crate) fn need_of(outcome: &Outcome) -> Json {
    match outcome {
        Outcome::Read { need } => json!({ "key": need.key, "read": need.read.as_str(), "args": need.args }),
        Outcome::Refuse { .. } => json!("refuse"),
        Outcome::Ask { .. } => json!("ask"),
        Outcome::Run { .. } => json!("run"),
    }
}

fn decoded(value: &Json) -> RedisReply {
    match value {
        Json::Array(items) => RedisReply::Array(items.iter().map(decoded).collect()),
        Json::Null => RedisReply::Null,
        Json::Bool(value) => RedisReply::Bool(*value),
        Json::Number(number) => RedisReply::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => RedisReply::Bytes(Bytes::from_text(text)),
        Json::Object(fields) => {
            if let Some(text) = fields.get("bytes").and_then(Json::as_str) {
                return RedisReply::Bytes(Bytes(base64_decode(text).expect("base64")));
            }
            if let Some(text) = fields.get("double").and_then(Json::as_str) {
                return RedisReply::Number(string_to_number(text));
            }
            if let Some(Json::Array(entries)) = fields.get("map") {
                return RedisReply::Map {
                    kind: MapTag::Map,
                    entries: entries
                        .iter()
                        .map(|entry| {
                            let pair = entry.as_array().expect("a pair");
                            (decoded(&pair[0]), decoded(&pair[1]))
                        })
                        .collect(),
                };
            }
            let message =
                fields.get("error").map(|error| error.as_str().map_or_else(|| error.to_string(), str::to_owned));
            RedisReply::Error { kind: ErrorTag::Error, message: message.unwrap_or_default() }
        }
    }
}

/// A read recorded from Redis 7.4 (`test/fixtures/replies/redis-7.4-values.json`): the arguments it was sent with
/// and its replies.
pub(crate) fn recorded_read(name: &str) -> (Json, Vec<Reply>) {
    let recorded: Json =
        serde_json::from_str(include_str!("../../../../test/fixtures/replies/redis-7.4-values.json")).expect("JSON");
    let read = recorded.get(name).unwrap_or_else(|| panic!("No recorded read named {name}."));
    let replies =
        read["replies"].as_array().expect("replies").iter().map(|reply| Reply::Redis(decoded(reply))).collect();
    (read["args"].clone(), replies)
}

/// The replies of a recorded read as JSON, as `value.check` keeps them in the answers.
pub(crate) fn recorded_json(name: &str) -> Vec<Json> {
    recorded_read(name).1.iter().map(Reply::to_json).collect()
}
