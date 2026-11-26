//! Ported from `src/features/undo/files/records.ts`
//! The content of an operation's file, `undo/<id>.json.gz`, before it is compressed: canonical Extended JSON,
//! `{ docs: [{ id, before, after }] }` for documents and `{ keys: [{ key, before, after }] }` for keys (`undo.record`).
//! The storage writes and reads it with its `version`; these functions turn it into records and back.

use crate::undo::types::{DocumentRecord, KeyFingerprint, KeyImage, KeyRecord, OperationRecords, fields_of, is_object};
use datardo_shared::json::{Json, to_json};
use serde_json::json;

/// The records as the file holds them.
#[must_use]
pub fn records_json(records: &OperationRecords) -> Json {
    match records {
        OperationRecords::Documents { docs } => json!({ "docs": to_json(docs) }),
        OperationRecords::Keys { keys } => json!({ "keys": to_json(keys) }),
    }
}

/// A key's image as read; none when it is not one.
#[must_use]
pub fn key_image_of(value: &Json) -> Option<KeyImage> {
    let fields = fields_of(value);
    Some(KeyImage {
        dump: fields.get("dump")?.as_str()?.to_owned(),
        pttl: fields.get("pttl")?.as_f64()?,
        type_: fields.get("type")?.as_str()?.to_owned(),
    })
}

/// A key's fingerprint as read; none when it is not one.
#[must_use]
pub fn key_fingerprint_from(value: &Json) -> Option<KeyFingerprint> {
    let fields = fields_of(value);
    let sha1 = fields.get("sha1")?.as_str()?.to_owned();
    let expires_at = match fields.get("expiresAt")? {
        Json::Null => None,
        Json::Number(number) => Some(number.as_f64()?),
        _ => return None,
    };
    Some(KeyFingerprint { sha1, expires_at })
}

/// A value that may be `null` or missing: `None` for both, as `?? null` reads them.
pub(crate) fn present(value: Option<&Json>) -> Option<&Json> {
    value.filter(|value| !value.is_null())
}

fn document_record_of(value: &Json) -> Option<DocumentRecord> {
    if !is_object(value) {
        return None;
    }
    let fields = fields_of(value);
    Some(DocumentRecord {
        id: fields.get("id")?.clone(),
        before: present(fields.get("before")).cloned(),
        after: fields.get("after").and_then(Json::as_str).map(str::to_owned),
    })
}

fn key_record_of(value: &Json) -> Option<KeyRecord> {
    let fields = fields_of(value);
    Some(KeyRecord {
        key: fields.get("key")?.as_str()?.to_owned(),
        before: fields.get("before").and_then(key_image_of),
        after: fields.get("after").and_then(key_fingerprint_from),
    })
}

/// The items of a list that read as `T`; none when the value is not a list.
pub(crate) fn list_of<T>(value: Option<&Json>, read: impl Fn(&Json) -> Option<T>) -> Vec<T> {
    value.and_then(Json::as_array).map(|items| items.iter().filter_map(read).collect()).unwrap_or_default()
}

/// The records of a file's content; none when it holds neither documents nor keys.
#[must_use]
pub fn records_of(value: &Json) -> Option<OperationRecords> {
    let fields = fields_of(value);
    if fields.get("docs").is_some_and(Json::is_array) {
        return Some(OperationRecords::Documents { docs: list_of(fields.get("docs"), document_record_of) });
    }
    if fields.get("keys").is_some_and(Json::is_array) {
        return Some(OperationRecords::Keys { keys: list_of(fields.get("keys"), key_record_of) });
    }
    None
}

/// How many documents or keys the records hold.
#[must_use]
pub fn record_count(records: &OperationRecords) -> usize {
    match records {
        OperationRecords::Documents { docs } => docs.len(),
        OperationRecords::Keys { keys } => keys.len(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_records_as_the_file_holds_them_and_reads_them_back() {
        let file = json!({
            "docs": [
                { "id": 1, "before": { "_id": 1, "status": "a" }, "after": "sha-b" },
                { "id": 2, "before": null, "after": null },
            ],
        });
        let records = records_of(&file).unwrap();
        assert_eq!(record_count(&records), 2);
        assert_eq!(records_json(&records), file);
        let keys = json!({
            "keys": [{
                "key": "b3JkZXJzOjQy",
                "before": { "dump": "AAEC", "pttl": -1, "type": "string" },
                "after": { "sha1": "a", "expiresAt": 1000 },
            }],
        });
        assert_eq!(records_json(&records_of(&keys).unwrap()), keys);
        assert_eq!(records_of(&json!({ "other": [] })), None);
    }
}
