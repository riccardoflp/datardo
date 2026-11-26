//! Ported from `src/features/undo/reads/operation.ts`
//! The read of `undo.revert` and `undo.details` (their **Reads** lines, with no card of its own): an operation's file,
//! and its documents or keys as they are now. The main process answers it (app action `undo.read-operation`): it
//! reads and unzips the file, reads the documents by `_id` (batches of 1,000) or the keys with `DUMP`, `PTTL` and
//! `TYPE`, and computes their fingerprints.

use crate::undo::changed_since::{Current, DocumentNow, KeyNow};
use crate::undo::files::records::{key_fingerprint_from, key_image_of, list_of, record_count, records_of};
use crate::undo::types::{OperationId, OperationRecords, fields_of, is_object};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use serde::Serialize;
use serde_json::json;

/// The identifier of the read, which the main process answers.
pub const OPERATION_READ: &str = "undo.read-operation";

/// What the read gives: the records (all, or the first `first`), how many there are, and how they are now.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum OperationRead {
    /// The file was read.
    Read {
        /// The records.
        records: OperationRecords,
        /// How many there are.
        #[serde(serialize_with = "serialize_js_number")]
        total: f64,
        /// How they are now.
        current: Current,
    },
    /// The file is missing.
    Missing,
}

/// The arguments of the read: the operation, and how many of its documents or keys to read (all when absent).
#[must_use]
pub fn operation_args(operation: &OperationId, first: Option<f64>) -> Json {
    match first {
        None => json!({ "operation": operation }),
        Some(first) => json!({ "operation": operation, "first": js_number(first) }),
    }
}

/// The read, answered by the main process.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: OPERATION_READ.to_owned(), args: args.clone() }))
}

/// What the main process answered, as an [`OperationRead`] in JSON; `null` when it is not one.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    Ok(operation_read_of(&reply).map_or(Json::Null, |read| to_json(&read)))
}

/// The read `undo.read-operation`.
pub const OPERATION: ReadFeature = ReadFeature { id: "undo.read-operation", request, parse, after: None };

fn document_now_of(value: &Json) -> Option<DocumentNow> {
    if !is_object(value) {
        return None;
    }
    let fields = fields_of(value);
    let id = fields.get("id")?.clone();
    let fingerprint = fields.get("fingerprint")?.as_str()?.to_owned();
    Some(DocumentNow { id, document: fields.get("document").cloned().unwrap_or(Json::Null), fingerprint })
}

fn key_now_of(value: &Json) -> Option<KeyNow> {
    let fields = fields_of(value);
    let image = key_image_of(fields.get("image")?)?;
    let fingerprint = key_fingerprint_from(fields.get("fingerprint")?)?;
    Some(KeyNow { key: fields.get("key")?.as_str()?.to_owned(), image, fingerprint })
}

/// The documents or keys as they are now; those that do not exist are not listed.
#[must_use]
pub fn current_of(value: &Json) -> Option<Current> {
    let fields = fields_of(value);
    if fields.get("docs").is_some_and(Json::is_array) {
        return Some(Current::Documents { docs: list_of(fields.get("docs"), document_now_of) });
    }
    if fields.get("keys").is_some_and(Json::is_array) {
        return Some(Current::Keys { keys: list_of(fields.get("keys"), key_now_of) });
    }
    None
}

/// The answer of the read; none when it is not one.
#[must_use]
pub fn operation_read_of(value: &Json) -> Option<OperationRead> {
    let fields = fields_of(value);
    if fields.get("kind").and_then(Json::as_str) == Some("missing") {
        return Some(OperationRead::Missing);
    }
    let records = records_of(fields.get("records").unwrap_or(&Json::Null))?;
    let current = current_of(fields.get("current").unwrap_or(&Json::Null))?;
    #[allow(clippy::cast_precision_loss)]
    let total = fields.get("total").and_then(Json::as_f64).unwrap_or_else(|| record_count(&records) as f64);
    Some(OperationRead::Read { records, total, current })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_records_their_count_and_how_they_are_now() {
        let answer = json!({
            "kind": "read",
            "records": { "docs": [{ "id": 1, "before": { "_id": 1 }, "after": "a" }] },
            "current": { "docs": [{ "id": 1, "document": { "_id": 1, "v": 2 }, "fingerprint": "b" }] },
        });
        assert_eq!(
            to_json(&operation_read_of(&answer).unwrap()),
            json!({
                "kind": "read",
                "records": { "kind": "documents", "docs": [{ "id": 1, "before": { "_id": 1 }, "after": "a" }] },
                "total": 1,
                "current": { "kind": "documents", "docs": [{ "id": 1, "document": { "_id": 1, "v": 2 }, "fingerprint": "b" }] },
            })
        );
        assert_eq!(operation_read_of(&json!({ "kind": "missing" })), Some(OperationRead::Missing));
        assert_eq!(operation_read_of(&json!({ "records": {} })), None);
        assert_eq!(
            operation_args(&OperationId::from("op-1"), Some(100.0)),
            json!({ "operation": "op-1", "first": 100 })
        );
    }
}
