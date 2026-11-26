//! Ported from `src/features/undo/reads/keep.ts`
//! The reads of `undo.record` (its **Reads** line, with no card of its own): what a write is about to change, before
//! the steps, and the fingerprints of the same documents or keys after them. The requests are built here; the main
//! process sends them (app action `undo.keep`), computes the fingerprints and sizes it alone can compute (SHA-1 of
//! BSON bytes and of dumps), and answers in the shapes [`before_read_of`] and [`after_read_of`] read.

use crate::undo::files::records::{key_fingerprint_from, key_image_of, list_of, present};
use crate::undo::types::{
    Fingerprint, Keeps, KeyFingerprint, KeyImage, KeyName, bytes_of_base64, fields_of, is_object,
};
use datardo_shared::engine_request::{
    ConnectionRequest, EngineRequest, MongoRequest, RedisRequest, redis_command_bytes,
};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use serde::Serialize;
use serde_json::json;

/// The identifier of the read, which the runner and the main process answer.
pub const KEEP_READ: &str = "undo.keep";

/// Documents are read by `_id` in batches of 1,000.
pub const ID_BATCH: usize = 1000;

/// How long each read may take, in milliseconds (R9.2; Datardo's choice).
pub const KEEP_TIME_LIMIT_MS: u64 = 60_000;

/// A document as read before the write: as stored, its fingerprint, and its BSON size.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentImage {
    /// Its `_id`.
    pub id: Json,
    /// As stored; `null` when it did not exist.
    pub before: Option<Json>,
    /// Its fingerprint; `null` when it did not exist.
    pub before_fingerprint: Option<Fingerprint>,
    /// The BSON size of the document, or of `{ _id }` for one that did not exist.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
}

/// A key as read before the write: its dump, `PTTL` and `TYPE`, and its fingerprint; `null` when it did not exist.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyImageRead {
    /// Its name.
    pub key: KeyName,
    /// Its image; `null` when it did not exist.
    pub before: Option<KeyImage>,
    /// Its fingerprint; `null` when it did not exist.
    pub before_fingerprint: Option<KeyFingerprint>,
}

/// What was read before the write, or why it could not be (a `DUMP` refused).
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BeforeRead {
    /// Documents.
    Documents {
        /// The documents.
        docs: Vec<DocumentImage>,
    },
    /// Keys.
    Keys {
        /// The keys.
        keys: Vec<KeyImageRead>,
    },
    /// The read failed.
    Failed {
        /// Why.
        error: String,
    },
}

/// A document read after the write.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DocumentAfter {
    /// Its `_id`.
    pub id: Json,
    /// Its fingerprint; `null` when it no longer exists.
    pub after: Option<Fingerprint>,
}

/// A key read after the write.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct KeyAfter {
    /// Its name.
    pub key: KeyName,
    /// Its fingerprint; `null` when it no longer exists.
    pub after: Option<KeyFingerprint>,
}

/// The fingerprints read after the write; `null` for what no longer exists.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AfterRead {
    /// Documents.
    Documents {
        /// The documents.
        docs: Vec<DocumentAfter>,
    },
    /// Keys.
    Keys {
        /// The keys.
        keys: Vec<KeyAfter>,
    },
}

/// The database of what is read again after the write: a MongoDB database's name, or a Redis database's number.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(untagged)]
pub enum KeepDatabase {
    /// A MongoDB database.
    Name(String),
    /// A Redis database.
    Number(u32),
}

/// What the read is asked: before the steps, what `keeps` names; after them, the same documents or keys again.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub enum KeepArgs {
    /// Before the steps.
    Before {
        /// The connection.
        connection: ConnectionId,
        /// What to keep.
        keeps: Keeps,
        /// The most documents read.
        #[serde(serialize_with = "serialize_js_number")]
        limit: f64,
    },
    /// After the steps.
    After {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: KeepDatabase,
        /// The collection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collection: Option<String>,
        /// The `_id`s.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ids: Option<Vec<Json>>,
        /// The keys.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keys: Option<Vec<KeyName>>,
    },
}

/// The read of `undo.record`, answered by the main process.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: KEEP_READ.to_owned(), args: args.clone() }))
}

/// What the main process answered, as the plan of `undo.record` reads it: a [`BeforeRead`] or an [`AfterRead`] as
/// JSON, or `null` when the answer is not one.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let reply = replies.first().map_or(Json::Null, Reply::to_json);
    Ok(if fields_of(args).get("phase").and_then(Json::as_str) == Some("after") {
        after_read_of(&reply).map_or(Json::Null, |read| to_json(&read))
    } else {
        before_read_of(&reply).map_or(Json::Null, |read| to_json(&read))
    })
}

/// The read `undo.keep`, which the runner starts for `undo.record`.
pub const KEEP: ReadFeature = ReadFeature { id: "undo.keep", request, parse, after: None };

fn find_by_ids(connection: &ConnectionId, database: &str, collection: &str, ids: &[Json]) -> Vec<ConnectionRequest> {
    ids.chunks(ID_BATCH)
        .map(|batch| ConnectionRequest {
            connection: connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: database.to_owned(),
                collection: Some(collection.to_owned()),
                method: "find".to_owned(),
                arguments: vec![json!({ "_id": { "$in": batch } })],
                limit: None,
                time_limit_ms: Some(KEEP_TIME_LIMIT_MS),
                session: None,
            }),
        })
        .collect()
}

fn key_requests(
    connection: &ConnectionId,
    database: u32,
    keys: &[KeyName],
    commands: &[&str],
) -> Vec<ConnectionRequest> {
    keys.iter()
        .flat_map(|key| {
            commands.iter().map(move |command| ConnectionRequest {
                connection: connection.clone(),
                request: EngineRequest::Redis(RedisRequest {
                    time_limit_ms: Some(KEEP_TIME_LIMIT_MS),
                    ..redis_command_bytes(
                        database,
                        vec![Bytes::from_text(command), Bytes(bytes_of_base64(key).unwrap_or_default())],
                    )
                }),
            })
        })
        .collect()
}

/// The requests that read what a write is about to change: `db.orders.find(<filter>)` with at most `limit` documents,
/// `db.orders.find({ _id: { $in: [<1,000 ids>] } })` in batches, nothing for the `_id`s the steps insert, and `DUMP`,
/// `PTTL` and `TYPE` of each key (sent in pipelines of 1,000 keys).
#[must_use]
pub fn before_requests(connection: &ConnectionId, keeps: &Keeps, limit: f64) -> Vec<ConnectionRequest> {
    match keeps {
        Keeps::Filter { database, collection, filter, .. } => vec![ConnectionRequest {
            connection: connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: database.clone(),
                collection: Some(collection.clone()),
                method: "find".to_owned(),
                arguments: vec![filter.clone()],
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                limit: Some(limit.max(0.0) as u64),
                time_limit_ms: Some(KEEP_TIME_LIMIT_MS),
                session: None,
            }),
        }],
        Keeps::Ids { database, collection, ids } => find_by_ids(connection, database, collection, ids),
        Keeps::Keys { database, keys } => key_requests(connection, *database, keys, &["DUMP", "PTTL", "TYPE"]),
        Keeps::Inserted { .. } | Keeps::Images { .. } => vec![],
    }
}

/// The requests that read the same documents by `_id`, or the same keys with `DUMP` and `PTTL`, after the write; none
/// for arguments of the phase before.
#[must_use]
pub fn after_requests(args: &KeepArgs) -> Vec<ConnectionRequest> {
    let KeepArgs::After { connection, database, collection, ids, keys } = args else {
        return vec![];
    };
    match database {
        KeepDatabase::Number(database) => {
            key_requests(connection, *database, keys.as_deref().unwrap_or_default(), &["DUMP", "PTTL"])
        }
        KeepDatabase::Name(database) => find_by_ids(
            connection,
            database,
            collection.as_deref().unwrap_or_default(),
            ids.as_deref().unwrap_or_default(),
        ),
    }
}

fn document_image_of(value: &Json) -> Option<DocumentImage> {
    if !is_object(value) {
        return None;
    }
    let fields = fields_of(value);
    let id = fields.get("id")?.clone();
    let size = fields.get("size")?.as_f64()?;
    let before = present(fields.get("before")).cloned();
    let known = fields.get("beforeFingerprint").and_then(Json::as_str);
    Some(DocumentImage {
        id,
        before_fingerprint: if before.is_none() { None } else { known.map(str::to_owned) },
        before,
        size,
    })
}

fn key_image_read_of(value: &Json) -> Option<KeyImageRead> {
    let fields = fields_of(value);
    let key = fields.get("key")?.as_str()?.to_owned();
    let before = fields.get("before").and_then(key_image_of);
    let before_fingerprint =
        if before.is_none() { None } else { fields.get("beforeFingerprint").and_then(key_fingerprint_from) };
    Some(KeyImageRead { key, before, before_fingerprint })
}

/// What was read before the write; none when the answer is not one.
#[must_use]
pub fn before_read_of(value: &Json) -> Option<BeforeRead> {
    let fields = fields_of(value);
    match fields.get("kind").and_then(Json::as_str) {
        Some("documents") => Some(BeforeRead::Documents { docs: list_of(fields.get("docs"), document_image_of) }),
        Some("keys") => Some(BeforeRead::Keys { keys: list_of(fields.get("keys"), key_image_read_of) }),
        Some("failed") => Some(BeforeRead::Failed {
            error: fields.get("error").and_then(Json::as_str).unwrap_or_default().to_owned(),
        }),
        _ => None,
    }
}

/// The fingerprints read after the write; none when the answer is not one.
#[must_use]
pub fn after_read_of(value: &Json) -> Option<AfterRead> {
    let fields = fields_of(value);
    match fields.get("kind").and_then(Json::as_str) {
        Some("documents") => Some(AfterRead::Documents {
            docs: list_of(fields.get("docs"), |item| {
                let each = fields_of(item);
                Some(DocumentAfter {
                    id: each.get("id")?.clone(),
                    after: each.get("after").and_then(Json::as_str).map(str::to_owned),
                })
            }),
        }),
        Some("keys") => Some(AfterRead::Keys {
            keys: list_of(fields.get("keys"), |item| {
                let each = fields_of(item);
                Some(KeyAfter {
                    key: each.get("key")?.as_str()?.to_owned(),
                    after: each.get("after").and_then(key_fingerprint_from),
                })
            }),
        }),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ids_in_batches_of_1000() {
        let ids: Vec<Json> = (0..2500).map(|index| json!(index)).collect();
        let keeps = Keeps::Ids { database: "shop".into(), collection: "orders".into(), ids };
        let requests = before_requests(&ConnectionId::from("c-local"), &keeps, 10_001.0);
        assert_eq!(requests.len(), 3);
        assert_eq!(to_json(&requests[0].request)["arguments"][0]["_id"]["$in"].as_array().map(Vec::len), Some(1000));
        assert_eq!(to_json(&requests[0].request)["timeLimitMs"], json!(60_000));
    }

    #[test]
    fn reads_back_what_it_writes() {
        let before = json!({
            "kind": "documents",
            "docs": [
                { "id": 1, "before": { "_id": 1 }, "beforeFingerprint": "a", "size": 22 },
                { "id": 2, "before": null, "beforeFingerprint": "ignored", "size": 22 },
            ],
        });
        assert_eq!(
            to_json(&before_read_of(&before).unwrap()),
            json!({
                "kind": "documents",
                "docs": [
                    { "id": 1, "before": { "_id": 1 }, "beforeFingerprint": "a", "size": 22 },
                    { "id": 2, "before": null, "beforeFingerprint": null, "size": 22 },
                ],
            })
        );
        let after = json!({ "kind": "keys", "keys": [{ "key": "a2V5", "after": { "sha1": "x", "expiresAt": null } }] });
        assert_eq!(to_json(&after_read_of(&after).unwrap()), after);
        assert_eq!(parse(&[Reply::App(after.clone())], &json!({ "phase": "after" })).unwrap(), after);
        assert_eq!(parse(&[Reply::App(json!({}))], &json!({ "phase": "before" })).unwrap(), Json::Null);
    }
}
