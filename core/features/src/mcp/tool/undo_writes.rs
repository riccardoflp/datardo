//! Ported from `src/features/mcp/tool/undo-writes.ts`
//! The text of `datardo_writes` and `datardo_write_details` (`mcp.debugging-tools`): the operations of the undo
//! history and what one of them kept. The undo area (`undo.record`, `undo.limits`, `undo.show`, M11) is not on this
//! branch: the main process answers the app actions `mcp.undo-history` and `mcp.undo-write` with the shapes below,
//! read from `undo/index.json` and `undo/<id>.json.gz`, and these functions write them.

use super::explain::locale_text;
use super::mongo::{documents_text, shell_text, utc_text};
use super::units::{short_duration, size_text};
use crate::mcp::output_limits::counted;
use crate::mcp::read_data::title_without_values;
use crate::settings::read::setting;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_number_text, serialize_opt_js_number};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::settings::SettingsState;
use serde::{Deserialize, Serialize};

/// One operation of the undo history, as `mcp.undo-history` gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoEntry {
    /// Its identifier.
    pub id: String,
    /// When it was made, in milliseconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
    /// The connection's id.
    pub connection: String,
    /// The connection's name.
    pub connection_name: String,
    /// Its title.
    pub title: String,
    /// For an operation on keys: the index of the Redis database.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub redis_database: Option<f64>,
    /// For an operation on keys: how many it kept.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub keys: Option<f64>,
    /// For an operation on documents: the database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// For an operation on documents: the collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The documents inserted.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub inserted: Option<f64>,
    /// The documents updated.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub updated: Option<f64>,
    /// The documents deleted.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub deleted: Option<f64>,
    /// When it was undone.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub undone_at: Option<f64>,
    /// The operation this one undid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<String>,
}

/// The reply of `mcp.undo-history` `{ limit? }`: every operation newest first (the newest `limit` when given).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct UndoHistoryReply {
    /// How many operations the history holds.
    pub total: usize,
    /// The operations.
    pub entries: Vec<UndoEntry>,
}

/// A document one operation kept: as it was before (`null`: the operation inserted it), and whether it deleted it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeptDocument {
    /// Its `_id`.
    #[serde(default)]
    pub id: Json,
    /// As it was before.
    #[serde(default)]
    pub before: Json,
    /// Whether the operation deleted it.
    pub deleted: bool,
}

/// A key one operation kept: its name as `keyText` writes it, and what it was before.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptKey {
    /// Its name.
    pub key: String,
    /// `false` for a key the operation created.
    pub existed: bool,
    /// Its type then.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The bytes of its dump then.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub bytes: Option<f64>,
    /// Its time to live then, in milliseconds; absent when it had none.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub ttl_ms: Option<f64>,
}

/// The reply of `mcp.undo-write` `{ id, limit }`: the first `limit` documents or keys, and how many it kept.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct UndoWriteReply {
    /// How many it kept.
    #[serde(serialize_with = "serialize_js_number")]
    pub total: f64,
    /// The documents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents: Option<Vec<KeptDocument>>,
    /// The keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<KeptKey>>,
}

fn truthy(value: Option<f64>) -> Option<f64> {
    value.filter(|number| *number != 0.0 && !number.is_nan())
}

fn counts_text(entry: &UndoEntry) -> String {
    if let Some(keys) = entry.keys {
        return counted(keys, "key", None);
    }
    let mut counts = vec![];
    if let Some(inserted) = truthy(entry.inserted) {
        counts.push(format!("{} inserted", locale_text(inserted)));
    }
    if let Some(updated) = truthy(entry.updated) {
        counts.push(format!("{} updated", locale_text(updated)));
    }
    if let Some(deleted) = truthy(entry.deleted) {
        counts.push(format!("{} deleted", locale_text(deleted)));
    }
    if counts.is_empty() { "no documents".to_owned() } else { counts.join(", ") }
}

/// `id <id> · <time> · Local › shop.orders · <title> · 3 updated`, or `… · Cache local › db0 · … · 2 keys`.
///
/// # Errors
/// When `Date` cannot hold one of its times.
pub fn entry_text(entry: &UndoEntry, read_data: bool) -> Result<String, Failure> {
    let place = match entry.redis_database {
        None => format!(
            "{}{}",
            entry.database.as_deref().unwrap_or("?"),
            entry.collection.as_ref().map_or_else(String::new, |collection| format!(".{collection}"))
        ),
        Some(database) => format!("db{}", js_number_text(database)),
    };
    let mut parts = vec![
        format!("id {}", entry.id),
        utc_text(entry.at)?,
        format!("{} › {place}", entry.connection_name),
        if read_data { entry.title.clone() } else { title_without_values(&entry.title) },
        counts_text(entry),
    ];
    if let Some(undone) = entry.undone_at {
        parts.push(format!("undone {}", utc_text(undone)?));
    }
    if let Some(undo_of) = &entry.undo_of {
        parts.push(format!("undo of {undo_of}"));
    }
    Ok(parts.join(" · "))
}

fn number_setting(settings: &SettingsState, name: &str) -> Result<f64, Failure> {
    setting(settings, name)?.as_number().ok_or_else(|| Failure::new(format!("The setting {name} is not a number.")))
}

/// The sentence of the limits of the history (`undo.limits`).
///
/// # Errors
/// When a setting of the undo history is not declared as Datardo is built with it.
pub fn limits_sentence(settings: &SettingsState) -> Result<String, Failure> {
    let operations = number_setting(settings, "datardo.undo.maxOperations")?;
    let days = number_setting(settings, "datardo.undo.maxDays")?;
    let documents = number_setting(settings, "datardo.undo.maxDocumentsPerOperation")?;
    Ok(format!(
        "The history keeps up to {} from the last {}, of up to {} each: older or larger writes aren't listed.",
        counted(operations, "write", None),
        counted(days, "day", None),
        counted(documents, "document", None)
    ))
}

/// Why the writes through a connection are not recorded; `None` when they are.
#[must_use]
pub fn not_recorded_why(connection: &ConnectionView) -> Option<&'static str> {
    if connection.saved.read_only {
        return Some("read-only");
    }
    if connection.saved.keeps_undo { None } else { Some("history off") }
}

/// The lines after the list: the limits, the history off, the connections whose writes are not recorded.
///
/// # Errors
/// When a setting of the undo history is not declared as Datardo is built with it.
pub fn history_notes(settings: &SettingsState, connections: &[&ConnectionView]) -> Result<Vec<String>, Failure> {
    let off: Vec<String> = connections
        .iter()
        .filter_map(|each| not_recorded_why(each).map(|why| format!("{} ({why})", each.saved.name)))
        .collect();
    let mut lines = vec![limits_sentence(settings)?];
    if setting(settings, "datardo.undo.enabled")?.as_bool() != Some(true) {
        lines.push("The undo history is off (setting datardo.undo.enabled): new writes aren't recorded.".to_owned());
    }
    if !off.is_empty() {
        lines.push(format!("Writes aren't recorded for: {}.", off.join(", ")));
    }
    Ok(lines)
}

/// `- orders:42 · hash · 1.2 KB · expires in 59 m`, `persistent`, or `- cart:7 · did not exist`.
#[must_use]
pub fn kept_key_line(kept: &KeptKey) -> String {
    if !kept.existed {
        return format!("- {} · did not exist", kept.key);
    }
    [
        format!("- {}", kept.key),
        kept.kind.clone().unwrap_or_else(|| "?".to_owned()),
        kept.bytes.map_or_else(|| "?".to_owned(), size_text),
        kept.ttl_ms
            .map_or_else(|| "persistent".to_owned(), |ttl| format!("expires in {}", short_duration(ttl / 1000.0))),
    ]
    .join(" · ")
}

/// What one operation kept, as it was before it.
///
/// # Errors
/// When `Date` cannot hold one of the operation's times.
#[allow(clippy::cast_precision_loss)]
pub fn kept_text(entry: &UndoEntry, reply: &UndoWriteReply) -> Result<String, Failure> {
    let keys = reply.keys.as_deref().unwrap_or_default();
    let documents = reply.documents.as_deref().unwrap_or_default();
    let shown = keys.len() + documents.len();
    let word = if entry.keys.is_none() { "document" } else { "key" };
    let mut lines = vec![
        entry_text(entry, true)?,
        format!(
            "{} recorded{}.",
            counted(reply.total, word, None),
            if reply.total > shown as f64 { format!(", the first {shown} shown") } else { String::new() }
        ),
    ];
    if !keys.is_empty() {
        lines.push(String::new());
        lines.push("Keys, as they were before (their values are kept but not returned):".to_owned());
        lines.extend(keys.iter().map(kept_key_line));
    }
    let updated: Vec<Json> = documents
        .iter()
        .filter(|each| !each.before.is_null() && !each.deleted)
        .map(|each| each.before.clone())
        .collect();
    let deleted: Vec<Json> = documents
        .iter()
        .filter(|each| !each.before.is_null() && each.deleted)
        .map(|each| each.before.clone())
        .collect();
    let inserted: Vec<String> =
        documents.iter().filter(|each| each.before.is_null()).map(|each| shell_text(Some(&each.id))).collect();
    if !updated.is_empty() {
        lines.push(String::new());
        lines.push("Updated, as they were before:".to_owned());
        lines.push(documents_text(&updated));
    }
    if !deleted.is_empty() {
        lines.push(String::new());
        lines.push("Deleted, as they were:".to_owned());
        lines.push(documents_text(&deleted));
    }
    if !inserted.is_empty() {
        lines.push(String::new());
        lines.push(format!("Inserted (only their _id is kept): {}", inserted.join(", ")));
    }
    Ok(lines.join("\n"))
}
