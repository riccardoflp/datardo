//! Ported from `src/features/mcp/tool/server-status.ts`
//! The text of `server_status` (`mcp.deployment-tools`), from `hello`, `buildInfo` and `serverStatus`: the topology,
//! the connections, the operation counters, the network, the memory, the WiredTiger cache, the global lock, the asserts
//! and the transactions. The monitor's readings (`monitor.show`, M30) are not on this branch: this reads the same
//! fields of `serverStatus`.

use super::explain::locale_text;
use super::mongo::{list_of, number_in, record_of, text_in};
use super::units::{short_duration, size_text};
use crate::mcp::output_limits::counted;
use datardo_shared::js::{js_entries, js_number_text, to_fixed};
use datardo_shared::json::{Json, JsonObject};

/// A number of a reply, `?` when absent.
#[must_use]
pub fn count_text(value: Option<&Json>) -> String {
    number_in(value).map_or_else(|| "?".to_owned(), locale_text)
}

/// `25%`, `3.2%` of a whole.
#[must_use]
pub fn percent_text(part: f64, whole: f64) -> String {
    if whole > 0.0 {
        format!("{}%", to_fixed((part / whole) * 100.0, if part / whole < 0.1 { 1 } else { 0 }))
    } else {
        "0%".to_owned()
    }
}

/// A size of a reply, `?` when absent.
#[must_use]
pub fn bytes_text(value: Option<&Json>) -> String {
    number_in(value).map_or_else(|| "?".to_owned(), size_text)
}

fn is_true(record: &JsonObject, key: &str) -> bool {
    record.get(key) == Some(&Json::Bool(true))
}

fn member_state(hello: &JsonObject) -> &'static str {
    if is_true(hello, "isWritablePrimary") || is_true(hello, "ismaster") {
        return "PRIMARY";
    }
    if is_true(hello, "secondary") {
        return "SECONDARY";
    }
    if is_true(hello, "arbiterOnly") {
        "ARBITER"
    } else {
        "neither primary nor secondary (starting up, recovering or removed)"
    }
}

fn is_mongos(hello: &JsonObject, status: &JsonObject) -> bool {
    hello.get("msg").and_then(Json::as_str) == Some("isdbgrid")
        || status.get("process").and_then(Json::as_str) == Some("mongos")
}

/// The topology: `standalone server`, `member of the replica set rs0, state PRIMARY; primary …`, or a mongos.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn topology_text(hello: &JsonObject, status: &JsonObject) -> String {
    if is_mongos(hello, status) {
        return "mongos (router of a sharded cluster): use sharding_status for the shards".to_owned();
    }
    let sharding = record_of(status.get("sharding"));
    let shard = text_in(sharding.get("configsvrConnectionString"));
    let cluster = if hello.contains_key("configsvr") {
        ", a config server of a sharded cluster".to_owned()
    } else {
        shard.map_or_else(String::new, |shard| format!(", a shard of a sharded cluster (config servers {shard})"))
    };
    let Some(set_name) = text_in(hello.get("setName")) else {
        return format!("standalone server{cluster}");
    };
    let delay = number_in(hello.get("secondaryDelaySecs"));
    let mut extra = vec![];
    if is_true(hello, "hidden") {
        extra.push("hidden".to_owned());
    }
    if is_true(hello, "passive") {
        extra.push("passive".to_owned());
    }
    if let Some(delay) = delay.filter(|delay| *delay != 0.0 && !delay.is_nan()) {
        extra.push(format!("delayed {} s", js_number_text(delay)));
    }
    let extra = extra.join(", ");
    let arbiters = list_of(hello.get("arbiters")).len();
    format!(
        "member of the replica set {set_name}{cluster}, state {}{}; primary {}, {}{}",
        member_state(hello),
        if extra.is_empty() { String::new() } else { format!(" ({extra})") },
        text_in(hello.get("primary")).unwrap_or("none"),
        counted(list_of(hello.get("hosts")).len() as f64, "electable member", None),
        if arbiters > 0 { format!(", {}", counted(arbiters as f64, "arbiter", None)) } else { String::new() }
    )
}

fn counters_text(counters: &JsonObject) -> String {
    ["insert", "query", "update", "delete", "getmore", "command"]
        .iter()
        .map(|key| format!("{key} {}", locale_text(number_in(counters.get(*key)).unwrap_or(0.0))))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `entry[key] ?? 0`.
fn or_zero<'a>(entry: &'a JsonObject, key: &str, zero: &'a Json) -> &'a Json {
    entry.get(key).filter(|value| !value.is_null()).unwrap_or(zero)
}

fn readers_and_writers(value: Option<&Json>) -> String {
    let entry = record_of(value);
    let zero = Json::from(0);
    format!(
        "{} ({} readers, {} writers)",
        count_text(Some(or_zero(&entry, "total", &zero))),
        count_text(Some(or_zero(&entry, "readers", &zero))),
        count_text(Some(or_zero(&entry, "writers", &zero)))
    )
}

fn cache_line(status: &JsonObject) -> Vec<String> {
    let cache = record_of(record_of(status.get("wiredTiger")).get("cache"));
    if cache.is_empty() {
        return vec![];
    }
    let most = number_in(cache.get("maximum bytes configured")).unwrap_or(0.0);
    let used = number_in(cache.get("bytes currently in the cache")).unwrap_or(0.0);
    let dirty = number_in(cache.get("tracked dirty bytes in the cache")).unwrap_or(0.0);
    vec![format!(
        "WiredTiger cache: {} used ({}), {} dirty ({}), of {} configured.",
        size_text(used),
        percent_text(used, most),
        size_text(dirty),
        percent_text(dirty, most),
        size_text(most)
    )]
}

fn transactions_line(status: &JsonObject) -> Vec<String> {
    let t = record_of(status.get("transactions"));
    if !t.contains_key("currentOpen") && !t.contains_key("totalStarted") {
        return vec![];
    }
    let zero = Json::from(0);
    let prepared = if t.contains_key("currentPrepared") {
        format!(", {} prepared", count_text(t.get("currentPrepared")))
    } else {
        String::new()
    };
    vec![format!(
        "Transactions: {} open ({} active, {} inactive{prepared}); since startup {} started, {} committed, {} aborted.",
        count_text(Some(or_zero(&t, "currentOpen", &zero))),
        count_text(Some(or_zero(&t, "currentActive", &zero))),
        count_text(Some(or_zero(&t, "currentInactive", &zero))),
        count_text(Some(or_zero(&t, "totalStarted", &zero))),
        count_text(Some(or_zero(&t, "totalCommitted", &zero))),
        count_text(Some(or_zero(&t, "totalAborted", &zero)))
    )]
}

fn megabytes(value: Option<&Json>) -> String {
    size_text(number_in(value).unwrap_or(0.0) * 1024.0 * 1024.0)
}

/// The lines of `serverStatus`, after the server and the topology.
#[must_use]
pub fn status_lines(status: &JsonObject, replica_set: bool) -> Vec<String> {
    let connections = record_of(status.get("connections"));
    let network = record_of(status.get("network"));
    let memory = record_of(status.get("mem"));
    let lock = record_of(status.get("globalLock"));
    let asserts = record_of(status.get("asserts"));
    let mut lines = vec![format!(
        "Connections: {} current, {} available{}{}.",
        count_text(connections.get("current")),
        count_text(connections.get("available")),
        if connections.contains_key("active") {
            format!(", {} active", count_text(connections.get("active")))
        } else {
            String::new()
        },
        if connections.contains_key("totalCreated") {
            format!(", {} created since startup", count_text(connections.get("totalCreated")))
        } else {
            String::new()
        }
    )];
    if status.contains_key("opcounters") {
        lines.push(format!(
            "Operations since startup (opcounters): {}.",
            counters_text(&record_of(status.get("opcounters")))
        ));
    }
    if status.contains_key("opcountersRepl") && replica_set {
        lines.push(format!(
            "Replicated operations applied (opcountersRepl): {}.",
            counters_text(&record_of(status.get("opcountersRepl")))
        ));
    }
    if status.contains_key("network") {
        lines.push(format!(
            "Network since startup: {} in, {} out, {} requests.",
            bytes_text(network.get("bytesIn")),
            bytes_text(network.get("bytesOut")),
            count_text(network.get("numRequests"))
        ));
    }
    if status.contains_key("mem") {
        lines.push(format!(
            "Memory: {} resident, {} virtual.",
            megabytes(memory.get("resident")),
            megabytes(memory.get("virtual"))
        ));
    }
    lines.extend(cache_line(status));
    if status.contains_key("globalLock") {
        lines.push(format!(
            "Global lock: queued {}; active clients {}.",
            readers_and_writers(lock.get("currentQueue")),
            readers_and_writers(lock.get("activeClients"))
        ));
    }
    if status.contains_key("asserts") {
        let counts: Vec<String> =
            js_entries(&asserts).into_iter().map(|(key, value)| format!("{key} {}", count_text(Some(value)))).collect();
        lines.push(format!("Asserts since startup: {}.", counts.join(", ")));
    }
    lines.extend(transactions_line(status));
    lines
}

/// `Server host:27017 (mongod 8.0.4), up 3 d 2 h, storage engine wiredTiger.`
#[must_use]
pub fn server_line(hello: &JsonObject, status: &JsonObject, name: &str, version: Option<&str>) -> String {
    let mongos = is_mongos(hello, status);
    let host = text_in(status.get("host")).or_else(|| text_in(hello.get("me"))).unwrap_or(name);
    let version = text_in(status.get("version")).or(version).unwrap_or("unknown version");
    let uptime = number_in(status.get("uptime"));
    let storage = record_of(status.get("storageEngine"));
    let engine = text_in(storage.get("name"));
    format!(
        "Server {host} ({} {version}){}{}.",
        if mongos { "mongos" } else { "mongod" },
        uptime.map_or_else(String::new, |uptime| format!(", up {}", short_duration(uptime))),
        engine.map_or_else(String::new, |engine| format!(", storage engine {engine}"))
    )
}
