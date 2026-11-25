//! Ported from `src/features/history/types.ts`
//! What the cards of the document history share: a write to one document found in the oplog, its kind and its key,
//! the versions rebuilt from the writes, and the mark of a value that is not known.
//!
//! Values are canonical Extended JSON (`{ $numberInt: "1" }`), so that every BSON type survives (R5.5). A value that is
//! not known (the oplog keeps the new values of an update, never the old ones) is the object [`unknown_value`]: its
//! one key holds a NUL character, which a BSON field name cannot hold, so it is never a value of a document.

use crate::javascript::number_of_text;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize, Serializer};
use std::cmp::Ordering;

/// The key of the value that stands for an unknown value.
pub const UNKNOWN_KEY: &str = "\u{0}unknown";

/// A value that is not known: it may have been anything, or missing.
#[must_use]
pub fn unknown_value() -> Json {
    let mut mark = JsonObject::new();
    mark.insert(UNKNOWN_KEY.to_owned(), Json::Bool(true));
    Json::Object(mark)
}

/// Whether a value is a JSON object (not a list, not null).
#[must_use]
pub fn is_record(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Object(_)))
}

fn empty_object() -> &'static JsonObject {
    static EMPTY: std::sync::OnceLock<JsonObject> = std::sync::OnceLock::new();
    EMPTY.get_or_init(JsonObject::new)
}

/// The value as an object; an empty one when it is not one.
#[must_use]
pub fn object_of(value: Option<&Json>) -> &JsonObject {
    value.and_then(Json::as_object).unwrap_or_else(|| empty_object())
}

/// Whether a value is the mark of an unknown value.
#[must_use]
pub fn is_unknown(value: Option<&Json>) -> bool {
    value.and_then(Json::as_object).is_some_and(|object| object.get(UNKNOWN_KEY) == Some(&Json::Bool(true)))
}

/// Whether an object is a value of a BSON type written as Extended JSON (`{ $oid: "…" }`), not a sub-document.
#[must_use]
pub fn is_typed_object(value: &JsonObject) -> bool {
    !value.is_empty() && value.keys().all(|key| key.starts_with('$'))
}

/// A sub-document: an object that is neither a value of a BSON type nor an unknown value.
#[must_use]
pub fn is_sub_document(value: Option<&Json>) -> bool {
    match value {
        Some(Json::Object(object)) => !is_typed_object(object) && !is_unknown(value),
        _ => false,
    }
}

/// A number, or a number of Extended JSON (`{ $numberInt: "3" }`); `None` for anything else.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    if let Some(Json::Number(number)) = value {
        return number.as_f64();
    }
    let object = object_of(value);
    let inner = ["$numberInt", "$numberLong", "$numberDouble"]
        .into_iter()
        .find_map(|key| object.get(key).filter(|inner| !inner.is_null()));
    let number = match inner {
        Some(Json::String(text)) => number_of_text(text),
        _ => f64::NAN,
    };
    number.is_finite().then_some(number)
}

/// A field path, `a.b`, from the path before it and a field name or a position.
#[must_use]
pub fn joined_path(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

/// What a write did to the document (`history.document-writes`, rule 5).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WriteKind {
    /// An insert.
    Insert,
    /// An update with operators.
    Update,
    /// A replacement.
    Replace,
    /// A delete.
    Delete,
    /// The collection or the database dropped, or the collection renamed to another.
    Drop,
    /// Renamed into this collection.
    Renamed,
}

/// What a command of the database did to the collection (`history.document-writes`, rule 3).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CollectionCommand {
    /// The collection was dropped.
    CollectionDropped,
    /// The database was dropped.
    DatabaseDropped,
    /// The collection was renamed to another.
    RenamedTo {
        /// The new namespace.
        to: String,
    },
    /// Another collection was renamed into this one.
    RenamedFrom {
        /// The old namespace.
        from: String,
    },
}

/// The operation of an oplog entry.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Op {
    /// An insert.
    #[serde(rename = "i")]
    Insert,
    /// An update.
    #[serde(rename = "u")]
    Update,
    /// A delete.
    #[serde(rename = "d")]
    Delete,
    /// A command.
    #[serde(rename = "c")]
    Command,
}

/// What an `applyOps` groups.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WriteGroup {
    /// A transaction.
    Transaction,
    /// One command writing several documents.
    Batch,
}

/// Serializes a time that may be missing as [`js_number`] writes it.
#[allow(clippy::ref_option)]
fn serialize_js_time<S: Serializer>(time: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    time.map(js_number).serialize(serializer)
}

/// One write to the document, from an oplog entry or from the `applyOps` of one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentWrite {
    /// The oplog timestamp of the entry: seconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub t: f64,
    /// The order within them.
    #[serde(serialize_with = "serialize_js_number")]
    pub i: f64,
    /// Its position in the `applyOps` of the entry; -1 for an entry of its own.
    #[serde(serialize_with = "serialize_js_number")]
    pub position: f64,
    /// The wall clock time of the entry, in milliseconds since 1970, when the entry has one.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_js_time")]
    pub wall: Option<f64>,
    /// The operation.
    pub op: Op,
    /// Its `o`.
    pub o: JsonObject,
    /// Its `o2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub o2: Option<JsonObject>,
    /// In an `applyOps`: a transaction, or one command writing several documents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<WriteGroup>,
    /// A transaction of several oplog entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<bool>,
    /// A prepared transaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared: Option<bool>,
    /// The session (`lsid.id`), in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The transaction number, in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transaction_number: Option<String>,
    /// Written by a chunk migration, not by a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<bool>,
    /// For a command: what happened to the collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CollectionCommand>,
}

/// Whether an update's `o` holds update operators (`$set`, the `$v: 2` diff) rather than a whole document.
#[must_use]
pub fn has_operators(o: &JsonObject) -> bool {
    o.keys().any(|key| key.starts_with('$'))
}

/// What a write did to the document.
#[must_use]
pub fn write_kind(write: &DocumentWrite) -> WriteKind {
    match write.op {
        Op::Insert => WriteKind::Insert,
        Op::Delete => WriteKind::Delete,
        Op::Update => {
            if has_operators(&write.o) {
                WriteKind::Update
            } else {
                WriteKind::Replace
            }
        }
        Op::Command => {
            if matches!(write.command, Some(CollectionCommand::RenamedFrom { .. })) {
                WriteKind::Renamed
            } else {
                WriteKind::Drop
            }
        }
    }
}

/// The key of a write, `<t>:<i>:<position>`: the same each time the oplog is read.
#[must_use]
pub fn write_key(t: f64, i: f64, position: f64) -> String {
    format!("{}:{}:{}", js_number_text(t), js_number_text(i), js_number_text(position))
}

/// The key of a write, from the write.
#[must_use]
pub fn key_of(write: &DocumentWrite) -> String {
    write_key(write.t, write.i, write.position)
}

/// `a - b || …` of a sort's comparison: a difference of zero (or not a number) goes on to the next.
fn compared(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The writes in the order they were made: by oplog timestamp, then by position in their `applyOps`.
#[must_use]
pub fn in_order(writes: &[DocumentWrite]) -> Vec<DocumentWrite> {
    let mut ordered = writes.to_vec();
    ordered.sort_by(|a, b| {
        compared(a.t, b.t).then_with(|| compared(a.i, b.i)).then_with(|| compared(a.position, b.position))
    });
    ordered
}

/// The state of a version (`history.versions`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionState {
    /// Known in full.
    Exact,
    /// Known, with unknown values.
    Partial,
    /// No document.
    Absent,
    /// Nothing known.
    Unknown,
}

/// A document as far as it is known: a document (maybe with unknown values), no document, or nothing known.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KnownDocument {
    /// A document.
    Document {
        /// The document.
        document: JsonObject,
    },
    /// No document.
    Absent,
    /// Nothing known.
    Unknown,
}

/// One side of a row of a difference: a value, or the mark of an unknown one; absent when the field is missing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DiffSide {
    /// A value.
    Value {
        /// The value.
        value: Json,
    },
    /// An unknown value.
    Unknown,
}

/// One row of the difference between two versions (`history.diff`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DiffRow {
    /// The field path, `items.2.qty`, or `(document)` for the whole document.
    pub path: String,
    /// The value before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<DiffSide>,
    /// The value after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<DiffSide>,
    /// The type names of the two values, when they look the same and differ by type only: `int`, `double`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<(String, String)>,
}

/// The document after a write as far as it is known, and how.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct VersionDocument {
    /// How it is known.
    pub state: VersionState,
    /// For *exact* and *partial*: the document, with [`unknown_value`] where a value is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<JsonObject>,
    /// For *partial*: the field paths of its unknown values (`status`, `items.1`, `(document)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown: Option<Vec<String>>,
}

/// The fields an update set and unset and the arrays it resized (`history.update-changes`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct UpdateChanges {
    /// The field paths set.
    pub set: Vec<String>,
    /// The field paths unset.
    pub unset: Vec<String>,
    /// As `items to 2`.
    pub truncated: Vec<String>,
}

/// One version: the document after one write.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DocumentVersion {
    /// How it is known.
    pub state: VersionState,
    /// For *exact* and *partial*: the document, with [`unknown_value`] where a value is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<JsonObject>,
    /// For *partial*: the field paths of its unknown values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown: Option<Vec<String>>,
    /// The write.
    pub write: DocumentWrite,
    /// What it did.
    pub kind: WriteKind,
    /// Its key.
    pub key: String,
    /// For an update: what it set, unset and resized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<UpdateChanges>,
    /// The difference from the version before.
    pub diff: Vec<DiffRow>,
    /// Why it could not be rebuilt from the version before: an update that does not fit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mismatch: Option<String>,
}

/// The versions of a document, oldest first, and what is known of it before the oldest write.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DocumentHistory {
    /// The versions, oldest first.
    pub versions: Vec<DocumentVersion>,
    /// What is known before the oldest write.
    pub before: VersionDocument,
    /// Some writes rebuilt forwards do not lead to the document as it is now.
    pub conflict: bool,
}
