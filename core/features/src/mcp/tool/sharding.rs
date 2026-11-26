//! Ported from `src/features/mcp/tool/sharding.ts`
//! The text of `sharding_status` (`mcp.deployment-tools`). Reading a sharded cluster (`listShards`, `balancerStatus`,
//! `balancerCollectionStatus`, `getShardMap`, the `config` database) is the monitor's (`monitor.sharding`): on a mongos the
//! main process answers the app action `monitor.sharding` `{ connection, events }` with a [`ShardingReply`]
//! (`sharding-reply.ts`), and this writes it. Read only: it never starts or stops the
//! balancer.

use super::explain::locale_text;
use super::server_status::percent_text;
use super::units::size_text;
use crate::mcp::output_limits::counted;
use datardo_shared::js::{js_number_text, locale_compare, serialize_opt_js_number};
use datardo_shared::json::serialize_js_number;
use datardo_shared::state::{JsNumber, Record};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A shard.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardInfo {
    /// Its name.
    pub name: String,
    /// Its replica set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repl_set: Option<String>,
    /// Its members.
    pub members: Vec<String>,
    /// Whether it is being removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draining: Option<bool>,
    /// Its state.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub state: Option<f64>,
    /// Its chunks.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub chunks: Option<f64>,
    /// The bytes of sharded data on it.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub data_size: Option<f64>,
    /// The documents of sharded collections on it.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub documents: Option<f64>,
    /// Its zones.
    pub zones: Vec<String>,
    /// The databases it is the primary shard of.
    pub primary_of: Vec<String>,
}

/// The data of a collection on one shard.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShardBytes {
    /// The bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    /// The documents.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// A sharded collection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardedCollection {
    /// Its namespace.
    pub ns: String,
    /// The shard key in mongosh syntax.
    pub key: String,
    /// Whether the shard key is unique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique: Option<bool>,
    /// Whether the balancer may move its chunks.
    pub balancing: bool,
    /// Its chunks in all.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_chunks: f64,
    /// Its chunks per shard.
    pub chunks: Record<JsNumber>,
    /// Its jumbo chunks.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub jumbo: Option<f64>,
    /// Its data per shard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Record<ShardBytes>>,
    /// The balancer's verdict, when it could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balanced: Option<bool>,
    /// What is wrong, when it is not balanced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub violation: Option<String>,
}

/// An event of `config.changelog` or a balancer round.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShardingEvent {
    /// When, in ISO form; empty when unknown.
    pub time: String,
    /// What happened.
    pub what: String,
    /// The namespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ns: Option<String>,
    /// The shard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard: Option<String>,
    /// What it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Whether it failed.
    pub failed: bool,
}

/// The routers of the cluster.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RoutersCount {
    /// Those active in the last minute.
    pub active: usize,
    /// All of them.
    pub total: usize,
}

/// The balancer.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalancerInfo {
    /// Whether it is on.
    pub enabled: bool,
    /// Its mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Whether a round is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    /// The size of a chunk.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub chunk_size_mb: Option<f64>,
}

/// The migrations of the last 24 hours.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct MigrationsCount {
    /// Those done.
    #[serde(serialize_with = "serialize_js_number")]
    pub done: f64,
    /// Those that failed.
    #[serde(serialize_with = "serialize_js_number")]
    pub failed: f64,
}

/// The reply of `monitor.sharding`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardingReply {
    /// The version of the mongos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The config servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_server: Option<String>,
    /// The routers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routers: Option<RoutersCount>,
    /// The balancer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balancer: Option<BalancerInfo>,
    /// The migrations of the last 24 hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrations: Option<MigrationsCount>,
    /// The shards.
    pub shards: Vec<ShardInfo>,
    /// The zones.
    pub zones: Vec<String>,
    /// The sharded collections.
    pub collections: Vec<ShardedCollection>,
    /// The recent events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<ShardingEvent>>,
    /// Why the events could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events_error: Option<String>,
    /// What could not be read, with the role it needs.
    pub errors: Vec<String>,
}

fn violation_text(violation: &str) -> Option<&'static str> {
    match violation {
        "chunksImbalance" => Some("uneven chunks"),
        "zoneViolation" => Some("zone violation"),
        "draining" => Some("a shard is draining"),
        "defragmentingChunks" => Some("defragmenting chunks"),
        _ => None,
    }
}

fn balance_text(collection: &ShardedCollection) -> Vec<String> {
    match collection.balanced {
        Some(true) => vec!["balanced".to_owned()],
        Some(false) => {
            let violation = collection.violation.as_deref();
            let why = violation_text(violation.unwrap_or_default())
                .or(violation)
                .unwrap_or("the balancer has chunks to move or merge");
            vec![format!("NOT BALANCED ({why})")]
        }
        None => vec![],
    }
}

fn truthy(value: Option<f64>) -> bool {
    value.is_some_and(|number| number != 0.0 && !number.is_nan())
}

#[allow(clippy::float_cmp)]
fn shard_line(shard: &ShardInfo) -> String {
    let mut parts = vec![];
    if shard.draining == Some(true) {
        parts.push("DRAINING".to_owned());
    }
    if let Some(state) = shard.state.filter(|state| *state != 1.0) {
        parts.push(format!("NOT ACTIVE (state {})", js_number_text(state)));
    }
    if let Some(chunks) = shard.chunks {
        parts.push(counted(chunks, "chunk", None));
    }
    if let Some(bytes) = shard.data_size {
        parts.push(format!("{} of sharded data", size_text(bytes)));
    }
    if let Some(documents) = shard.documents {
        parts.push(counted(documents, "document", None));
    }
    if !shard.zones.is_empty() {
        parts.push(format!("zones {}", shard.zones.join(", ")));
    }
    if !shard.primary_of.is_empty() {
        parts.push(format!("primary shard of {}", shard.primary_of.join(", ")));
    }
    format!(
        "- {} ({}{}){}",
        shard.name,
        shard.repl_set.as_ref().map_or_else(String::new, |set| format!("replica set {set}: ")),
        shard.members.join(", "),
        if parts.is_empty() { String::new() } else { format!(": {}", parts.join(", ")) }
    )
}

/// `other - one` as a comparator of `Array.prototype.sort`: larger first.
fn larger_first(one: f64, other: f64) -> Ordering {
    (other - one).partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

fn collection_line(collection: &ShardedCollection) -> String {
    let mut chunks: Vec<(&str, f64)> = collection.chunks.iter().map(|(shard, count)| (shard, count.0)).collect();
    chunks.sort_by(|one, other| larger_first(one.1, other.1));
    let per_shard =
        chunks.iter().map(|(shard, count)| format!("{shard} {}", locale_text(*count))).collect::<Vec<_>>().join(", ");
    let mut data: Vec<(&str, ShardBytes)> = collection
        .data
        .as_ref()
        .map(|data| data.iter().map(|(shard, each)| (shard, *each)).collect())
        .unwrap_or_default();
    data.sort_by(|one, other| larger_first(one.1.size, other.1.size));
    let total = data.iter().fold(0.0, |sum, (_, each)| sum + each.size);
    let data_text = data
        .iter()
        .map(|(shard, each)| {
            format!(
                "{shard} {} / {} docs ({})",
                size_text(each.size),
                locale_text(each.count),
                percent_text(each.size, total)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut parts = vec![
        format!("key {}{}", collection.key, if collection.unique == Some(true) { " unique" } else { "" }),
        if collection.balancing { "balancing on" } else { "BALANCING OFF" }.to_owned(),
        format!(
            "{}{}",
            counted(collection.total_chunks, "chunk", None),
            if per_shard.is_empty() { String::new() } else { format!(" ({per_shard})") }
        ),
    ];
    if let Some(jumbo) = collection.jumbo.filter(|jumbo| truthy(Some(*jumbo))) {
        parts.push(format!("{} JUMBO", locale_text(jumbo)));
    }
    if !data_text.is_empty() {
        parts.push(format!("data {data_text}"));
    }
    parts.extend(balance_text(collection));
    format!("- {}: {}", collection.ns, parts.join("; "))
}

fn balancer_line(reply: &ShardingReply) -> Vec<String> {
    let Some(balancer) = &reply.balancer else {
        return vec![];
    };
    let mut parts = vec![if balancer.enabled {
        match balancer.mode.as_deref() {
            Some(mode) if mode != "full" => format!("Balancer: enabled (mode {mode})"),
            _ => "Balancer: enabled".to_owned(),
        }
    } else {
        "Balancer: DISABLED".to_owned()
    }];
    if let Some(running) = balancer.running {
        parts.push(if running { "a round is running now" } else { "no round running now" }.to_owned());
    }
    if let Some(size) = balancer.chunk_size_mb {
        parts.push(format!("chunk size {} MB", js_number_text(size)));
    }
    vec![format!("{}.", parts.join(", "))]
}

fn event_line(event: &ShardingEvent, read_data: bool) -> String {
    let details = match &event.summary {
        Some(summary) if read_data => format!(": {summary}"),
        _ => String::new(),
    };
    format!(
        "- {} {}{}{}{}{details}",
        event.time,
        if event.failed { "FAILED " } else { "" },
        event.what,
        event.ns.as_ref().map_or_else(String::new, |ns| format!(" {ns}")),
        event.shard.as_ref().map_or_else(String::new, |shard| format!(" on {shard}"))
    )
}

fn event_lines(reply: &ShardingReply, read_data: bool) -> Vec<String> {
    if reply.events.is_none() && reply.events_error.is_none() {
        return vec![];
    }
    let mut sorted: Vec<&ShardingEvent> = reply.events.iter().flatten().collect();
    sorted.sort_by(|one, other| other.failed.cmp(&one.failed).then_with(|| locale_compare(&other.time, &one.time)));
    let failed = sorted.iter().filter(|each| each.failed).count();
    let hidden = if !read_data && !sorted.is_empty() {
        " (the events' details are left out: they quote shard key values and datardo.mcp.readData is off)"
    } else {
        ""
    };
    let mut lines = vec![
        String::new(),
        format!(
            "Recent events (config.changelog and balancer rounds), failures first{}{hidden}:",
            if failed > 0 { format!(" ({failed} failed)") } else { String::new() }
        ),
    ];
    if let Some(error) = &reply.events_error {
        lines.push(if read_data { format!("- could not be read: {error}") } else { "- could not be read".to_owned() });
    }
    if reply.events_error.is_none() && sorted.is_empty() {
        lines.push("- none".to_owned());
    }
    lines.extend(sorted.iter().map(|each| event_line(each, read_data)));
    lines
}

/// What could not be read, `<what>: <the server's text>`; without `readData` only what it was.
fn error_line(error: &str, read_data: bool) -> String {
    match error.find(": ") {
        Some(colon) if !read_data => format!("- {}", error.get(..colon).unwrap_or(error)),
        _ => format!("- {error}"),
    }
}

/// The text of `sharding_status` on a mongos. Without `readData` the details of the recent events, which quote chunk
/// ranges (shard key values), and the server's text of what could not be read are left out; the zones stay as names.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn sharding_text(reply: &ShardingReply, read_data: bool) -> String {
    let mut lines = vec![format!(
        "Sharded cluster{}{}{}.",
        reply.version.as_ref().map_or_else(String::new, |version| format!(" (mongos {version})")),
        reply.config_server.as_ref().map_or_else(String::new, |config| format!(", config servers {config}")),
        reply.routers.map_or_else(String::new, |routers| format!(
            ", {} of {} active in the last minute",
            routers.active,
            counted(routers.total as f64, "mongos router", None)
        ))
    )];
    lines.extend(balancer_line(reply));
    if let Some(migrations) = reply.migrations {
        lines.push(format!(
            "Last 24 hours: {} done, {} failed.",
            counted(migrations.done, "migration", None),
            locale_text(migrations.failed)
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "Shards ({}){}:",
        reply.shards.len(),
        if reply.zones.is_empty() { String::new() } else { format!(", zones {}", reply.zones.join(", ")) }
    ));
    lines.extend(reply.shards.iter().map(shard_line));
    lines.push(String::new());
    lines.push(format!("Sharded collections ({}):", reply.collections.len()));
    if reply.collections.is_empty() {
        lines.push("- none".to_owned());
    } else {
        lines.extend(reply.collections.iter().map(collection_line));
    }
    lines.extend(event_lines(reply, read_data));
    if !reply.errors.is_empty() {
        lines.push(String::new());
        lines.push("Could not be read (missing roles, usually clusterMonitor):".to_owned());
        lines.extend(reply.errors.iter().map(|each| error_line(each, read_data)));
    }
    lines.join("\n")
}
