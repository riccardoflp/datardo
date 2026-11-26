//! Ported from `src/features/undo/types.ts`
//! What the cards of the undo history share: an operation as `undo/index.json` lists it, the records of its file, what
//! a plan's `undo: { keeps }` names, the fingerprints the main process computes, and the `datardo.undo` settings.
//!
//! Fingerprints are SHA-1 digests of a document's BSON bytes or of a key's dump. The features cannot compute them (no
//! BSON serializer and no hash here, R1.5): the main process does, and gives them with what it read. The stored shapes
//! are mirrored by the storage, which may not use this module (R1.3).

use super::prune_order::SizedOperation;
use crate::javascript::{base64_decode, base64_encode};
use crate::js_like::{json_text, serialize_opt_js_number};
use crate::settings::read::setting;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{AppStep, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::{Json, JsonObject, json_bytes, serialize_js_number};
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::undo::UndoPlace;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

pub use datardo_shared::state::undo::{OperationId, UndoEntry};

/// An operation's identifier, from the text stored for it.
#[must_use]
pub fn operation_id(identifier: &str) -> OperationId {
    OperationId::from(identifier)
}

/// The SHA-1 of a document's BSON bytes, or of a key's dump, in base64, as the main process computes it.
pub type Fingerprint = String;

/// A fingerprint, from the text the main process computed.
#[must_use]
pub fn fingerprint(text: &str) -> Fingerprint {
    text.to_owned()
}

/// A key's name: its bytes in base64, so that a name that is not text survives (R5.5).
pub type KeyName = String;

/// What is kept of a key before a write: its dump in base64, its `PTTL` (-1: no expiry) and its `TYPE`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeyImage {
    /// The dump, in base64.
    pub dump: String,
    /// Its `PTTL`.
    #[serde(serialize_with = "serialize_js_number")]
    pub pttl: f64,
    /// Its `TYPE`.
    #[serde(rename = "type")]
    pub type_: String,
}

/// What is kept of a key after a write: the SHA-1 of its dump, and when its expiry falls (none: no expiry).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFingerprint {
    /// The SHA-1 of its dump.
    pub sha1: Fingerprint,
    /// When its expiry falls, in milliseconds since 1970; `null` without one.
    #[serde(serialize_with = "serialize_opt_js_number")]
    pub expires_at: Option<f64>,
}

/// A document of an operation: as it was before (`null`: the write inserted it), and its fingerprint after.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DocumentRecord {
    /// Its `_id`, canonical Extended JSON.
    pub id: Json,
    /// As it was before; `null` when the write inserted it.
    pub before: Option<Json>,
    /// `null` when the document no longer exists after the write.
    pub after: Option<Fingerprint>,
}

/// A key of an operation: as it was before (`null`: the write created it), and its fingerprint after.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeyRecord {
    /// Its name.
    pub key: KeyName,
    /// As it was before; `null` when the write created it.
    pub before: Option<KeyImage>,
    /// Its fingerprint after; `null` when it no longer exists.
    pub after: Option<KeyFingerprint>,
}

/// The records of an operation's file: documents, or keys.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum OperationRecords {
    /// Documents.
    Documents {
        /// The documents.
        docs: Vec<DocumentRecord>,
    },
    /// Keys.
    Keys {
        /// The keys.
        keys: Vec<KeyRecord>,
    },
}

/// The target of an operation (glossary, "target (of an operation)"): a collection, or a Redis database.
#[must_use]
pub fn entry_target(entry: &UndoEntry) -> Target {
    match &entry.place {
        UndoPlace::Mongodb { database, collection } => Target::Collection {
            connection: entry.connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
        },
        UndoPlace::Redis { database } => {
            Target::RedisDatabase { connection: entry.connection.clone(), database: *database }
        }
    }
}

/// The engine of an operation.
#[must_use]
pub fn entry_engine(entry: &UndoEntry) -> EngineName {
    match entry.place {
        UndoPlace::Mongodb { .. } => EngineName::Mongodb,
        UndoPlace::Redis { .. } => EngineName::Redis,
    }
}

/// The target without the connection: `shop.orders`, `db0`.
#[must_use]
pub fn place_text(entry: &UndoEntry) -> String {
    match &entry.place {
        UndoPlace::Mongodb { database, collection } => format!("{database}.{collection}"),
        UndoPlace::Redis { database } => format!("db{database}"),
    }
}

/// The target with the connection: `Local › shop.orders`, `Cache local › db0`.
#[must_use]
pub fn where_text(connection_name: &str, entry: &UndoEntry) -> String {
    format!("{connection_name} › {}", place_text(entry))
}

/// What a plan's `undo: { keeps }` names, as a plan writes it with [`keeps_json`]: the documents matching a filter
/// (with the filter as the user wrote it when the one sent is narrower), the documents with given `_id`s, the `_id`s
/// the steps insert, the keys with given names, or images already read (an undo keeps what it read).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Keeps {
    /// The documents matching a filter.
    Filter {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The filter sent.
        filter: Json,
        /// The filter as the user wrote it, when the one sent is narrower.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        written: Option<Json>,
    },
    /// The documents with these `_id`s.
    Ids {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The `_id`s.
        ids: Vec<Json>,
    },
    /// The `_id`s the steps insert.
    Inserted {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The `_id`s.
        ids: Vec<Json>,
    },
    /// The keys with these names.
    Keys {
        /// The database.
        database: u32,
        /// The names.
        keys: Vec<KeyName>,
    },
    /// Images already read.
    Images {
        /// What was read, as `undo.keep` answers it.
        images: Json,
    },
}

/// The `keeps` of a plan's `undo`, as JSON.
#[must_use]
pub fn keeps_json(keeps: &Keeps) -> Json {
    datardo_shared::json::to_json(keeps)
}

/// The fields of no object.
static NO_FIELDS: std::sync::LazyLock<JsonObject> = std::sync::LazyLock::new(JsonObject::new);

/// A value as an object, or an empty one.
#[must_use]
pub fn fields_of(value: &Json) -> &JsonObject {
    match value {
        Json::Object(fields) => fields,
        _ => &NO_FIELDS,
    }
}

/// A value that may be missing as an object, or an empty one.
#[must_use]
pub fn fields_of_opt(value: Option<&Json>) -> &JsonObject {
    value.map_or(&NO_FIELDS, fields_of)
}

/// Whether a value is an object that is not a list, nor bytes (a `Uint8Array` in the TypeScript).
#[must_use]
pub fn is_object(value: &Json) -> bool {
    value.is_object() && json_bytes(value).is_none()
}

fn text_field<'a>(fields: &'a JsonObject, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str)
}

fn list_field(fields: &JsonObject, name: &str) -> Vec<Json> {
    fields.get(name).and_then(Json::as_array).cloned().unwrap_or_default()
}

/// A JavaScript number that is the number of a Redis database.
fn database_number(value: Option<&Json>) -> Option<u32> {
    let number = value?.as_f64()?;
    (number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number)).then(|| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let database = number as u32;
        database
    })
}

/// The `keeps` a plan wrote; none when it is not one.
#[must_use]
pub fn keeps_of(value: &Json) -> Option<Keeps> {
    let fields = fields_of(value);
    let database = text_field(fields, "database");
    let collection = text_field(fields, "collection");
    match fields.get("kind").and_then(Json::as_str) {
        Some("filter") => Some(Keeps::Filter {
            database: database?.to_owned(),
            collection: collection?.to_owned(),
            filter: fields.get("filter").filter(|filter| !filter.is_null()).cloned().unwrap_or_else(|| {
                // `?? {}`: a missing or null filter matches every document.
                Json::Object(JsonObject::new())
            }),
            written: fields.get("written").cloned(),
        }),
        Some("ids") => Some(Keeps::Ids {
            database: database?.to_owned(),
            collection: collection?.to_owned(),
            ids: list_field(fields, "ids"),
        }),
        Some("inserted") => Some(Keeps::Inserted {
            database: database?.to_owned(),
            collection: collection?.to_owned(),
            ids: list_field(fields, "ids"),
        }),
        Some("keys") => Some(Keeps::Keys {
            database: database_number(fields.get("database"))?,
            keys: list_field(fields, "keys").into_iter().filter_map(|key| key.as_str().map(str::to_owned)).collect(),
        }),
        Some("images") => Some(Keeps::Images { images: fields.get("images").cloned().unwrap_or(Json::Null) }),
        _ => None,
    }
}

/// The `datardo.undo` settings, as the cards of this area read them.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoSettings {
    /// `datardo.undo.enabled`.
    pub enabled: bool,
    /// `datardo.undo.maxDocumentsPerOperation`.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_documents_per_operation: f64,
    /// `datardo.undo.maxOperationSizeMb`, in bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_operation_bytes: f64,
    /// `datardo.undo.maxSizeMb`, in bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_bytes: f64,
    /// `datardo.undo.maxDays`.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_days: f64,
    /// `datardo.undo.maxOperations`.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_entries: f64,
}

impl UndoSettings {
    /// The limits `undo.prune-order` walks the operations with.
    #[must_use]
    pub fn prune_limits(&self) -> super::prune_order::PruneLimits {
        super::prune_order::PruneLimits {
            max_bytes: self.max_bytes,
            max_days: self.max_days,
            max_entries: self.max_entries,
        }
    }
}

/// One megabyte, as the settings count it.
pub const MEGABYTE: f64 = 1024.0 * 1024.0;

/// A limit of `undo.limits`: a value that is not a number of 0 or more takes the default.
fn limit_value(settings: &SettingsState, name: &str, fallback: f64) -> f64 {
    settings
        .stored
        .get(name)
        .and_then(Json::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(fallback)
}

fn number_setting(settings: &SettingsState, name: &str) -> Decided<f64> {
    setting(settings, name)?
        .as_number()
        .ok_or_else(|| datardo_shared::feature::Failure::new(format!("The setting {name} is not a number.")))
}

/// The `datardo.undo` settings now.
///
/// # Errors
/// When a `datardo.undo` setting is not declared as Datardo is built with it, which a test rules out.
pub fn undo_settings(settings: &SettingsState) -> Decided<UndoSettings> {
    Ok(UndoSettings {
        enabled: setting(settings, "datardo.undo.enabled")?.as_bool() == Some(true),
        max_documents_per_operation: number_setting(settings, "datardo.undo.maxDocumentsPerOperation")?,
        max_operation_bytes: number_setting(settings, "datardo.undo.maxOperationSizeMb")? * MEGABYTE,
        max_bytes: limit_value(settings, "datardo.undo.maxSizeMb", 100.0) * MEGABYTE,
        max_days: limit_value(settings, "datardo.undo.maxDays", 7.0),
        max_entries: limit_value(settings, "datardo.undo.maxOperations", 200.0),
    })
}

/// Why writes through a connection are not recorded: the history is off, or off for it (or it is read-only).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotRecording {
    /// The history is off.
    Off,
    /// It is off for the connection, or the connection is read-only.
    OffForConnection,
}

/// Why writes through the connection are not recorded now; none when they are.
#[must_use]
pub fn why_not_recording(connection: &ConnectionView, settings: &UndoSettings) -> Option<NotRecording> {
    if !settings.enabled {
        return Some(NotRecording::Off);
    }
    if connection.saved.keeps_undo && !connection.saved.read_only { None } else { Some(NotRecording::OffForConnection) }
}

/// The engine's word for what an operation keeps: documents, or keys.
#[must_use]
pub fn unit_of(engine: EngineName) -> &'static str {
    match engine {
        EngineName::Mongodb => "document",
        EngineName::Redis => "key",
    }
}

/// An app step: the action the main process carries out, its arguments, and its text as the Log writes it.
#[must_use]
pub fn app_step(action: &str, args: Json, text: String) -> Step {
    Step::App(AppStep { text, on_failure: None, group: None, action: action.to_owned(), args })
}

/// A plan with nothing to do, which is not recorded.
#[must_use]
pub fn nothing_to_do(title: String, cannot: String) -> Outcome {
    run(Plan {
        title,
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot },
        publishes: false,
        after: vec![],
    })
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn arguments_of(answers: &JsonObject) -> &JsonObject {
    fields_of_opt(answers.get("args"))
}

/// The text that names a value whatever its type, written the same each time (`JSON.stringify`): to compare `_id`s
/// with their type.
#[must_use]
pub fn same_value_key(value: &Json) -> String {
    json_text(value)
}

/// A key's name from its bytes.
#[must_use]
pub fn key_name_of(bytes: &[u8]) -> KeyName {
    base64_encode(bytes)
}

/// The bytes of a key's name, or of a dump; none for a text `atob` refuses (where the TypeScript throws).
#[must_use]
pub fn bytes_of_base64(base64: &str) -> Option<Vec<u8>> {
    base64_decode(base64)
}

/// How many bytes a text in base64 holds.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn base64_bytes(base64: &str) -> f64 {
    let padding = if base64.ends_with("==") {
        2.0
    } else if base64.ends_with('=') {
        1.0
    } else {
        0.0
    };
    ((base64.len() as f64 / 4.0) * 3.0 - padding).max(0.0)
}

/// A key's name as shown: its text, or `\xNN` for each byte when it is not UTF-8.
#[must_use]
pub fn key_name_text(name: &str) -> String {
    let bytes = bytes_of_base64(name).unwrap_or_default();
    match String::from_utf8(bytes) {
        Ok(text) => text,
        // Not UTF-8: each byte is shown, so that the name is still told apart from the others.
        Err(error) => error.into_bytes().iter().map(|byte| format!("\\x{byte:02x}")).collect(),
    }
}

impl SizedOperation for UndoEntry {
    #[allow(clippy::cast_precision_loss)]
    fn size(&self) -> f64 {
        self.size as f64
    }

    fn time(&self) -> f64 {
        self.time
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_back_every_keeps_a_plan_writes() {
        let all = [
            Keeps::Filter {
                database: "shop".into(),
                collection: "orders".into(),
                filter: json!({ "status": "old" }),
                written: Some(json!({})),
            },
            Keeps::Ids { database: "shop".into(), collection: "orders".into(), ids: vec![json!(1)] },
            Keeps::Inserted { database: "shop".into(), collection: "orders".into(), ids: vec![json!(41)] },
            Keeps::Keys { database: 0, keys: vec!["b3JkZXJzOjQy".into()] },
            Keeps::Images { images: json!({ "kind": "documents", "docs": [] }) },
        ];
        for keeps in all {
            assert_eq!(keeps_of(&keeps_json(&keeps)), Some(keeps));
        }
        assert_eq!(keeps_of(&json!({ "kind": "ids", "database": "shop" })), None);
        assert_eq!(keeps_of(&json!({ "kind": "keys", "database": "0" })), None);
        assert_eq!(
            keeps_of(&json!({ "kind": "filter", "database": "shop", "collection": "orders" })),
            Some(Keeps::Filter {
                database: "shop".into(),
                collection: "orders".into(),
                filter: json!({}),
                written: None
            })
        );
    }

    #[test]
    fn writes_a_key_name_that_is_not_utf_8_byte_by_byte() {
        assert_eq!(key_name_text(&key_name_of(b"orders:42")), "orders:42");
        assert_eq!(key_name_text(&key_name_of(&[0xff, 0x00])), "\\xff\\x00");
        assert_eq!(base64_bytes("AAEC"), 3.0);
        assert_eq!(base64_bytes("AA=="), 1.0);
    }

    #[test]
    fn crosses_a_key_fingerprint_with_its_expiry_null_when_it_has_none() {
        let persistent = KeyFingerprint { sha1: "a".into(), expires_at: None };
        assert_eq!(datardo_shared::json::to_json(&persistent), json!({ "sha1": "a", "expiresAt": null }));
        let image = KeyImage { dump: "AA==".into(), pttl: -1.0, type_: "string".into() };
        assert_eq!(datardo_shared::json::to_json(&image), json!({ "dump": "AA==", "pttl": -1, "type": "string" }));
    }
}
