//! Ported from `src/features/key/types.ts`
//! What the cards of the keys area share (key.md, the lines every card shares): names as bytes and their text, the
//! types of keys, where the keys are (a connection and a database), the steps of a write, and what the undo history
//! keeps of keys.

use super::text;
use crate::runner::step_text::{StepToWrite, step_text};
use crate::settings::read::setting;
use crate::undo::types::{Keeps, fields_of_opt, keeps_json, key_name_of};
use crate::value::quote::{QuoteWhere, quoted as value_quoted};
use datardo_shared::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command_bytes};
use datardo_shared::feature::{
    After, Answers, Context, Decided, EngineStep, Failure, Level, NotificationAction, ReadRequest, Reply, Undo,
};
use datardo_shared::ids::{ConnectionId, FeatureId, RefusalCode};
use datardo_shared::js::text_decode;
use datardo_shared::json::{Bytes, Json, JsonObject};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::target::Target;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::json;
use std::collections::HashSet;

/// A key's name: its bytes, never assumed to be UTF-8 (glossary, "key": `KeyRef`).
pub type KeyName = Bytes;

/// A type of value Datardo shows, as `TYPE` answers it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum KnownType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
}

impl KnownType {
    /// The six types of values Datardo shows, in the order the forms list them.
    pub const ALL: [Self; 6] = [Self::String, Self::Hash, Self::List, Self::Set, Self::Zset, Self::Stream];

    /// The type as `TYPE` answers it: `string`, `zset`.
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

    /// The known type of a type as `TYPE` answers it; none for `none` or a module's type.
    #[must_use]
    pub fn of(type_: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.as_str() == type_)
    }
}

/// The six types of values Datardo shows, as `TYPE` answers them.
pub const KNOWN_TYPES: [&str; 6] = ["string", "hash", "list", "set", "zset", "stream"];

/// The type of a key as `TYPE` answers it: one of the six, or the name a module gives (`ReJSON-RL`).
pub type KeyType = String;

/// The type filter of a keys tab: **All types**, or one of the six. In JSON, `all` or the type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TypeFilter {
    /// **All types**.
    All,
    /// One of the six.
    Of(KnownType),
}

impl TypeFilter {
    /// The filter as the controls send it: `all`, `hash`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Of(known) => known.as_str(),
        }
    }
}

impl Serialize for TypeFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TypeFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        Ok(type_filter_of(Some(&value)))
    }
}

/// Whether a type is one of the six Datardo shows.
#[must_use]
pub fn is_known_type(type_: &str) -> bool {
    KnownType::of(type_).is_some()
}

/// The label of a known type: **Hash**, **Sorted set**.
#[must_use]
pub const fn known_label(type_: KnownType) -> &'static str {
    match type_ {
        KnownType::String => text::types::STRING,
        KnownType::Hash => text::types::HASH,
        KnownType::List => text::types::LIST,
        KnownType::Set => text::types::SET,
        KnownType::Zset => text::types::ZSET,
        KnownType::Stream => text::types::STREAM,
    }
}

/// The word of a known type in a sentence: `hash`, `sorted set`.
#[must_use]
pub const fn known_word(type_: KnownType) -> &'static str {
    match type_ {
        KnownType::String => text::type_words::STRING,
        KnownType::Hash => text::type_words::HASH,
        KnownType::List => text::type_words::LIST,
        KnownType::Set => text::type_words::SET,
        KnownType::Zset => text::type_words::ZSET,
        KnownType::Stream => text::type_words::STREAM,
    }
}

/// The type as the table and the inspector island name it: **Hash**, **Sorted set**, or a module's name as it is.
#[must_use]
pub fn type_label(type_: &str) -> String {
    KnownType::of(type_).map_or_else(|| type_.to_owned(), |known| known_label(known).to_owned())
}

/// The type as a sentence names it: `hash`, `sorted set`, or a module's name as it is.
#[must_use]
pub fn type_word(type_: &str) -> String {
    KnownType::of(type_).map_or_else(|| type_.to_owned(), |known| known_word(known).to_owned())
}

/// The type filter read from what a control sent; **All types** for anything else.
#[must_use]
pub fn type_filter_of(value: Option<&Json>) -> TypeFilter {
    value.and_then(Json::as_str).and_then(KnownType::of).map_or(TypeFilter::All, TypeFilter::Of)
}

/// The bytes in lower-case hexadecimal: how a name crosses the bridge inside JSON arguments.
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes of a hexadecimal text, or none when it is not one.
#[must_use]
pub fn bytes_of_hex(hex: &str) -> Option<Bytes> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    hex.as_bytes()
        .chunks(2)
        .map(|pair| std::str::from_utf8(pair).ok().and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect::<Option<Vec<u8>>>()
        .map(Bytes)
}

/// Text as the bytes of a name, in UTF-8: what the user types is sent as UTF-8.
#[must_use]
pub fn name_of_text(typed: &str) -> KeyName {
    Bytes::from_text(typed)
}

/// Whether two names are the same bytes.
#[must_use]
pub fn is_same_name(one: &[u8], other: &[u8]) -> bool {
    one == other
}

/// The name as text, when it is valid UTF-8 without control characters; none otherwise. As
/// `new TextDecoder('utf-8', { fatal: true })` reads it, a byte order mark at the start is left out.
#[must_use]
pub fn text_of_name(name: &[u8]) -> Option<String> {
    // Not UTF-8: the caller writes the bytes as value.quote does.
    let decoded = std::str::from_utf8(name).ok()?;
    let decoded = decoded.strip_prefix('\u{feff}').unwrap_or(decoded);
    // `\p{Cc}`: U+0000 to U+001F and U+007F to U+009F, which `char::is_control` is.
    (!decoded.chars().any(char::is_control)).then(|| decoded.to_owned())
}

/// The name as the user reads it (key.md, "Names are bytes"): as text, or as `value.quote` writes it.
#[must_use]
pub fn name_text(name: &[u8]) -> String {
    text_of_name(name).unwrap_or_else(|| quoted(name))
}

/// Bytes as one argument of a command, in full, as a file and the clipboard hold it (`value.quote`, rules 1 to 3):
/// bare when every byte is printable ASCII other than the space and the quotes and it does not start with `#`;
/// otherwise in double quotes with `\"`, `\\`, `\n`, `\r`, `\t`, characters above U+009F as themselves and `\xHH`.
/// It is `value.quote` for a whole argument, which writes the same.
#[must_use]
pub fn quoted(bytes: &[u8]) -> String {
    value_quoted(bytes, QuoteWhere::Whole)
}

/// `db0`: a database as the confirmations, the notifications and the path name it.
#[must_use]
pub fn database_name(database: u32) -> String {
    format!("db{database}")
}

/// Where the keys of a feature are: a saved Redis connection, one of its databases, and a key when there is one.
#[derive(Clone, PartialEq, Debug)]
pub struct KeysPlace {
    /// The saved Redis connection.
    pub connection: ConnectionView,
    /// The number of the database.
    pub database: u32,
    /// The key, when the feature was started on one.
    pub key: Option<KeyName>,
    /// The namespace of the tab or the node, with its separator (`orders:`).
    pub namespace: Option<String>,
}

impl KeysPlace {
    /// The identifier of the place's connection.
    #[must_use]
    pub fn connection_id(&self) -> &ConnectionId {
        &self.connection.saved.id
    }
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn args_of(answers: &Answers) -> &JsonObject {
    fields_of(answers.get("args"))
}

/// The fields of a JSON object; empty for any other value, or none.
#[must_use]
pub fn fields_of(value: Option<&Json>) -> &JsonObject {
    fields_of_opt(value)
}

/// The names of a list of hexadecimal texts, leaving out what is not one.
#[must_use]
pub fn names_of_hex(value: Option<&Json>) -> Vec<KeyName> {
    value
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(|each| each.as_str().and_then(bytes_of_hex)).collect())
        .unwrap_or_default()
}

/// A text of the answers, or of the arguments, when it is one.
pub(crate) fn text_at<'a>(fields: &'a JsonObject, key: &str) -> Option<&'a str> {
    fields.get(key).and_then(Json::as_str)
}

/// A number of the answers, or of the arguments, read as a database's number when it is one.
pub(crate) fn database_at(fields: &JsonObject, key: &str) -> Option<u32> {
    fields.get(key).and_then(Json::as_u64).and_then(|number| u32::try_from(number).ok())
}

fn redis_connection<'a>(context: &'a Context, connection: &ConnectionId) -> Option<&'a ConnectionView> {
    saved_connection(&context.state.connections, connection)
        .filter(|saved| saved.saved.engine == datardo_shared::engine_request::EngineName::Redis)
}

fn tab_place(context: &Context, tab: &str) -> Option<KeysPlace> {
    let shows = &context.state.tabs.tabs.iter().find(|each| each.id.as_str() == tab)?.shows;
    match shows {
        TabShows::Keys { connection, database, namespace, .. } => Some(KeysPlace {
            connection: redis_connection(context, connection)?.clone(),
            database: *database,
            key: None,
            namespace: namespace.clone(),
        }),
        TabShows::Key { connection, database, key, key_hex, .. } => Some(KeysPlace {
            connection: redis_connection(context, connection)?.clone(),
            database: *database,
            key: key_hex.as_ref().map_or_else(|| Some(name_of_text(key)), |hex| bytes_of_hex(hex)),
            namespace: None,
        }),
        _ => None,
    }
}

/// Where a feature was started: a key, a database, a connection (its `db0`) or a keys tab or key tab. `args.key` (the
/// name in hexadecimal) and `args.namespace` add to a database.
#[must_use]
pub fn place_of(context: &Context, answers: &Answers) -> Option<KeysPlace> {
    let args = args_of(answers);
    let namespace = text_at(args, "namespace").map(str::to_owned);
    let asked = text_at(args, "key").and_then(bytes_of_hex);
    match &context.target {
        Target::Key { connection, database, key } => Some(KeysPlace {
            connection: redis_connection(context, connection)?.clone(),
            database: *database,
            key: Some(key.clone()),
            namespace: None,
        }),
        Target::RedisDatabase { connection, database } => Some(KeysPlace {
            connection: redis_connection(context, connection)?.clone(),
            database: *database,
            key: asked,
            namespace,
        }),
        Target::Connection { connection } => Some(KeysPlace {
            connection: redis_connection(context, connection)?.clone(),
            database: 0,
            key: asked,
            namespace,
        }),
        Target::Tab { tab } => tab_place(context, tab.as_str()),
        Target::App | Target::Database { .. } | Target::Collection { .. } => None,
    }
}

/// Whether the connection is connected now.
#[must_use]
pub fn is_connected(context: &Context, place: &KeysPlace) -> bool {
    connection_state(&context.state.connections, place.connection_id()) == ConnectionStateName::Connected
}

/// The separator of namespaces (`datardo.key.separator`).
///
/// # Errors
/// When the setting is not declared.
pub fn separator_of(context: &Context) -> Decided<String> {
    Ok(setting(&context.state.settings, "datardo.key.separator")?.as_text().unwrap_or("").to_owned())
}

/// The words of a command, each as bytes: `words(&["DEL"])`, then the names pushed after.
#[must_use]
pub fn words(texts: &[&str]) -> Vec<Bytes> {
    texts.iter().map(|word| Bytes::from_text(word)).collect()
}

/// A command that writes to the database of the place (or to `database`), with its text as `runner.step-text`
/// writes it.
#[must_use]
pub fn write_step(place: &KeysPlace, words: Vec<Bytes>, database: Option<u32>) -> EngineStep {
    let request = EngineRequest::Redis(redis_command_bytes(database.unwrap_or(place.database), words));
    let text = step_text(StepToWrite::Engine(&request), None);
    EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: place.connection_id().clone(),
        request,
        writes: true,
        fed: None,
    }
}

/// The steps of one command over many names, `size` names a command, in the order given.
#[must_use]
pub fn steps_in_batches(place: &KeysPlace, command: &str, names: &[KeyName], size: usize) -> Vec<EngineStep> {
    names
        .chunks(size.max(1))
        .map(|batch| {
            let mut command_words = words(&[command]);
            command_words.extend(batch.iter().cloned());
            write_step(place, command_words, None)
        })
        .collect()
}

/// What the undo history keeps for a plan: the keys with these names, in a database (`undo.record`).
#[must_use]
pub fn keys_kept(database: u32, names: &[KeyName]) -> Undo {
    Undo::Keeps {
        keeps: keeps_json(&Keeps::Keys {
            database,
            keys: names.iter().map(|name| key_name_of(name.as_slice())).collect(),
        }),
    }
}

/// Whether a write of a number of keys will be recorded, and the line its confirmation says about undo.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct UndoNote {
    /// Whether it is recorded.
    pub recorded: bool,
    /// The line of the confirmation.
    pub line: String,
}

/// Whether a write to keys will be recorded, as `undo.note` (M11) decides it: the undo history on for the app and
/// for the connection, and no more keys than `datardo.undo.maxDocumentsPerOperation`.
///
/// # Errors
/// When a setting is not declared.
#[allow(clippy::cast_precision_loss)]
pub fn undo_note(context: &Context, place: &KeysPlace, count: usize) -> Decided<UndoNote> {
    undo_note_for(context, place, count as f64)
}

/// [`undo_note`] for a count that is a JavaScript number, as a read answered it.
///
/// # Errors
/// When a setting is not declared.
pub fn undo_note_for(context: &Context, place: &KeysPlace, count: f64) -> Decided<UndoNote> {
    let settings = &context.state.settings;
    let enabled = setting(settings, "datardo.undo.enabled")?.as_bool().unwrap_or(false);
    if !enabled || !place.connection.saved.keeps_undo {
        return Ok(UndoNote { recorded: false, line: text::undo::OFF.to_owned() });
    }
    let most = undo_limit(context)?;
    Ok(if count > most {
        UndoNote { recorded: false, line: text::undo::over_limit(most) }
    } else {
        UndoNote { recorded: true, line: text::undo::RECORDED.to_owned() }
    })
}

/// The most keys the undo history keeps of one operation (`datardo.undo.maxDocumentsPerOperation`).
///
/// # Errors
/// When the setting is not declared.
pub fn undo_limit(context: &Context) -> Decided<f64> {
    Ok(setting(&context.state.settings, "datardo.undo.maxDocumentsPerOperation")?.as_number().unwrap_or(0.0))
}

/// The undo of a write to these keys: kept when it is recorded, why it cannot be otherwise.
///
/// # Errors
/// When a setting is not declared.
pub fn keys_undo(context: &Context, place: &KeysPlace, names: &[KeyName], database: Option<u32>) -> Decided<Undo> {
    let note = undo_note(context, place, names.len())?;
    Ok(if note.recorded {
        keys_kept(database.unwrap_or(place.database), names)
    } else {
        Undo::Cannot { cannot: note.line }
    })
}

/// A reply as a number, when it is one.
#[must_use]
pub fn number_of(reply: Option<&RedisReply>) -> Option<f64> {
    reply.and_then(RedisReply::number)
}

/// A reply of bytes as text (a `TYPE`, an `OBJECT ENCODING`), when it is bytes.
#[must_use]
pub fn word_of(reply: Option<&RedisReply>) -> Option<String> {
    reply.and_then(RedisReply::bytes).map(text_decode)
}

/// The message of a reply that is an error the server gave inside a reply.
#[must_use]
pub fn error_of(reply: Option<&RedisReply>) -> Option<&str> {
    match reply {
        Some(RedisReply::Error { message, .. }) => Some(message),
        _ => None,
    }
}

/// Whether a reply is an error the server gave inside a reply.
#[must_use]
pub fn is_error_reply(reply: Option<&RedisReply>) -> bool {
    error_of(reply).is_some()
}

/// The Redis reply at an index of the replies a Read was given; none for another kind of reply.
#[must_use]
pub fn redis_reply(replies: &[Reply], index: usize) -> Option<&RedisReply> {
    match replies.get(index) {
        Some(Reply::Redis(reply)) => Some(reply),
        _ => None,
    }
}

/// The arguments of a read of one key on a database: `{ connection, database, key }`, the name in hexadecimal.
#[must_use]
pub fn key_args(place: &KeysPlace, name: &[u8], database: Option<u32>) -> Json {
    json!({
        "connection": place.connection_id().as_str(),
        "database": database.unwrap_or(place.database),
        "key": hex_of(name),
    })
}

/// The connection, the database and the key of [`key_args`].
#[derive(Clone, PartialEq, Debug)]
pub struct KeyOfArgs {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: u32,
    /// The key.
    pub key: KeyName,
}

/// The connection, the database and the key of [`key_args`].
#[must_use]
pub fn key_of_args(args: &Json) -> KeyOfArgs {
    let fields = fields_of(Some(args));
    KeyOfArgs {
        connection: ConnectionId::from(text_at(fields, "connection").unwrap_or("")),
        database: database_at(fields, "database").unwrap_or(0),
        key: text_at(fields, "key").and_then(bytes_of_hex).unwrap_or_default(),
    }
}

/// A read of one command on one key: `EXISTS <key>`, `TYPE <key>`.
#[must_use]
pub fn one_key_request(command: &str, args: &Json) -> ReadRequest {
    let asked = key_of_args(args);
    let mut command_words = words(&[command]);
    command_words.push(asked.key);
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: asked.connection,
            request: EngineRequest::Redis(redis_command_bytes(asked.database, command_words)),
        }],
        failed_requests: None,
    }
}

/// Whether `EXISTS` answered that the key exists.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn parse_exists(replies: &[Reply]) -> bool {
    number_of(redis_reply(replies, 0)) == Some(1.0)
}

/// What `TYPE` answered: the type, or `none` for a key that does not exist.
#[must_use]
pub fn parse_type(replies: &[Reply]) -> KeyType {
    word_of(redis_reply(replies, 0)).unwrap_or_else(|| "none".to_owned())
}

/// What a step's reply means for the user, once it has run: done, a refusal, or a notification instead.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReplyOutcome {
    /// Nothing more to say.
    Done,
    /// A refusal.
    Refuse {
        /// Its code, written whole by the caller.
        code: RefusalCode,
        /// What the user is shown.
        message: String,
    },
    /// A notification instead.
    Notify {
        /// `info` or `warning`.
        level: Level,
        /// Its text.
        text: String,
    },
}

/// The outcome of a reply that is a refusal, its code written whole by the caller.
#[must_use]
pub fn refused_reply(code: &str, message: String) -> ReplyOutcome {
    ReplyOutcome::Refuse { code: RefusalCode::from(code), message }
}

/// A notification of success, as the runner shows it after the steps; the runner adds **Undo** when recorded.
#[must_use]
pub fn notify_success(message: String, actions: Vec<NotificationAction>) -> After {
    After::Notify {
        level: Level::Success,
        text: message,
        actions: (!actions.is_empty()).then_some(actions),
        details: None,
        element: None,
    }
}

/// What follows every write to keys: the pages of the connection are read again (the keys tab, the tree).
#[must_use]
pub fn refresh_after(place: &KeysPlace) -> After {
    After::Refresh { connection: Some(place.connection_id().clone()) }
}

/// The open key tabs of these keys, to close once they are deleted (`tab.close`).
#[must_use]
pub fn close_key_tabs(context: &Context, place: &KeysPlace, names: &[KeyName]) -> Vec<After> {
    let wanted: HashSet<String> = names.iter().map(|name| hex_of(name.as_slice())).collect();
    context
        .state
        .tabs
        .tabs
        .iter()
        .filter_map(|tab| {
            let TabShows::Key { connection, database, key, key_hex, .. } = &tab.shows else {
                return None;
            };
            if connection != place.connection_id() || *database != place.database {
                return None;
            }
            let hex = key_hex.clone().unwrap_or_else(|| hex_of(key.as_bytes()));
            wanted.contains(&hex).then(|| After::Start {
                feature: FeatureId::from("tab.close"),
                target: Target::App,
                args: Some(json!({ "tab": tab.id.as_str() })),
            })
        })
        .collect()
}

/// The connection's name as a file name: `cache-local`.
#[must_use]
pub fn file_name_of(name: &str) -> String {
    let lower = name.to_lowercase();
    let replaced = match regress::Regex::with_flags(r"[^\p{L}\p{N}]+", "u") {
        Ok(not_letters) => {
            let mut replaced = String::with_capacity(lower.len());
            let mut from = 0;
            for found in not_letters.find_iter(&lower) {
                replaced.push_str(lower.get(from..found.start()).unwrap_or(""));
                replaced.push('-');
                from = found.end();
            }
            replaced.push_str(lower.get(from..).unwrap_or(""));
            replaced
        }
        Err(_) => lower,
    };
    let slug = replaced.trim_matches('-');
    if slug.is_empty() { "redis".to_owned() } else { slug.to_owned() }
}

/// The refusal of a write on a read-only connection: *The connection Cache local is read-only.*
#[must_use]
pub fn read_only_message(place: &KeysPlace) -> String {
    text::read_only(&place.connection.saved.name)
}

/// The `redis_version` of the connection's server, when it is connected to a Redis.
#[must_use]
pub fn redis_version_of(context: &Context, connection: &ConnectionId) -> Option<String> {
    match context.state.connections.live.get(connection.as_str()).and_then(|live| live.server.as_ref()) {
        Some(ServerInfo::Redis(server)) => Some(server.redis_version.clone()),
        _ => None,
    }
}

/// A feature that needs a place and was started elsewhere: what the TypeScript threw.
pub(crate) fn needs(message: &str) -> Failure {
    Failure::new(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_name_as_text_or_as_value_quote_writes_it() {
        assert_eq!(name_text(b"orders:42"), "orders:42");
        assert_eq!(name_text(b"my key"), "my key");
        assert_eq!(name_text(&[0x75, 0x73, 0x65, 0x72, 0x3a, 0xff]), "\"user:\\xff\"");
        assert_eq!(name_text(b"a\nb"), "\"a\\nb\"");
        assert_eq!(quoted(b""), "\"\"");
        assert_eq!(quoted(b"#x"), "\"#x\"");
        assert_eq!(quoted("caf\u{e9}".as_bytes()), "\"caf\u{e9}\"");
    }

    #[test]
    fn reads_hexadecimal_back_into_bytes() {
        assert_eq!(hex_of(&[0, 0xff, 0x41]), "00ff41");
        assert_eq!(bytes_of_hex("00FF41"), Some(Bytes(vec![0, 0xff, 0x41])));
        assert_eq!(bytes_of_hex("0"), None);
        assert_eq!(bytes_of_hex("zz"), None);
    }

    #[test]
    fn names_a_file_after_the_connection() {
        assert_eq!(file_name_of("Cache local"), "cache-local");
        assert_eq!(file_name_of("  Été 2026!! "), "été-2026");
        assert_eq!(file_name_of("***"), "redis");
    }
}
