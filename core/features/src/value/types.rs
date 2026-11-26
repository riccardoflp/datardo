//! Ported from `src/features/value/types.ts`
//! What the cards of the value area share: the types of values, the key a feature was started on, bytes read as UTF-8,
//! the requests and steps of a key, the replies of Redis read as bytes and numbers, and what the undo history keeps.
//! Bytes are never assumed to be text (R5.5).
//!
//! The TypeScript held answers and replies as JavaScript values, bytes as `Uint8Array`. Here answers are JSON, bytes in
//! them in their tagged form (`datardo_shared::json::bytes_json`) or as `{ hex }`, and replies are [`RedisReply`]s.

use super::quote::{QuoteWhere, quoted};
use crate::connection::server_info::is_version_at_least;
use crate::undo::types::{Keeps, keeps_json, key_name_of};
use datardo_shared::connection::{ConnectionView, ServerInfo};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, RedisRequest};
use datardo_shared::feature::{After, Answers, Context, Decided, EngineStep, Failure, ReadRequest, Undo};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, string_to_number, text_decode};
use datardo_shared::json::{BYTES_TAG, Bytes, Json, JsonObject, json_bytes};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub use datardo_shared::utf8::{ByteUnit, byte_units, character_length};

/// The six types whose values Datardo shows; `zset` is a sorted set.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ValueType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
}

impl ValueType {
    /// The type as `TYPE` answers it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Hash => "hash",
            Self::List => "list",
            Self::Set => "set",
            Self::Zset => "zset",
            Self::Stream => "stream",
        }
    }
}

/// The six types, in the order the cards list them.
pub const VALUE_TYPES: [ValueType; 6] =
    [ValueType::String, ValueType::Hash, ValueType::List, ValueType::Set, ValueType::Zset, ValueType::Stream];

/// The type `TYPE` answered, when it is one of the six types (not `none`, not a module's type).
#[must_use]
pub fn value_type_of(type_: &str) -> Option<ValueType> {
    VALUE_TYPES.into_iter().find(|each| each.as_str() == type_)
}

/// Whether `TYPE` answered one of the six types (not `none`, not a module's type).
#[must_use]
pub fn is_value_type(type_: &str) -> bool {
    value_type_of(type_).is_some()
}

/// A page is 200 items (Datardo's choice).
pub const PAGE_SIZE: usize = 200;

/// The compact form shows the first 20 items (Datardo's choice).
pub const COMPACT_ITEMS: usize = 20;

/// How long the server has to answer each command of this area, in ms (R9.2; Datardo's choice).
pub const TIME_LIMIT_MS: u64 = 10_000;

/// A command writes at most 500 names, members or IDs (Datardo's choice).
pub const NAMES_PER_COMMAND: usize = 500;

/// The key a feature of this area was started on: its connection, its database and its name as bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyAt {
    /// The connection.
    pub connection: ConnectionId,
    /// The number of the database.
    pub database: u32,
    /// The key's name.
    pub key: Vec<u8>,
}

/// The key of a target, when the target is a key.
#[must_use]
pub fn key_at(target: &Target) -> Option<KeyAt> {
    match target {
        Target::Key { connection, database, key } => {
            Some(KeyAt { connection: connection.clone(), database: *database, key: key.0.clone() })
        }
        _ => None,
    }
}

/// The key a feature was started on; a feature of this area is only ever started on a key.
///
/// # Errors
/// When the feature was not started on a key.
pub fn key_of(context: &Context) -> Decided<KeyAt> {
    key_at(&context.target).ok_or_else(|| Failure::new(format!("{} is started on a key.", context.feature)))
}

/// A word of a command: text sent as UTF-8, or bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Word {
    /// Text, sent as UTF-8.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
}

impl Word {
    /// The bytes sent.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Text(text) => utf8(text),
            Self::Bytes(bytes) => bytes.clone(),
        }
    }
}

impl From<&str> for Word {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Word {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&[u8]> for Word {
    fn from(bytes: &[u8]) -> Self {
        Self::Bytes(bytes.to_vec())
    }
}

impl From<Vec<u8>> for Word {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

impl From<&Vec<u8>> for Word {
    fn from(bytes: &Vec<u8>) -> Self {
        Self::Bytes(bytes.clone())
    }
}

/// A word of text.
#[must_use]
pub fn text_word(text: &str) -> Word {
    Word::Text(text.to_owned())
}

/// A word of bytes.
#[must_use]
pub fn bytes_word(bytes: &[u8]) -> Word {
    Word::Bytes(bytes.to_vec())
}

/// A command to the key's database, with the area's time limit.
#[must_use]
pub fn key_command(at: &KeyAt, words: &[Word]) -> RedisRequest {
    RedisRequest {
        database: at.database,
        command: words.iter().map(|word| Bytes(word.bytes())).collect(),
        time_limit_ms: Some(TIME_LIMIT_MS),
    }
}

/// The commands of a Read, in the order its `parse` reads the replies.
#[must_use]
pub fn engine_read(at: &KeyAt, commands: &[Vec<Word>]) -> ReadRequest {
    let requests = commands
        .iter()
        .map(|words| ConnectionRequest {
            connection: at.connection.clone(),
            request: EngineRequest::Redis(key_command(at, words)),
        })
        .collect();
    ReadRequest::Engine { requests, failed_requests: None }
}

/// The text of a command as a step shows it: each word by `value.quote`.
#[must_use]
pub fn command_text(words: &[Word]) -> String {
    words.iter().map(|word| quoted(&word.bytes(), QuoteWhere::Step)).collect::<Vec<_>>().join(" ")
}

/// A step that writes to the key's database.
#[must_use]
pub fn write_step(at: &KeyAt, words: &[Word]) -> EngineStep {
    EngineStep {
        text: command_text(words),
        on_failure: None,
        group: None,
        connection: at.connection.clone(),
        request: EngineRequest::Redis(key_command(at, words)),
        writes: true,
        fed: None,
    }
}

/// Text as UTF-8 bytes.
#[must_use]
pub fn utf8(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// Whether two values have the same bytes.
#[must_use]
pub fn is_same_bytes(one: &[u8], other: &[u8]) -> bool {
    one == other
}

/// Whether the bytes are strictly valid UTF-8.
#[must_use]
pub fn is_utf8(bytes: &[u8]) -> bool {
    byte_units(bytes).iter().all(|unit| matches!(unit, ByteUnit::Character { .. }))
}

/// A control character other than tab, line feed and carriage return: it reads as text and is not.
#[must_use]
pub fn is_control(code_point: u32) -> bool {
    (code_point <= 0x1f && code_point != 0x09 && code_point != 0x0a && code_point != 0x0d)
        || (0x7f..=0x9f).contains(&code_point)
}

/// The character of a code point that `byte_units` read (always a scalar value).
pub(crate) fn character_of(code_point: u32) -> char {
    char::from_u32(code_point).unwrap_or('\u{fffd}')
}

/// UTF-8 as text; a byte that starts no character is `�`.
#[must_use]
pub fn utf8_text(bytes: &[u8]) -> String {
    byte_units(bytes)
        .iter()
        .map(|unit| match unit {
            ByteUnit::Byte { .. } => '\u{fffd}',
            ByteUnit::Character { code_point, .. } => character_of(*code_point),
        })
        .collect()
}

/// The bytes without the start of a character that the end of a part cuts (at most 3 bytes).
#[must_use]
pub fn without_cut_character(bytes: &[u8]) -> &[u8] {
    for back in 1..=bytes.len().min(3) {
        let byte = bytes.get(bytes.len() - back).copied().unwrap_or(0);
        if byte & 0xc0 != 0x80 {
            let wanted = if byte >= 0xf0 {
                4
            } else if byte >= 0xe0 {
                3
            } else if byte >= 0xc0 {
                2
            } else {
                1
            };
            return if wanted > back { bytes.get(..bytes.len() - back).unwrap_or_default() } else { bytes };
        }
    }
    bytes
}

fn hex_escape(byte: u8) -> String {
    format!("\\x{byte:02x}")
}

/// A name in a message: its text when it is UTF-8 without control characters, each other byte as `\xNN`.
#[must_use]
pub fn name_text(bytes: &[u8]) -> String {
    byte_units(bytes)
        .iter()
        .map(|unit| match unit {
            ByteUnit::Byte { byte, .. } => hex_escape(*byte),
            ByteUnit::Character { code_point, start, length } if is_control(*code_point) => {
                bytes.get(*start..*start + *length).unwrap_or_default().iter().map(|byte| hex_escape(*byte)).collect()
            }
            ByteUnit::Character { code_point, .. } => character_of(*code_point).to_string(),
        })
        .collect()
}

/// Bytes as hexadecimal digits, the form bytes take inside JSON (`TabShows.keyHex`).
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Bytes written as hexadecimal digits inside JSON: `{ hex: '00ff' }`.
#[must_use]
pub fn bytes_json(bytes: &[u8]) -> Json {
    serde_json::json!({ "hex": hex_of(bytes) })
}

/// Whether a JSON value is bytes in their tagged form (what a `Uint8Array` was in the TypeScript).
#[must_use]
pub fn is_bytes(value: &Json) -> bool {
    value.as_object().is_some_and(|object| object.len() == 1 && object.contains_key(BYTES_TAG))
}

/// Bytes from an answer or an argument: bytes as they are (tagged), or `{ hex }`; none for anything else.
#[must_use]
pub fn bytes_of(value: Option<&Json>) -> Option<Vec<u8>> {
    let value = value?;
    if is_bytes(value) {
        return json_bytes(value);
    }
    let hex = fields_of(Some(value)).get("hex")?.as_str()?;
    if hex.len() % 2 != 0 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len() / 2).map(|index| u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()).collect()
}

static NO_FIELDS: LazyLock<JsonObject> = LazyLock::new(JsonObject::new);

/// The fields of an object given as an answer or an argument; none for anything else (bytes included).
#[must_use]
pub fn fields_of(value: Option<&Json>) -> &JsonObject {
    match value {
        Some(Json::Object(fields)) if !is_bytes(value.unwrap_or(&Json::Null)) => fields,
        _ => &NO_FIELDS,
    }
}

/// A text of an answer or an argument, or `otherwise`.
#[must_use]
pub fn text_of(value: Option<&Json>, otherwise: &str) -> String {
    value.and_then(Json::as_str).unwrap_or(otherwise).to_owned()
}

/// The bytes of a reply: a bulk string, or a number written as Redis writes it.
#[must_use]
pub fn reply_bytes(reply: Option<&RedisReply>) -> Option<Vec<u8>> {
    match reply? {
        RedisReply::Bytes(bytes) => Some(bytes.0.clone()),
        RedisReply::Number(number) => Some(utf8(&js_number_text(*number))),
        _ => None,
    }
}

/// The text of a reply that is text (a status, a cursor, a type, an ID).
#[must_use]
pub fn reply_text(reply: Option<&RedisReply>) -> Option<String> {
    match reply? {
        RedisReply::Bytes(bytes) => Some(text_decode(bytes.as_slice())),
        RedisReply::Number(number) => Some(js_number_text(*number)),
        _ => None,
    }
}

/// The number of a reply: an integer, or a number written as text (RESP2).
#[must_use]
pub fn reply_number(reply: Option<&RedisReply>) -> Option<f64> {
    let value = match reply {
        Some(RedisReply::Number(number)) => *number,
        _ => reply_text(reply).map_or(f64::NAN, |text| string_to_number(&text)),
    };
    if value.is_nan() { None } else { Some(value) }
}

/// The items of a reply that is an array; none for anything else.
#[must_use]
pub fn reply_items(reply: Option<&RedisReply>) -> &[RedisReply] {
    match reply {
        Some(RedisReply::Array(items)) => items,
        _ => &[],
    }
}

/// The replies a Read's `parse` is given, as Redis replies: a reply of another engine, or a failed request, is
/// `null` (none is sent to this area), an error its message.
#[must_use]
pub fn redis_replies(replies: &[datardo_shared::feature::Reply]) -> Vec<RedisReply> {
    use datardo_shared::engine_request::ErrorTag;
    use datardo_shared::feature::Reply;
    replies
        .iter()
        .map(|reply| match reply {
            Reply::Redis(reply) => reply.clone(),
            Reply::Failed { message, .. } => RedisReply::Error { kind: ErrorTag::Error, message: message.clone() },
            Reply::Mongo(_) | Reply::App(_) => RedisReply::Null,
        })
        .collect()
}

/// A reply kept in the answers (by `value.check`), back as a Redis reply; `null` for anything else.
#[must_use]
pub fn reply_of_json(value: &Json) -> RedisReply {
    serde_json::from_value(value.clone()).unwrap_or(RedisReply::Null)
}

/// The saved connection of a key, and what the server is.
#[must_use]
pub fn connection_of_key<'a>(context: &'a Context, at: &KeyAt) -> Option<&'a ConnectionView> {
    saved_connection(&context.state.connections, &at.connection)
}

/// Whether the server of the key is at least this version; true while the version is not known.
#[must_use]
pub fn server_is_at_least(context: &Context, at: &KeyAt, least: &[f64]) -> bool {
    let server = context.state.connections.live.get(at.connection.as_str()).and_then(|live| live.server.as_ref());
    match server {
        Some(ServerInfo::Redis(server)) => {
            server.redis_version.is_empty() || is_version_at_least(&server.redis_version, least)
        }
        _ => true,
    }
}

/// The Redis version that has `HPTTL` and `HPEXPIRE`: an expiry for each field of a hash.
pub const FIELD_EXPIRY_VERSION: [f64; 2] = [7.0, 4.0];

/// What is typed in **Filter fields** or **Filter members** as a pattern, as `key.pattern` makes one: empty is no
/// filter; a text with `*`, `?`, `[` or `\` is a pattern as typed; any other text is found anywhere, `*<text>*`.
#[must_use]
pub fn filter_pattern(typed: &str) -> Option<String> {
    if typed.is_empty() {
        return None;
    }
    Some(if typed.contains(['*', '?', '[', '\\']) { typed.to_owned() } else { format!("*{typed}*") })
}

/// What the undo history keeps before a write of this area: the whole key, by `DUMP` and `PTTL` (`undo.record`; D58),
/// as the writes of keys keep theirs (`keysKept`). The operation is named by the plan's title.
#[must_use]
pub fn key_kept(at: &KeyAt) -> Undo {
    Undo::Keeps { keeps: keeps_json(&Keeps::Keys { database: at.database, keys: vec![key_name_of(&at.key)] }) }
}

/// The answers of a feature with the arguments it was started with (`Intent.args`): a control of the window gives
/// what was typed, the bytes loaded and the items selected as arguments, which the runner keeps under `answers.args`.
/// What the reads learned (`check`, `current`) is never taken from the arguments.
#[must_use]
pub fn with_args(answers: &Answers) -> Answers {
    let mut given: Answers = fields_of(answers.get("args"))
        .iter()
        .filter(|(key, _)| *key != "check" && *key != "current")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    for (key, value) in answers {
        given.insert(key.clone(), value.clone());
    }
    given
}

/// What follows every write of this area: the view reads the count and the page again.
#[must_use]
pub fn read_again(at: &KeyAt) -> After {
    After::Refresh { connection: Some(at.connection.clone()) }
}

/// The words split into commands of at most 500 items each, after the words every command starts with.
#[must_use]
pub fn in_commands(start: &[Word], items: &[Word]) -> Vec<Vec<Word>> {
    items.chunks(NAMES_PER_COMMAND).map(|chunk| start.iter().chain(chunk).cloned().collect()).collect()
}
