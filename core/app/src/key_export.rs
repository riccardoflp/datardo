//! Ported from `src/main/key-export.ts`
//!
//! The writer of `key.export`: reads each key a page at a time with the commands `key/export` builds, writes the lines
//! of `key.export-text` beside the chosen file as `<file>.part`, and renames it once complete. A cancel, or a failure,
//! deletes the part written. The keys are read through the connection's client, in the database of the export;
//! nothing is written to the deployment.

use crate::files::io_thrown;
use crate::key_scans::SendRedis;
use datardo_features::key::export::{
    ReadExpiry, ValueReading, after_value_reply, dump_instead, expires_at_of_reply, exported_text, head_commands,
    next_value_command, start_reading,
};
use datardo_features::key::export_text::{ExportedKey, export_text};
use datardo_features::key::scan::scan_call;
use datardo_features::key::text::export as export_text_of;
use datardo_features::key::types::{KeyName, bytes_of_hex, fields_of, word_of};
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::RedisReply;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// The writer of the file of `key.export`.
pub const KEY_EXPORT_WRITER: &str = "key.export";

/// What the export is made with: the keys of a database, the server's version, the file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyExport {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: u32,
    /// The names of the keys.
    pub names: Vec<KeyName>,
    /// The server's version.
    pub redis_version: String,
    /// The file.
    pub path: PathBuf,
}

/// What the export did: the keys written of those asked, and whether a stream had consumer groups.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyExported {
    /// The keys written.
    pub exported: usize,
    /// The keys asked.
    pub asked: usize,
    /// Whether a stream had consumer groups.
    pub groups: bool,
    /// The notification it ends with: *Exported 1,832 keys to …* and, when it applies, the line on consumer groups.
    pub message: String,
}

/// The export of a file step's arguments: `{ connection, database, keys, redisVersion }`.
#[must_use]
pub fn key_export_of(path: &Path, args: &Json) -> KeyExport {
    let fields = fields_of(Some(args));
    let names = match fields.get("keys") {
        Some(Json::Array(keys)) => keys.iter().filter_map(Json::as_str).filter_map(bytes_of_hex).collect(),
        _ => Vec::new(),
    };
    KeyExport {
        connection: ConnectionId::from(fields.get("connection").and_then(Json::as_str).unwrap_or("")),
        database: fields
            .get("database")
            .and_then(Json::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .unwrap_or(0),
        names,
        redis_version: fields.get("redisVersion").and_then(Json::as_str).unwrap_or("6.2").to_owned(),
        path: path.to_path_buf(),
    }
}

/// Sends the commands of one export.
struct Sender<'a> {
    send: &'a SendRedis,
    asked: &'a KeyExport,
    cancel: &'a CancellationToken,
}

impl Sender<'_> {
    async fn send(&self, words: Vec<Bytes>) -> Result<RedisReply, Thrown> {
        (self.send)(scan_call(&self.asked.connection, self.asked.database, words), self.cancel.clone()).await
    }
}

fn cancelled(cancel: &CancellationToken) -> Result<(), Thrown> {
    if cancel.is_cancelled() { Err(Thrown::cancelled()) } else { Ok(()) }
}

async fn read_value(sender: &Sender<'_>, first: ValueReading) -> Result<ValueReading, Thrown> {
    let mut reading = first;
    loop {
        cancelled(sender.cancel)?;
        let Some(command) = next_value_command(&reading) else {
            match dump_instead(&reading) {
                Some(instead) => {
                    reading = instead;
                    continue;
                }
                None => return Ok(reading),
            }
        };
        reading = after_value_reply(&reading, &sender.send(command).await?);
    }
}

/// The lines of one key, or `None` when it no longer exists; with whether it is a stream with consumer groups.
async fn lines_of_key(
    sender: &Sender<'_>,
    name: &KeyName,
    read_at: f64,
) -> Result<Option<(Vec<String>, bool)>, Thrown> {
    let version = sender.asked.redis_version.as_str();
    let mut head = head_commands(name.as_slice(), version).into_iter();
    let (type_command, expiry_command) = (head.next().unwrap_or_default(), head.next().unwrap_or_default());
    let (type_reply, expiry_reply) = tokio::join!(sender.send(type_command), sender.send(expiry_command));
    let type_ = word_of(Some(&type_reply?)).unwrap_or_else(|| "none".to_owned());
    let expires_at = expires_at_of_reply(&expiry_reply?, version, read_at);
    if type_ == "none" || expires_at == ReadExpiry::Gone {
        return Ok(None);
    }
    let reading = read_value(sender, start_reading(name.as_slice(), &type_)).await?;
    let groups = if type_ == "stream" {
        let command = vec![Bytes::from_text("XINFO"), Bytes::from_text("GROUPS"), name.clone()];
        matches!(sender.send(command).await?, RedisReply::Array(groups) if !groups.is_empty())
    } else {
        false
    };
    let expires_at = match expires_at {
        ReadExpiry::At(at) => Some(at),
        ReadExpiry::Persistent | ReadExpiry::Gone => None,
    };
    let lines = export_text(&ExportedKey { name: name.clone(), value: reading.value, expires_at });
    Ok(Some((lines, groups)))
}

/// The keys written to the part file: how many, and whether a stream had consumer groups.
async fn write_keys(
    file: &mut tokio::fs::File,
    sender: &Sender<'_>,
    now: &(dyn Fn() -> f64 + Send + Sync),
) -> Result<(usize, bool), Thrown> {
    let mut exported = 0;
    let mut groups = false;
    for name in &sender.asked.names {
        cancelled(sender.cancel)?;
        let Some((lines, has_groups)) = lines_of_key(sender, name, now()).await? else { continue };
        groups |= has_groups;
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        file.write_all(text.as_bytes()).await.map_err(|error| io_thrown(&error))?;
        exported += 1;
    }
    file.flush().await.map_err(|error| io_thrown(&error))?;
    Ok((exported, groups))
}

fn part_of(path: &Path) -> PathBuf {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    PathBuf::from(part)
}

/// Writes the export: the `.part` file, then its rename; the part is deleted when it fails or is cancelled.
///
/// # Errors
/// The server's or the system's error, or [`Thrown::Cancelled`].
pub async fn write_key_export(
    send: &SendRedis,
    asked: &KeyExport,
    now: &(dyn Fn() -> f64 + Send + Sync),
    cancel: &CancellationToken,
) -> Result<KeyExported, Thrown> {
    let part = part_of(&asked.path);
    let mut file = tokio::fs::File::create(&part).await.map_err(|error| io_thrown(&error))?;
    let sender = Sender { send, asked, cancel };
    let written = write_keys(&mut file, &sender, now).await;
    drop(file);
    let written = match written {
        Ok(written) => tokio::fs::rename(&part, &asked.path).await.map(|()| written).map_err(|error| io_thrown(&error)),
        Err(error) => Err(error),
    };
    let (exported, groups) = match written {
        Ok(written) => written,
        Err(error) => {
            // What was written is of no use: the part goes, and the error is what the user is told.
            let _ = tokio::fs::remove_file(&part).await;
            return Err(error);
        }
    };
    let done = exported_text(exported, asked.names.len(), &asked.path.to_string_lossy());
    let message = if groups { format!("{done} {}", export_text_of::GROUPS) } else { done };
    Ok(KeyExported { exported, asked: asked.names.len(), groups, message })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::engine_request::EngineRequest;
    use serde_json::json;
    use std::sync::Arc;

    fn bytes(text: &str) -> RedisReply {
        RedisReply::Bytes(Bytes::from_text(text))
    }

    /// A server with a string `greeting`, a persistent hash `user:1`, and `gone` no longer there.
    fn server() -> SendRedis {
        Arc::new(|request, _cancel| {
            let EngineRequest::Redis(request) = request.request else { unreachable!() };
            let words: Vec<String> =
                request.command.iter().map(|word| String::from_utf8_lossy(word.as_slice()).into_owned()).collect();
            let key = words.get(1).map(String::as_str).unwrap_or_default();
            let reply = match (words[0].as_str(), key) {
                ("TYPE", "greeting") => bytes("string"),
                ("TYPE", "user:1") => bytes("hash"),
                ("TYPE", _) => bytes("none"),
                ("PTTL", _) => RedisReply::Number(-1.0),
                ("STRLEN", _) => RedisReply::Number(5.0),
                ("GET" | "GETRANGE", _) => bytes("hello"),
                ("HSCAN", _) => {
                    RedisReply::Array(vec![bytes("0"), RedisReply::Array(vec![bytes("name"), bytes("Ada")])])
                }
                _ => RedisReply::Null,
            };
            Box::pin(async move { Ok(reply) })
        })
    }

    fn asked(path: &Path) -> KeyExport {
        let keys = ["greeting", "user:1", "gone"].map(|name| datardo_features::key::types::hex_of(name.as_bytes()));
        key_export_of(path, &json!({ "connection": "c-redis", "database": 0, "keys": keys, "redisVersion": "6.2" }))
    }

    mod key_export {
        use super::*;

        #[tokio::test]
        async fn writes_the_keys_still_there_and_renames_the_part_once_complete() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("keys.redis");
            let done = write_key_export(&server(), &asked(&path), &|| 0.0, &CancellationToken::new()).await.unwrap();
            assert_eq!((done.exported, done.asked, done.groups), (2, 3, false));
            assert_eq!(done.message, exported_text(2, 3, &path.to_string_lossy()));
            let written = std::fs::read_to_string(&path).unwrap();
            assert!(written.contains("greeting"), "{written}");
            assert!(written.contains("user:1"), "{written}");
            assert!(!part_of(&path).exists());
        }

        #[tokio::test]
        async fn deletes_the_part_when_cancelled() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("keys.redis");
            let cancel = CancellationToken::new();
            cancel.cancel();
            let failed = write_key_export(&server(), &asked(&path), &|| 0.0, &cancel).await.unwrap_err();
            assert!(failed.is_cancelled());
            assert!(!path.exists());
            assert!(!part_of(&path).exists());
        }
    }
}
