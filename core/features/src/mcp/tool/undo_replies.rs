//! Ported from `src/features/mcp/tool/undo-replies.ts`
//! The replies of the app actions `mcp.undo-history` and `mcp.undo-write` (`mcp.debugging-tools`), made by the main
//! process from what the undo history holds: the operations of the state (`undo/index.json`), and the content of one
//! operation's file (`undo/<id>.json.gz`: `{ docs: [{ id, before, after }] }` or `{ keys: [{ key, before, after }] }`,
//! as `undo.record` writes it). The values of keys stay in the file: only their name, type, size and expiry are given.

use super::redis::key_text;
use super::undo_writes::{KeptDocument, KeptKey, UndoEntry, UndoHistoryReply, UndoWriteReply};
use crate::undo::types::bytes_of_base64;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Failure;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::undo::{UndoEntry as StoredEntry, UndoPlace};
use std::cmp::Ordering;

/// The bytes of a text in base64, or the error `atob` throws.
fn bytes_of(base64: &str) -> Result<Vec<u8>, Failure> {
    bytes_of_base64(base64).ok_or_else(|| Failure::new("Invalid character"))
}

/// One operation as the tools read it: the connection named as it is now, else as it was when recorded.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn undo_entry_of(stored: &StoredEntry, connections: &[ConnectionView]) -> UndoEntry {
    let name = connections
        .iter()
        .find(|each| each.saved.id == stored.connection)
        .map_or_else(|| stored.connection_name.clone(), |each| each.saved.name.clone());
    let mut entry = UndoEntry {
        id: stored.id.as_str().to_owned(),
        at: stored.time,
        connection: stored.connection.as_str().to_owned(),
        connection_name: name,
        title: stored.title.clone(),
        redis_database: None,
        keys: None,
        database: None,
        collection: None,
        inserted: None,
        updated: None,
        deleted: None,
        undone_at: stored.undone,
        undo_of: stored.undo_of.as_ref().map(|id| id.as_str().to_owned()),
    };
    match &stored.place {
        UndoPlace::Redis { database } => {
            entry.redis_database = Some(f64::from(*database));
            entry.keys = Some((stored.inserted + stored.updated + stored.deleted) as f64);
        }
        UndoPlace::Mongodb { database, collection } => {
            entry.database = Some(database.clone());
            entry.collection = Some(collection.clone());
            entry.inserted = Some(stored.inserted as f64);
            entry.updated = Some(stored.updated as f64);
            entry.deleted = Some(stored.deleted as f64);
        }
    }
    entry
}

/// The reply of `mcp.undo-history`: every operation, newest first; the newest `limit` when it is more than 0.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn undo_history_reply(
    entries: &[StoredEntry],
    connections: &[ConnectionView],
    limit: Option<f64>,
) -> UndoHistoryReply {
    let mut sorted: Vec<&StoredEntry> = entries.iter().collect();
    sorted.sort_by(|one, other| (other.time - one.time).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
    let kept = match limit {
        Some(limit) if limit > 0.0 => sorted.into_iter().take(limit.trunc() as usize).collect::<Vec<_>>(),
        _ => sorted,
    };
    UndoHistoryReply {
        total: entries.len(),
        entries: kept.into_iter().map(|each| undo_entry_of(each, connections)).collect(),
    }
}

fn fields_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

fn kept_document(record: &JsonObject) -> KeptDocument {
    let before = record.get("before").cloned().unwrap_or(Json::Null);
    let deleted = !before.is_null() && record.get("after") == Some(&Json::Null);
    KeptDocument { id: record.get("id").cloned().unwrap_or(Json::Null), before, deleted }
}

#[allow(clippy::cast_precision_loss)]
fn kept_key(record: &JsonObject) -> Result<KeptKey, Failure> {
    let name = match record.get("key") {
        Some(Json::String(key)) => key_text(&bytes_of(key)?),
        _ => "?".to_owned(),
    };
    let Some(before) = fields_of(record.get("before")) else {
        return Ok(KeptKey { key: name, existed: false, kind: None, bytes: None, ttl_ms: None });
    };
    let bytes = match before.get("dump") {
        Some(Json::String(dump)) => Some(bytes_of(dump)?.len() as f64),
        _ => None,
    };
    Ok(KeptKey {
        key: name,
        existed: true,
        kind: before.get("type").and_then(Json::as_str).map(str::to_owned),
        bytes,
        ttl_ms: before.get("pttl").and_then(Json::as_f64).filter(|pttl| *pttl > 0.0),
    })
}

/// The reply of `mcp.undo-write`: the first `limit` documents or keys an operation kept, and how many it kept.
///
/// # Errors
/// When a key's name or dump is not base64 (`atob` throws in TypeScript).
#[allow(clippy::cast_precision_loss)]
pub fn undo_write_reply(content: &JsonObject, limit: usize) -> Result<UndoWriteReply, Failure> {
    let empty = JsonObject::new();
    let records = |list: Option<&Json>| -> Vec<JsonObject> {
        list.and_then(Json::as_array)
            .map(|items| items.iter().map(|each| fields_of(Some(each)).unwrap_or(&empty).clone()).collect())
            .unwrap_or_default()
    };
    if content.contains_key("keys") {
        let keys = records(content.get("keys"));
        let kept = keys.iter().take(limit).map(kept_key).collect::<Result<Vec<_>, _>>()?;
        return Ok(UndoWriteReply { total: keys.len() as f64, documents: None, keys: Some(kept) });
    }
    let documents = records(content.get("docs"));
    Ok(UndoWriteReply {
        total: documents.len() as f64,
        documents: Some(documents.iter().take(limit).map(kept_document).collect()),
        keys: None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_debugging_tools {
        use super::super::*;
        use crate::mcp::testing::{cache, local};
        use serde_json::json;

        fn entry(id: &str, time: f64, more: &Json) -> StoredEntry {
            let mut value = json!({
                "id": id,
                "time": time,
                "connection": local().saved.id.as_str(),
                "connectionName": "Old name",
                "title": "Delete document",
                "inserted": 0,
                "updated": 0,
                "deleted": 1,
                "size": 100,
                "engine": "mongodb",
                "database": "shop",
                "collection": "orders",
            });
            if let (Some(value), Some(more)) = (value.as_object_mut(), more.as_object()) {
                value.extend(more.clone());
                if value.get("engine") == Some(&json!("redis")) {
                    value.remove("collection");
                }
            }
            serde_json::from_value(value).unwrap()
        }

        fn object(value: Json) -> JsonObject {
            value.as_object().cloned().unwrap()
        }

        #[test]
        fn gives_the_operations_newest_first_the_connection_by_its_name_now_and_the_total() {
            let reply = undo_history_reply(
                &[
                    entry("a", 1000.0, &json!({})),
                    entry("b", 3000.0, &json!({ "undone": 4000 })),
                    entry(
                        "c",
                        2000.0,
                        &json!({
                            "engine": "redis",
                            "database": 3,
                            "connection": cache().saved.id.as_str(),
                            "inserted": 1,
                            "updated": 1,
                            "deleted": 0,
                        }),
                    ),
                    entry("d", 500.0, &json!({ "connection": "c-gone" })),
                ],
                &[local(), cache()],
                Some(3.0),
            );
            assert_eq!(reply.total, 4);
            assert_eq!(reply.entries.iter().map(|each| each.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
            let first = serde_json::to_value(&reply.entries[0]).unwrap();
            assert_eq!(first["connectionName"], json!(local().saved.name));
            assert_eq!(first["undoneAt"], json!(4000));
            assert_eq!(first["collection"], json!("orders"));
            let second = serde_json::to_value(&reply.entries[1]).unwrap();
            assert_eq!(second["connectionName"], json!(cache().saved.name));
            assert_eq!(second["redisDatabase"], json!(3));
            assert_eq!(second["keys"], json!(2));
            let gone = undo_history_reply(&[entry("d", 500.0, &json!({ "connection": "c-gone" }))], &[], None);
            assert_eq!(gone.entries[0].connection_name, "Old name");
        }

        #[test]
        fn gives_the_documents_an_operation_kept_deleted_or_not_up_to_the_limit() {
            let reply = undo_write_reply(
                &object(json!({
                    "docs": [
                        { "id": 1, "before": { "_id": 1, "a": 1 }, "after": null },
                        { "id": 2, "before": { "_id": 2 }, "after": { "_id": 2, "b": 1 } },
                        { "id": 3, "before": null, "after": { "_id": 3 } },
                    ],
                })),
                2,
            )
            .unwrap();
            assert_eq!(
                serde_json::to_value(&reply).unwrap(),
                json!({
                    "total": 3,
                    "documents": [
                        { "id": 1, "before": { "_id": 1, "a": 1 }, "deleted": true },
                        { "id": 2, "before": { "_id": 2 }, "deleted": false },
                    ],
                })
            );
        }

        #[test]
        fn gives_the_keys_an_operation_kept_by_name_type_size_and_expiry_never_their_values() {
            let reply = undo_write_reply(
                &object(json!({
                    "keys": [
                        {
                            "key": "b3JkZXJzOjQy",
                            "before": { "type": "hash", "dump": "c2VjcmV0LWR1bXAtdmFsdWU=", "pttl": 5000 },
                            "after": null,
                        },
                        { "key": "ZnJlc2g=", "before": null, "after": { "type": "string" } },
                    ],
                })),
                20,
            )
            .unwrap();
            let written = serde_json::to_value(&reply).unwrap();
            assert_eq!(
                written,
                json!({
                    "total": 2,
                    "keys": [
                        { "key": "orders:42", "existed": true, "type": "hash", "bytes": 17, "ttlMs": 5000 },
                        { "key": "fresh", "existed": false },
                    ],
                })
            );
            assert!(!serde_json::to_string(&written).unwrap().contains("secret"));
        }
    }
}
