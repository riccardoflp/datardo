//! Ported from `src/main/key-scans.ts`
//!
//! The scans of the keys area that run to the end of a database: the one `key.delete-by-pattern` counts with and
//! `key.export` reads the names of (`key.scan-all`), and the delete that is not recorded, which scans again and unlinks
//! what each reply returns (`key.unlink-scanned`). Every command is `SCAN`, never the command that lists every key at
//! once (R9.3), and goes through the connection's client in the database asked.

use crate::connections::{connection_name, is_read_only, thrown};
use crate::services::Services;
use datardo_features::key::delete_by_pattern::{CountProgress, after_count_page, count_result, count_start};
use datardo_features::key::scan::{parse_page, scan_call, scan_command};
use datardo_features::key::text;
use datardo_features::key::types::{TypeFilter, fields_of, number_of, type_filter_of};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, PortFuture};
use datardo_shared::engine_request::{ConnectionRequest, RedisReply};
use datardo_shared::feature::Reply;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, js_number};
use std::sync::Arc;

/// The most names `key.scan-all` keeps when it is not told: JavaScript's `Number.MAX_SAFE_INTEGER`.
const KEEP_EVERY_NAME: f64 = 9_007_199_254_740_991.0;

/// Sends a Redis command on its connection: its reply, or the error without secrets.
pub type SendRedis =
    Arc<dyn Fn(ConnectionRequest, CancellationToken) -> PortFuture<'static, Result<RedisReply, Thrown>> + Send + Sync>;

/// The Redis commands of a connection, through the connections' clients; what a cancel stopped is a cancel.
#[must_use]
pub fn redis_sender(services: &Arc<Services>) -> SendRedis {
    let weak = Arc::downgrade(services);
    Arc::new(move |request, cancel| {
        let services = weak.upgrade();
        Box::pin(async move {
            let Some(services) = services else { return Err(Thrown::cancelled()) };
            match services.engines.send(&request, &cancel).await {
                Ok(datardo_engines::EngineReply::Redis(reply)) => Ok(reply),
                Ok(_) => Err(Thrown::message("The connection did not answer as Redis.")),
                Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
                Err(error) => Err(thrown(&error)),
            }
        })
    })
}

/// The arguments of a scan to the end: the connection, the database, the pattern and the type.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScanAsked {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: u32,
    /// The pattern, `*` for every key.
    pub pattern: String,
    /// The type asked.
    pub type_: TypeFilter,
}

/// The scan the arguments ask.
#[must_use]
pub fn scan_asked(args: &Json) -> ScanAsked {
    let fields = fields_of(Some(args));
    ScanAsked {
        connection: ConnectionId::from(fields.get("connection").and_then(Json::as_str).unwrap_or("")),
        database: fields
            .get("database")
            .and_then(Json::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            .unwrap_or(0),
        pattern: fields
            .get("pattern")
            .and_then(Json::as_str)
            .filter(|pattern| !pattern.is_empty())
            .unwrap_or("*")
            .to_owned(),
        type_: type_filter_of(fields.get("type")),
    }
}

async fn send_one(
    send: &SendRedis,
    asked: &ScanAsked,
    words: Vec<Bytes>,
    cancel: &CancellationToken,
) -> Result<RedisReply, Thrown> {
    send(scan_call(&asked.connection, asked.database, words), cancel.clone()).await
}

/// One page of `SCAN` from `cursor`: the next cursor and the names found.
async fn scan_page(
    send: &SendRedis,
    asked: &ScanAsked,
    cursor: &str,
    cancel: &CancellationToken,
) -> Result<datardo_features::key::scan::ScanPage, Thrown> {
    let words = scan_command(&asked.pattern, asked.type_, cursor).iter().map(|word| Bytes::from_text(word)).collect();
    let reply = send_one(send, asked, words, cancel).await?;
    parse_page(&[Reply::Redis(reply)], &Json::Null).map_err(|failure| Thrown::message(failure.message))
}

fn cancelled(cancel: &CancellationToken) -> Result<(), Thrown> {
    if cancel.is_cancelled() { Err(Thrown::cancelled()) } else { Ok(()) }
}

/// `key.scan-all` `{ connection, database, pattern, type, keepAtMost }`: `DBSIZE`, then `SCAN` from cursor 0 until the
/// cursor is 0 again; the names are kept while they are no more than `keepAtMost` (every name when it is null). Cancel
/// stops after the call in flight and ends the read.
///
/// # Errors
/// The server's error, or [`Thrown::Cancelled`].
pub async fn scan_all(send: &SendRedis, args: &Json, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let asked = scan_asked(args);
    let keep_at_most = fields_of(Some(args)).get("keepAtMost").and_then(Json::as_f64).unwrap_or(KEEP_EVERY_NAME);
    let size = send_one(send, &asked, vec![Bytes::from_text("DBSIZE")], cancel).await?;
    let total = number_of(Some(&size)).unwrap_or(0.0);
    let mut progress: CountProgress = count_start();
    loop {
        cancelled(cancel)?;
        let page = scan_page(send, &asked, &progress.cursor, cancel).await?;
        progress = after_count_page(&progress, &page, keep_at_most);
        if progress.complete {
            return Ok(count_result(&progress, total));
        }
    }
}

/// What the unlinking needs besides the commands: whether a connection is read-only, and its name.
pub struct UnlinkPorts<'a> {
    /// Sends a command.
    pub send: &'a SendRedis,
    /// Whether the connection is read-only.
    pub is_read_only: &'a (dyn Fn(&ConnectionId) -> bool + Send + Sync),
    /// The connection's name.
    pub connection_name: &'a (dyn Fn(&ConnectionId) -> String + Send + Sync),
}

/// `key.unlink-scanned` `{ connection, database, pattern, type }`: the delete of `key.delete-by-pattern` that is not
/// recorded: `SCAN` from cursor 0, and after each reply `UNLINK` with its keys, until the cursor is 0. Cancel stops
/// after the command in flight. Refused on a read-only connection, as the runner's guard refuses a step that writes.
///
/// # Errors
/// *<name> is read-only.*, the server's error, or [`Thrown::Cancelled`].
pub async fn unlink_scanned(ports: &UnlinkPorts<'_>, args: &Json, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let asked = scan_asked(args);
    if (ports.is_read_only)(&asked.connection) {
        return Err(Thrown::message(text::read_only(&(ports.connection_name)(&asked.connection))));
    }
    let mut cursor = "0".to_owned();
    let mut deleted = 0.0;
    loop {
        cancelled(cancel)?;
        let page = scan_page(ports.send, &asked, &cursor, cancel).await?;
        if !page.keys.is_empty() {
            let mut words = vec![Bytes::from_text("UNLINK")];
            words.extend(page.keys.iter().cloned());
            deleted += number_of(Some(&send_one(ports.send, &asked, words, cancel).await?)).unwrap_or(0.0);
        }
        cursor = page.cursor;
        if cursor == "0" {
            return Ok(js_number(deleted));
        }
    }
}

/// `key.unlink-scanned` through the connections' clients.
///
/// # Errors
/// As [`unlink_scanned`].
pub async fn unlink_scanned_on(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let send = redis_sender(&services);
    let read_only = |connection: &ConnectionId| is_read_only(&services, connection);
    let name = |connection: &ConnectionId| connection_name(&services, connection);
    unlink_scanned(&UnlinkPorts { send: &send, is_read_only: &read_only, connection_name: &name }, &args, &cancel).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::engine_request::EngineRequest;
    use serde_json::json;
    use std::sync::Mutex;

    fn bulk(text: &str) -> RedisReply {
        RedisReply::Bytes(Bytes::from_text(text))
    }

    /// A database of five keys answered in two pages, the commands it was sent written down.
    fn server(sent: Arc<Mutex<Vec<String>>>) -> SendRedis {
        Arc::new(move |request, _cancel| {
            let EngineRequest::Redis(request) = request.request else { unreachable!() };
            let words: Vec<String> =
                request.command.iter().map(|word| String::from_utf8_lossy(word.as_slice()).into_owned()).collect();
            sent.lock().unwrap().push(words.join(" "));
            let reply = match (words[0].as_str(), words.get(1).map(String::as_str)) {
                ("DBSIZE", _) => RedisReply::Number(5.0),
                ("SCAN", Some("0")) => RedisReply::Array(vec![
                    bulk("17"),
                    RedisReply::Array(vec![bulk("session:1"), bulk("session:2"), bulk("session:3")]),
                ]),
                ("SCAN", _) => {
                    RedisReply::Array(vec![bulk("0"), RedisReply::Array(vec![bulk("session:4"), bulk("session:5")])])
                }
                ("UNLINK", _) => RedisReply::Number((words.len() - 1) as f64),
                _ => RedisReply::Null,
            };
            Box::pin(async move { Ok(reply) })
        })
    }

    mod key_delete_by_pattern {
        use super::*;

        #[tokio::test]
        async fn counts_to_the_end_of_the_database_and_keeps_the_names_while_they_are_few() {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let send = server(Arc::clone(&sent));
            let args = json!({ "connection": "c-redis", "database": 2, "pattern": "session:*", "type": null });
            let counted = scan_all(&send, &args, &CancellationToken::new()).await.unwrap();
            assert_eq!(counted["found"], json!(5));
            assert_eq!(counted["total"], json!(5));
            assert_eq!(counted["names"].as_array().unwrap().len(), 5);
            assert_eq!(
                *sent.lock().unwrap(),
                ["DBSIZE", "SCAN 0 MATCH session:* COUNT 500", "SCAN 17 MATCH session:* COUNT 500"]
            );
            let few = json!({ "connection": "c-redis", "database": 2, "pattern": "session:*", "keepAtMost": 4 });
            let counted = scan_all(&send, &few, &CancellationToken::new()).await.unwrap();
            assert_eq!(counted.get("names"), None);
        }

        #[tokio::test]
        async fn unlinks_what_each_page_returns_and_never_on_a_read_only_connection() {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let send = server(Arc::clone(&sent));
            let name = |_: &ConnectionId| "Cache".to_owned();
            let args = json!({ "connection": "c-redis", "database": 0, "pattern": "session:*" });
            let writable = |_: &ConnectionId| false;
            let ports = UnlinkPorts { send: &send, is_read_only: &writable, connection_name: &name };
            assert_eq!(unlink_scanned(&ports, &args, &CancellationToken::new()).await.unwrap(), json!(5));
            let unlinked: Vec<String> =
                sent.lock().unwrap().iter().filter(|each| each.starts_with("UNLINK")).cloned().collect();
            assert_eq!(unlinked, ["UNLINK session:1 session:2 session:3", "UNLINK session:4 session:5"]);
            let read_only = |_: &ConnectionId| true;
            let ports = UnlinkPorts { send: &send, is_read_only: &read_only, connection_name: &name };
            let refused = unlink_scanned(&ports, &args, &CancellationToken::new()).await.unwrap_err();
            assert_eq!(refused.text(), text::read_only("Cache"));
        }

        #[tokio::test]
        async fn stops_when_cancelled() {
            let cancel = CancellationToken::new();
            cancel.cancel();
            let send = server(Arc::new(Mutex::new(Vec::new())));
            let args = json!({ "connection": "c-redis", "database": 0 });
            assert!(scan_all(&send, &args, &cancel).await.unwrap_err().is_cancelled());
        }
    }
}
