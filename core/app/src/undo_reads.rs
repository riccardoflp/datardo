//! Ported from `src/main/undo-reads.ts`
//!
//! The reads of the undo history the core answers, because it alone computes fingerprints (SHA-1 of a document's BSON
//! bytes and of a key's dump): `undo.keep`, what a write is about to change and the same documents or keys after it
//! (`undo.record`), and `undo.read-operation`, an operation's file and its documents or keys as they are now
//! (`undo.revert`, `undo.details`). The requests are those the features build; they go to the connection's client.

use crate::connections::thrown;
use datardo_engines::mongodb::bson_bytes;
use datardo_engines::{EngineError, EngineReply, Engines};
use datardo_features::undo::kept::key_fingerprint_of;
use datardo_features::undo::reads::keep::{
    AfterRead, BeforeRead, DocumentAfter, DocumentImage, ID_BATCH, KEEP_TIME_LIMIT_MS, KeepArgs, KeepDatabase,
    KeyAfter, KeyImageRead, after_requests, before_requests,
};
use datardo_features::undo::types::{
    KeyFingerprint, KeyImage, KeyName, bytes_of_base64, keeps_of, key_name_of, same_value_key,
};
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::{
    ConnectionRequest, EngineRequest, MongoRequest, RedisReply, RedisRequest, redis_command_bytes,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, JsonObject, to_json};
use datardo_shared::state::undo::{UndoEntry, UndoPlace};
use futures_util::future::try_join_all;
use serde_json::json;
use sha1::{Digest, Sha1};
use std::collections::HashMap;

/// The SHA-1 of bytes, in base64.
#[must_use]
pub fn sha1_of(bytes: &[u8]) -> String {
    key_name_of(&Sha1::digest(bytes))
}

fn fields(value: &Json) -> &JsonObject {
    crate::actions::fields(value)
}

fn id_of(document: &Json) -> Json {
    fields(document).get("_id").cloned().unwrap_or(Json::Null)
}

fn bson_of(document: &Json) -> Result<Vec<u8>, Thrown> {
    bson_bytes(document).map_err(|error| thrown(&error))
}

/// A document as read: its fingerprint and its BSON size.
fn measured(document: &Json) -> Result<(String, f64), Thrown> {
    let bytes = bson_of(document)?;
    #[allow(clippy::cast_precision_loss)]
    Ok((sha1_of(&bytes), bytes.len() as f64))
}

fn now() -> f64 {
    datardo_runner::ports::Clock::now(&datardo_runner::ports::SystemClock)
}

async fn documents_of(
    engines: &Engines,
    requests: &[ConnectionRequest],
    cancel: &CancellationToken,
) -> Result<Vec<Json>, Thrown> {
    let mut found = Vec::new();
    for request in requests {
        if let EngineReply::Mongo(Json::Array(documents)) =
            engines.send(request, cancel).await.map_err(|error| thrown(&error))?
        {
            found.extend(documents);
        }
    }
    Ok(found)
}

fn by_id(found: &[Json]) -> HashMap<String, &Json> {
    found.iter().map(|document| (same_value_key(&id_of(document)), document)).collect()
}

/// Documents before the write: those the filter matches, or each `_id` named, with `null` for one that is not there.
async fn documents_before(
    engines: &Engines,
    connection: &ConnectionId,
    keeps: &datardo_features::undo::types::Keeps,
    limit: f64,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let found = documents_of(engines, &before_requests(connection, keeps, limit), cancel).await?;
    let found_by_id = by_id(&found);
    let ids: Vec<Json> = match keeps {
        datardo_features::undo::types::Keeps::Ids { ids, .. } => ids.clone(),
        _ => found.iter().map(id_of).collect(),
    };
    let mut docs = Vec::new();
    for id in ids {
        let image = match found_by_id.get(&same_value_key(&id)) {
            None => {
                #[allow(clippy::cast_precision_loss)]
                let size = bson_of(&json!({ "_id": id }))?.len() as f64;
                DocumentImage { id, before: None, before_fingerprint: None, size }
            }
            Some(document) => {
                let (fingerprint, size) = measured(document)?;
                DocumentImage { id, before: Some((*document).clone()), before_fingerprint: Some(fingerprint), size }
            }
        };
        docs.push(image);
    }
    Ok(to_json(&BeforeRead::Documents { docs }))
}

/// The replies of commands on keys, `per_key` per key in order, in pipelines of [`ID_BATCH`] keys.
async fn key_replies(
    engines: &Engines,
    requests: &[ConnectionRequest],
    per_key: usize,
    cancel: &CancellationToken,
) -> Result<Vec<Vec<RedisReply>>, EngineError> {
    let mut replies = Vec::new();
    for batch in requests.chunks(ID_BATCH * per_key.max(1)) {
        let sent = try_join_all(batch.iter().map(|request| engines.send(request, cancel))).await?;
        for reply in sent {
            replies.push(match reply {
                EngineReply::Redis(RedisReply::Error { message, .. }) => return Err(EngineError::new(message)),
                EngineReply::Redis(reply) => reply,
                _ => RedisReply::Null,
            });
        }
    }
    Ok(replies.chunks(per_key.max(1)).map(<[RedisReply]>::to_vec).collect())
}

fn text_of(reply: Option<&RedisReply>) -> String {
    match reply {
        Some(RedisReply::Bytes(bytes)) => String::from_utf8_lossy(&bytes.0).into_owned(),
        Some(RedisReply::Number(number)) => datardo_shared::js::js_number_text(*number),
        Some(RedisReply::Bool(flag)) => flag.to_string(),
        Some(RedisReply::Null) | None => "null".to_owned(),
        Some(other) => to_json(other).to_string(),
    }
}

/// A key's image and fingerprint from its `DUMP`, `PTTL` (and `TYPE`); none when it does not exist.
fn key_read(replies: &[RedisReply], read_at: f64) -> Option<(KeyImage, KeyFingerprint)> {
    let Some(RedisReply::Bytes(dump)) = replies.first() else { return None };
    let expiry = match replies.get(1) {
        Some(RedisReply::Number(pttl)) => *pttl,
        _ => -1.0,
    };
    let found = key_fingerprint_of(&sha1_of(&dump.0), expiry, read_at);
    Some((KeyImage { dump: key_name_of(&dump.0), pttl: expiry, type_: text_of(replies.get(2)) }, found))
}

/// Keys before the write: `DUMP`, `PTTL` and `TYPE` of each; a `DUMP` the server refuses means none can be kept.
async fn keys_before(
    engines: &Engines,
    connection: &ConnectionId,
    keeps: &datardo_features::undo::types::Keeps,
    limit: f64,
    cancel: &CancellationToken,
) -> Json {
    let keys: &[KeyName] = match keeps {
        datardo_features::undo::types::Keeps::Keys { keys, .. } => keys,
        _ => &[],
    };
    let replies = match key_replies(engines, &before_requests(connection, keeps, limit), 3, cancel).await {
        Ok(replies) => replies,
        Err(error) => return to_json(&BeforeRead::Failed { error: error.message }),
    };
    let read_at = now();
    let keys = keys
        .iter()
        .enumerate()
        .map(|(index, key)| match key_read(replies.get(index).map_or(&[], Vec::as_slice), read_at) {
            None => KeyImageRead { key: key.clone(), before: None, before_fingerprint: None },
            Some((image, fingerprint)) => {
                KeyImageRead { key: key.clone(), before: Some(image), before_fingerprint: Some(fingerprint) }
            }
        })
        .collect();
    to_json(&BeforeRead::Keys { keys })
}

/// The same documents or keys after the write: the fingerprint of each, `null` for what no longer exists.
async fn read_after(engines: &Engines, args: &KeepArgs, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let KeepArgs::After { database, ids, keys, .. } = args else { return Ok(Json::Null) };
    let requests = after_requests(args);
    if let KeepDatabase::Number(_) = database {
        let replies = key_replies(engines, &requests, 2, cancel).await.map_err(|error| thrown(&error))?;
        let read_at = now();
        let keys = keys
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, key)| KeyAfter {
                key: key.clone(),
                after: key_read(replies.get(index).map_or(&[], Vec::as_slice), read_at).map(|(_, found)| found),
            })
            .collect();
        return Ok(to_json(&AfterRead::Keys { keys }));
    }
    let found = documents_of(engines, &requests, cancel).await?;
    let found_by_id = by_id(&found);
    let mut docs = Vec::new();
    for id in ids.as_deref().unwrap_or_default() {
        let after = match found_by_id.get(&same_value_key(id)) {
            None => None,
            Some(document) => Some(measured(document)?.0),
        };
        docs.push(DocumentAfter { id: id.clone(), after });
    }
    Ok(to_json(&AfterRead::Documents { docs }))
}

/// The arguments of the phase after the write, as the plan wrote them.
fn after_args_of(given: &JsonObject, connection: &str) -> KeepArgs {
    let database = match given.get("database") {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(Json::Number(number)) => KeepDatabase::Number(number.as_f64().unwrap_or_default() as u32),
        Some(Json::String(name)) => KeepDatabase::Name(name.clone()),
        _ => KeepDatabase::Name(String::new()),
    };
    let texts =
        |value: &Json| value.as_array().map(|all| all.iter().filter_map(Json::as_str).map(str::to_owned).collect());
    KeepArgs::After {
        connection: ConnectionId::from(connection),
        database,
        collection: given.get("collection").and_then(Json::as_str).map(str::to_owned),
        ids: given.get("ids").and_then(Json::as_array).cloned(),
        keys: given.get("keys").and_then(texts),
    }
}

/// `undo.keep`: what a write is about to change, or the fingerprints of the same documents or keys after it.
///
/// # Errors
/// *undo.keep needs a connection.*, *undo.keep needs what to keep.*, or the engine's error.
pub async fn keep(engines: &Engines, args: &Json, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let given = fields(args);
    let Some(connection) = given.get("connection").and_then(Json::as_str) else {
        return Err(Thrown::message("undo.keep needs a connection."));
    };
    if given.get("phase").and_then(Json::as_str) == Some("after") {
        return read_after(engines, &after_args_of(given, connection), cancel).await;
    }
    let Some(keeps) = given.get("keeps").and_then(keeps_of) else {
        return Err(Thrown::message("undo.keep needs what to keep."));
    };
    let limit = given.get("limit").and_then(Json::as_f64).unwrap_or(0.0);
    let connection = ConnectionId::from(connection);
    if matches!(keeps, datardo_features::undo::types::Keeps::Keys { .. }) {
        Ok(keys_before(engines, &connection, &keeps, limit, cancel).await)
    } else {
        documents_before(engines, &connection, &keeps, limit, cancel).await
    }
}

/// The documents of an operation as they are now, by `_id` in batches of [`ID_BATCH`]: each with its fingerprint.
async fn documents_now(
    engines: &Engines,
    entry: &UndoEntry,
    place: (&str, &str),
    ids: &[Json],
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let (database, collection) = place;
    let requests: Vec<ConnectionRequest> = ids
        .chunks(ID_BATCH)
        .map(|batch| ConnectionRequest {
            connection: entry.connection.clone(),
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
        .collect();
    let found = documents_of(engines, &requests, cancel).await?;
    let mut docs = Vec::new();
    for document in found {
        let fingerprint = measured(&document)?.0;
        docs.push(json!({ "id": id_of(&document), "document": document, "fingerprint": fingerprint }));
    }
    Ok(json!({ "docs": docs }))
}

/// The keys of an operation as they are now: `DUMP`, `PTTL` and `TYPE` of each; those that do not exist are left out.
async fn keys_now(
    engines: &Engines,
    entry: &UndoEntry,
    database: u32,
    keys: &[KeyName],
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let requests: Vec<ConnectionRequest> = keys
        .iter()
        .flat_map(|key| {
            ["DUMP", "PTTL", "TYPE"].into_iter().map(move |command| ConnectionRequest {
                connection: entry.connection.clone(),
                request: EngineRequest::Redis(RedisRequest {
                    time_limit_ms: Some(KEEP_TIME_LIMIT_MS),
                    ..redis_command_bytes(
                        database,
                        vec![Bytes::from_text(command), Bytes(bytes_of_base64(key).unwrap_or_default())],
                    )
                }),
            })
        })
        .collect();
    let replies = key_replies(engines, &requests, 3, cancel).await.map_err(|error| thrown(&error))?;
    let read_at = now();
    let keys: Vec<Json> = keys
        .iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let (image, fingerprint) = key_read(replies.get(index).map_or(&[], Vec::as_slice), read_at)?;
            Some(json!({ "key": key, "image": image, "fingerprint": fingerprint }))
        })
        .collect();
    Ok(json!({ "keys": keys }))
}

/// How the documents or keys of an operation's records are now.
///
/// # Errors
/// The engine's error.
pub async fn read_current(
    engines: &Engines,
    entry: &UndoEntry,
    records: &JsonObject,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let items: &[Json] =
        records.get("docs").or_else(|| records.get("keys")).and_then(Json::as_array).map_or(&[], Vec::as_slice);
    match &entry.place {
        UndoPlace::Mongodb { database, collection } => {
            let ids: Vec<Json> =
                items.iter().map(|each| fields(each).get("id").cloned().unwrap_or(Json::Null)).collect();
            documents_now(engines, entry, (database, collection), &ids, cancel).await
        }
        UndoPlace::Redis { database } => {
            let keys: Vec<KeyName> = items
                .iter()
                .filter_map(|each| fields(each).get("key").and_then(Json::as_str))
                .map(str::to_owned)
                .collect();
            keys_now(engines, entry, *database, &keys, cancel).await
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_fingerprints {
        use super::*;

        #[test]
        fn are_the_sha1_of_the_bytes_in_base64() {
            assert_eq!(sha1_of(b"abc"), "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=");
        }

        #[test]
        fn of_a_key_say_when_its_expiry_falls() {
            let replies = vec![
                RedisReply::Bytes(Bytes(b"dump".to_vec())),
                RedisReply::Number(5000.0),
                RedisReply::Bytes(Bytes::from_text("string")),
            ];
            let (image, fingerprint) = key_read(&replies, 1000.0).unwrap();
            assert_eq!(image.dump, "ZHVtcA==");
            assert_eq!(image.type_, "string");
            assert_eq!(fingerprint.expires_at, Some(6000.0));
            assert!(key_read(&[RedisReply::Null], 0.0).is_none());
        }
    }

    mod the_arguments_after {
        use super::*;

        #[test]
        fn read_a_redis_database_by_its_number_and_a_mongodb_one_by_its_name() {
            let keys = json!({ "phase": "after", "connection": "c", "database": 2, "keys": ["YQ=="] });
            let after = after_args_of(fields(&keys), "c");
            assert!(matches!(after, KeepArgs::After { database: KeepDatabase::Number(2), .. }));
            let docs =
                json!({ "phase": "after", "connection": "c", "database": "shop", "collection": "orders", "ids": [1] });
            let after = after_args_of(fields(&docs), "c");
            assert_eq!(after_requests(&after).len(), 1);
        }
    }
}
