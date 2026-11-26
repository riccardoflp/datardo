//! Ported from `src/features/monitor/read-server-status.ts`
//! Feature: monitor.read-server-status
//!
//! Version, uptime, connections, operation counters, memory and network of the server the connection reaches:
//! `db.adminCommand({ serverStatus: 1, repl: 0, metrics: 0, locks: 0 })`. Started with `{ connection, at }`, `at` the
//! time of the read in milliseconds since 1970, which the rates are computed from (`monitor.rates`); without it, the
//! time the server reports (`localTime`). Through a mongos the reply is the mongos's own. Ported from Mongoster's
//! `src/monitor.ts › loadServer`.

use super::parts::ejson::{date_of, field, int, is_record, number_of, record_of, text_of};
use super::parts::failure::{PartRead, part_of};
use super::parts::requests::{admin_command, engine_read};
use super::types::{number_arg, read_connection};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// The counters of `opcounters`, in the order the tile writes them.
pub const OPERATION_COUNTERS: [&str; 6] = ["query", "insert", "update", "delete", "getmore", "command"];

/// The connections of the server.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConnections {
    /// Open now.
    #[serde(serialize_with = "serialize_js_number")]
    pub current: f64,
    /// Still available.
    #[serde(serialize_with = "serialize_js_number")]
    pub available: f64,
    /// Created since the server started.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_created: f64,
}

/// The counters of `opcounters`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct OperationCounters {
    #[serde(serialize_with = "serialize_js_number")]
    pub query: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub insert: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub update: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub delete: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub getmore: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub command: f64,
}

impl OperationCounters {
    /// The counter of this name of [`OPERATION_COUNTERS`].
    #[must_use]
    pub fn get(&self, name: &str) -> Option<f64> {
        match name {
            "query" => Some(self.query),
            "insert" => Some(self.insert),
            "update" => Some(self.update),
            "delete" => Some(self.delete),
            "getmore" => Some(self.getmore),
            "command" => Some(self.command),
            _ => None,
        }
    }
}

/// Resident and virtual megabytes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct ServerMemory {
    #[serde(serialize_with = "serialize_js_number")]
    pub resident: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub r#virtual: f64,
}

/// Bytes in and out and requests.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct ServerNetwork {
    #[serde(serialize_with = "serialize_js_number")]
    pub bytes_in: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub bytes_out: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub requests: f64,
}

/// What the Stats section shows of the server.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// The host.
    pub host: String,
    /// The version.
    pub version: String,
    /// Seconds since the server started.
    #[serde(serialize_with = "serialize_js_number")]
    pub uptime: f64,
    /// The connections.
    pub connections: ServerConnections,
    /// The counters of `opcounters`.
    pub counters: OperationCounters,
    /// Resident and virtual megabytes, when the server reports `mem`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<ServerMemory>,
    /// Bytes in and out and requests, when the server reports `network`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<ServerNetwork>,
    /// When it was read, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// `db.adminCommand({ serverStatus: 1, repl: 0, metrics: 0, locks: 0 })`.
#[must_use]
pub fn server_status_request() -> MongoRequest {
    admin_command(
        serde_json::json!({ "serverStatus": int(1.0), "repl": int(0.0), "metrics": int(0.0), "locks": int(0.0) }),
        None,
    )
}

/// Feature: monitor.read-server-status — the one command.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(engine_read(&read_connection(args), vec![server_status_request()])))
}

fn number_in(value: Option<&Json>, name: &str) -> f64 {
    number_of(field(value, name)).unwrap_or(0.0)
}

/// The server's status from a reply of `serverStatus`; a missing number is 0.
#[must_use]
pub fn server_status_of(reply: &Json, at: Option<f64>) -> ServerStatus {
    let fields = record_of(reply);
    let get = |name: &str| fields.and_then(|fields| fields.get(name));
    let connections = get("connections");
    let counters = get("opcounters");
    let memory = get("mem");
    let network = get("network");
    ServerStatus {
        host: text_of(get("host")).unwrap_or_default().to_owned(),
        version: text_of(get("version")).unwrap_or_default().to_owned(),
        uptime: number_in(Some(reply), "uptime"),
        connections: ServerConnections {
            current: number_in(connections, "current"),
            available: number_in(connections, "available"),
            total_created: number_in(connections, "totalCreated"),
        },
        counters: OperationCounters {
            query: number_in(counters, "query"),
            insert: number_in(counters, "insert"),
            update: number_in(counters, "update"),
            delete: number_in(counters, "delete"),
            getmore: number_in(counters, "getmore"),
            command: number_in(counters, "command"),
        },
        memory: is_record(memory)
            .then(|| ServerMemory { resident: number_in(memory, "resident"), r#virtual: number_in(memory, "virtual") }),
        network: is_record(network).then(|| ServerNetwork {
            bytes_in: number_in(network, "bytesIn"),
            bytes_out: number_in(network, "bytesOut"),
            requests: number_in(network, "numRequests"),
        }),
        at: at.or_else(|| date_of(get("localTime"))).unwrap_or(0.0),
    }
}

/// The status, or the failure of the command, from the replies as JSON.
#[must_use]
pub fn server_status_read(replies: &[Json], args: &Json) -> PartRead<ServerStatus> {
    let reply = replies.first().unwrap_or(&Json::Null);
    part_of(reply, |reply| server_status_of(reply, number_arg(args, "at")))
}

/// Feature: monitor.read-server-status — the status, or the failure of the command.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&server_status_read(&replies, args)))
}

/// Feature: monitor.read-server-status.
pub const READ_SERVER_STATUS: ReadFeature =
    ReadFeature { id: "monitor.read-server-status", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_server_status {
        use super::super::*;
        use crate::monitor::parts::failure::value_of_part;
        use crate::monitor::testing::{NOW, context_of, failed, local, long, recorded, requests_of};
        use serde_json::json;

        #[test]
        fn sends_server_status_with_repl_0_metrics_0_and_locks_0() {
            let sent = requests_of(request(
                &context_of("monitor.read-server-status"),
                &json!({ "connection": local().saved.id }),
            ));
            assert_eq!(sent[0].database, "admin");
            assert_eq!(
                sent[0].arguments[0],
                json!({
                    "serverStatus": { "$numberInt": "1" },
                    "repl": { "$numberInt": "0" },
                    "metrics": { "$numberInt": "0" },
                    "locks": { "$numberInt": "0" },
                })
            );
        }

        #[test]
        fn keeps_the_host_the_version_the_connections_and_the_counters_of_a_recorded_reply() {
            let result = server_status_read(&[recorded("server-status")], &json!({ "at": NOW }));
            let status = value_of_part(Some(&result)).unwrap();
            assert_eq!(status.host, "localhost:27017");
            assert!(status.version.starts_with("8.2."));
            assert!(status.connections.current > 0.0);
            assert!(status.counters.insert >= 40.0);
            assert!(status.network.is_some());
            assert!((status.at - NOW).abs() < f64::EPSILON);
        }

        // The Memory tile of the section (`monitor.stats`) is not ported yet: only the status is checked.
        #[test]
        fn gives_no_memory_without_mem_and_the_section_shows_no_memory_tile() {
            let status = server_status_of(&json!({ "host": "a:27017", "version": "8.2.0", "uptime": 5 }), Some(NOW));
            assert!(status.memory.is_none());
            assert!(to_json(&status).get("memory").is_none());
        }

        #[test]
        fn reads_query_number_long_1200_as_the_number_1_200() {
            let status = server_status_of(&json!({ "opcounters": { "query": long(1200) } }), Some(NOW));
            assert!((status.counters.query - 1200.0).abs() < f64::EPSILON);
        }

        #[test]
        fn shows_the_reply_of_a_mongos_as_it_is() {
            let status = server_status_of(
                &json!({ "host": "router:27017", "version": "8.0.4", "process": "mongos", "uptime": 60 }),
                Some(NOW),
            );
            let written = to_json(&status);
            assert_eq!(written["host"], json!("router:27017"));
            assert_eq!(written["version"], json!("8.0.4"));
            assert_eq!(written["uptime"], json!(60));
        }

        #[test]
        fn gives_a_missing_number_as_0_and_keeps_the_error_of_a_failed_read() {
            assert!(server_status_of(&json!({}), Some(NOW)).connections.available.abs() < f64::EPSILON);
            assert_eq!(
                to_json(&server_status_read(&[failed("not authorized on admin", Some(13))], &Json::Null)),
                json!({ "kind": "failed", "failure": { "message": "not authorized on admin", "code": 13 } })
            );
        }
    }
}
