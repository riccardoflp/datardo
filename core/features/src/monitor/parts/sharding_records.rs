//! Ported from `src/features/monitor/parts/sharding-records.ts`
//! The sharded cluster as `monitor.read-sharding` reads it through a mongos: the balancer, the migrations of the last
//! 24 hours, the routers, the shards, the sharded collections with their chunks, data and zones, and the parts that
//! could not be read (its rules 1 to 8). Ported from Mongoster's `src/sharding.ts › shardingStatus`,
//! `parseShardHost`.

use super::ejson::{
    JsonRecord, date_of, list_of, number_of, record_of, same_json, serialize_optional_js_number, text_of,
};
use super::failure::{failure_of, short_message};
use crate::monitor::oplog_summary::shell_text;
use crate::monitor::types::{index_key_of, index_key_text};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::JsNumber;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The empty object TypeScript's `recordOf` reads where a value is not one.
static EMPTY: LazyLock<JsonRecord> = LazyLock::new(JsonRecord::new);

/// The object a value is, or an empty one.
fn record(value: Option<&Json>) -> &JsonRecord {
    record_of(value).unwrap_or(&EMPTY)
}

/// Whether a field holds this text: `record['_id'] === 'balancer'`.
fn holds_text(record: &JsonRecord, name: &str, text: &str) -> bool {
    record.get(name).and_then(Json::as_str) == Some(text)
}

/// The active window of the balancer.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BalancerWindow {
    /// When it starts, `23:00`.
    pub start: String,
    /// When it stops, `06:00`.
    pub stop: String,
}

/// The balancer of the cluster (glossary, "balancer").
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BalancerState {
    /// `full`, `off`, or the server's own word; absent when neither the status nor the settings say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Whether a round is in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_round: Option<bool>,
    /// How many rounds it made.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub rounds: Option<f64>,
    /// Its active window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<BalancerWindow>,
    /// The size of a chunk, in MB.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub chunk_size_mb: Option<f64>,
    /// Whether the balancer waits for secondaries, when the settings say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_throttle: Option<bool>,
    /// Its document of `config.settings`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Json>,
}

/// The data of a collection on one shard.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShardData {
    /// The shard.
    pub shard: String,
    /// The bytes it owns.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    /// The documents it owns.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// A zone range of a sharded collection, its bounds in mongosh syntax.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ZoneRange {
    /// The zone.
    pub zone: String,
    /// Its lower bound.
    pub min: String,
    /// Its upper bound.
    pub max: String,
}

/// The balancer's verdict on a collection, from `balancerCollectionStatus`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BalancerVerdict {
    /// Whether the collection is as the balancer wants it.
    pub compliant: bool,
    /// The first violation, when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub violation: Option<String>,
}

/// A sharded collection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardedCollection {
    /// Its namespace.
    pub namespace: String,
    /// The shard key in mongosh syntax: `{ customerId: 1, _id: "hashed" }`.
    pub key: String,
    /// Whether the shard key is unique.
    pub unique: bool,
    /// Whether the balancer may move its chunks: on unless `noBalance` is true.
    pub balancing: bool,
    /// The chunks per shard, in the order the shards appear.
    pub chunks: Vec<(String, JsNumber)>,
    /// The chunks in all.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_chunks: f64,
    /// The jumbo chunks.
    #[serde(serialize_with = "serialize_js_number")]
    pub jumbo: f64,
    /// Its data per shard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Vec<ShardData>>,
    /// Its zone ranges.
    pub zones: Vec<ZoneRange>,
    /// The balancer's verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<BalancerVerdict>,
    /// Its document of `config.collections`.
    pub record: Json,
}

/// A shard of the cluster (glossary, "shard").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shard {
    /// Its name.
    pub name: String,
    /// Its host, as `listShards` writes it.
    pub host: String,
    /// Its replica set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_set: Option<String>,
    /// Its members.
    pub members: Vec<String>,
    /// Its state.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub state: Option<f64>,
    /// Whether it is being removed.
    pub draining: bool,
    /// Its zones.
    pub zones: Vec<String>,
    /// Its chunks, when they were read.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub chunks: Option<f64>,
    /// The sums of the sharded collections' data on it; absent when no collection's data was read.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub data_size: Option<f64>,
    /// The documents of the sharded collections on it.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub documents: Option<f64>,
    /// The databases it is the primary shard of.
    pub primary_of: Vec<String>,
    /// Its document of `listShards`.
    pub record: Json,
}

/// The migrations of the last 24 hours.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Migrations {
    /// Those done.
    #[serde(serialize_with = "serialize_js_number")]
    pub done: f64,
    /// Those that failed.
    #[serde(serialize_with = "serialize_js_number")]
    pub failed: f64,
    /// The balancer rounds with errors.
    #[serde(serialize_with = "serialize_js_number")]
    pub failed_rounds: f64,
}

/// The routers of the cluster.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Routers {
    /// Those that pinged less than a minute before the read.
    pub active: usize,
    /// All of them.
    pub total: usize,
}

/// The sharded cluster behind a mongos.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardedCluster {
    /// The version of the mongos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The config servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_server: Option<String>,
    /// The balancer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balancer: Option<BalancerState>,
    /// The migrations of the last 24 hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrations: Option<Migrations>,
    /// The routers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routers: Option<Routers>,
    /// The shards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shards: Option<Vec<Shard>>,
    /// The sharded collections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collections: Option<Vec<ShardedCollection>>,
    /// The zones.
    pub zones: Vec<String>,
    /// The parts that could not be read, as `<part> (<what>): <the server's message>`.
    pub errors: Vec<String>,
    /// Set when the data per shard is of the first 100 collections only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_limited_to: Option<usize>,
}

/// A router is active when its ping is less than this old, in milliseconds.
pub const ROUTER_PING_MS: f64 = 60_000.0;

/// The replica set and the members of a shard's host.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShardHost {
    /// The replica set, before the slash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_set: Option<String>,
    /// The members.
    pub members: Vec<String>,
}

/// The replica set and the members of a shard's host: `rs0/a:27018,b:27018`, or `a:27018` alone.
#[must_use]
pub fn shard_host(host: &str) -> ShardHost {
    let (replica_set, list) = match host.split_once('/') {
        Some((set, list)) => (Some(set.to_owned()), list),
        None => (None, host),
    };
    let members = list.split(',').filter(|member| !member.is_empty()).map(str::to_owned).collect();
    ShardHost { replica_set, members }
}

/// The line of a part whose read failed: `chunks (config.chunks): not authorized on config`.
#[must_use]
pub fn part_error(part: &str, reply: &Json) -> Vec<String> {
    failure_of(reply).map(|failure| format!("{part}: {}", short_message(&failure.message))).into_iter().collect()
}

fn documents(reply: &Json) -> Vec<&JsonRecord> {
    if failure_of(reply).is_some() {
        Vec::new()
    } else {
        list_of(reply).iter().map(|each| record(Some(each))).collect()
    }
}

/// The balancer, from `balancerStatus`, the documents of `config.settings` and `serverStatus` (rule 1).
#[must_use]
pub fn balancer_of(status: &Json, settings: &Json, server: &Json) -> Option<BalancerState> {
    let read = if failure_of(status).is_none() { Some(record(Some(status))) } else { None };
    let documents_of = documents(settings);
    let balancer = documents_of.iter().find(|each| holds_text(each, "_id", "balancer")).copied();
    let chunk_size = documents_of.iter().find(|each| holds_text(each, "_id", "chunksize")).copied();
    if read.is_none() && balancer.is_none() {
        return None;
    }
    let window = record(balancer.and_then(|balancer| balancer.get("activeWindow")));
    let start = text_of(window.get("start"));
    let stop = text_of(window.get("stop"));
    let mode = read.and_then(|read| text_of(read.get("mode"))).map(str::to_owned).or_else(|| {
        balancer.map(|balancer| {
            let off = balancer.get("stopped") == Some(&Json::Bool(true)) || holds_text(balancer, "mode", "off");
            if off { "off" } else { "full" }.to_owned()
        })
    });
    let max_bytes = number_of(record(record(Some(server)).get("sharding")).get("maxChunkSizeInBytes"));
    let chunk_size_mb = number_of(chunk_size.and_then(|chunk_size| chunk_size.get("value")))
        .or_else(|| max_bytes.map(|bytes| bytes / 1024.0 / 1024.0));
    let throttle = balancer.and_then(|balancer| balancer.get("_secondaryThrottle"));
    Some(BalancerState {
        mode,
        in_round: read.and_then(|read| read.get("inBalancerRound")).and_then(Json::as_bool),
        rounds: number_of(read.and_then(|read| read.get("numBalancerRounds"))),
        window: match (start, stop) {
            (Some(start), Some(stop)) => Some(BalancerWindow { start: start.to_owned(), stop: stop.to_owned() }),
            _ => None,
        },
        chunk_size_mb,
        secondary_throttle: throttle.map(|throttle| *throttle != Json::Bool(false)),
        settings: balancer.map(|balancer| Json::Object(balancer.clone())),
    })
}

/// Done and failed migrations, from the groups of `config.changelog`, and the rounds with errors (rule 2).
#[must_use]
pub fn migrations_of(groups: &Json, rounds: &Json) -> Option<Migrations> {
    if failure_of(groups).is_some() {
        return None;
    }
    let list = documents(groups);
    let count = |what: &str, ok: Option<bool>| -> f64 {
        list.iter()
            .filter(|group| {
                let id = record(group.get("_id"));
                holds_text(id, "what", what) && ok.is_none_or(|ok| id.get("ok") == Some(&Json::Bool(ok)))
            })
            .map(|group| number_of(group.get("n")).unwrap_or(0.0))
            .sum()
    };
    Some(Migrations {
        done: count("moveChunk.commit", None),
        failed: count("moveChunk.error", None).max(count("moveChunk.from", Some(false))),
        failed_rounds: if failure_of(rounds).is_none() { number_of(rounds).unwrap_or(0.0) } else { 0.0 },
    })
}

/// The routers and how many pinged less than 60 seconds before `at` (rule 3).
#[must_use]
pub fn routers_of(reply: &Json, at: f64) -> Option<Routers> {
    if failure_of(reply).is_some() {
        return None;
    }
    let pings: Vec<f64> = documents(reply).iter().map(|router| date_of(router.get("ping")).unwrap_or(0.0)).collect();
    Some(Routers { active: pings.iter().filter(|ping| at - **ping < ROUTER_PING_MS).count(), total: pings.len() })
}

/// The data per shard of each namespace, from `$shardedDataDistribution`.
#[must_use]
pub fn distribution_of(reply: &Json) -> BTreeMap<String, Vec<ShardData>> {
    documents(reply)
        .into_iter()
        .map(|each| {
            let shards = list_of(each.get("shards"))
                .iter()
                .map(|shard| {
                    let fields = record(Some(shard));
                    ShardData {
                        shard: text_of(fields.get("shardName")).unwrap_or_default().to_owned(),
                        size: number_of(fields.get("ownedSizeBytes")).unwrap_or(0.0),
                        count: number_of(fields.get("numOwnedDocuments")).unwrap_or(0.0),
                    }
                })
                .collect();
            (text_of(each.get("ns")).unwrap_or_default().to_owned(), shards)
        })
        .collect()
}

/// The chunks per shard, their total and the jumbo chunks of a collection.
fn chunks_of(record_: &JsonRecord, groups: &[&JsonRecord]) -> (Vec<(String, JsNumber)>, f64, f64) {
    let namespace = text_of(record_.get("_id")).unwrap_or_default();
    let mut chunks: Vec<(String, JsNumber)> = Vec::new();
    let mut jumbo = 0.0;
    for group in groups {
        let id = record(group.get("_id"));
        let mine = match id.get("uuid") {
            Some(uuid) if !uuid.is_null() => same_json(Some(uuid), record_.get("uuid")),
            _ => holds_text(id, "ns", namespace),
        };
        if mine {
            let shard = text_of(id.get("shard")).unwrap_or_default();
            let n = number_of(group.get("n")).unwrap_or(0.0);
            match chunks.iter_mut().find(|(known, _)| known == shard) {
                Some((_, count)) => count.0 += n,
                None => chunks.push((shard.to_owned(), JsNumber(n))),
            }
            jumbo += number_of(group.get("jumbo")).unwrap_or(0.0);
        }
    }
    let total = chunks.iter().map(|(_, count)| count.0).sum();
    (chunks, total, jumbo)
}

/// The sharded collections, from `config.collections`, the groups of chunks, the zone ranges and the data per shard
/// (rule 4); without the data (its read failed), no collection has any.
#[must_use]
pub fn collections_of(
    reply: &Json,
    chunk_groups: &Json,
    tags: &Json,
    data: Option<&BTreeMap<String, Vec<ShardData>>>,
) -> Option<Vec<ShardedCollection>> {
    if failure_of(reply).is_some() {
        return None;
    }
    let groups = documents(chunk_groups);
    let ranges = documents(tags);
    let null = Json::Null;
    Some(
        documents(reply)
            .into_iter()
            .map(|record_| {
                let namespace = text_of(record_.get("_id")).unwrap_or_default().to_owned();
                let shard_data = data.map(|data| data.get(&namespace).cloned().unwrap_or_default());
                let (chunks, total_chunks, jumbo) = chunks_of(record_, &groups);
                ShardedCollection {
                    key: index_key_text(&index_key_of(record_.get("key").unwrap_or(&null))),
                    unique: record_.get("unique") == Some(&Json::Bool(true)),
                    balancing: record_.get("noBalance") != Some(&Json::Bool(true)),
                    chunks,
                    total_chunks,
                    jumbo,
                    data: shard_data,
                    zones: ranges
                        .iter()
                        .filter(|range| holds_text(range, "ns", &namespace))
                        .map(|range| ZoneRange {
                            zone: text_of(range.get("tag")).unwrap_or_default().to_owned(),
                            min: shell_text(range.get("min").unwrap_or(&null)),
                            max: shell_text(range.get("max").unwrap_or(&null)),
                        })
                        .collect(),
                    verdict: None,
                    record: Json::Object(record_.clone()),
                    namespace,
                }
            })
            .collect(),
    )
}

/// The shards, with their chunks and the databases they are primary of (`listShards`, the groups of chunks,
/// `config.databases`).
#[must_use]
pub fn shards_of(reply: &Json, chunk_groups: &Json, databases: &Json) -> Option<Vec<Shard>> {
    if failure_of(reply).is_some() {
        return None;
    }
    let chunks_read = failure_of(chunk_groups).is_none();
    let mut chunks: Vec<(String, f64)> = Vec::new();
    for group in documents(chunk_groups) {
        let shard = text_of(record(group.get("_id")).get("shard")).unwrap_or_default();
        let n = number_of(group.get("n")).unwrap_or(0.0);
        match chunks.iter_mut().find(|(known, _)| known == shard) {
            Some((_, count)) => *count += n,
            None => chunks.push((shard.to_owned(), n)),
        }
    }
    let mut primaries: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for database in documents(databases) {
        let primary = text_of(database.get("primary")).unwrap_or_default().to_owned();
        primaries.entry(primary).or_default().push(text_of(database.get("_id")).unwrap_or_default().to_owned());
    }
    Some(
        list_of(record(Some(reply)).get("shards"))
            .iter()
            .map(|each| {
                let record_ = record(Some(each));
                let name = text_of(record_.get("_id")).unwrap_or_default().to_owned();
                let host = text_of(record_.get("host")).unwrap_or_default().to_owned();
                let ShardHost { replica_set, members } = shard_host(&host);
                let mut primary_of = primaries.get(&name).cloned().unwrap_or_default();
                primary_of.sort();
                Shard {
                    replica_set,
                    members,
                    state: number_of(record_.get("state")),
                    draining: record_.get("draining") == Some(&Json::Bool(true)),
                    zones: list_of(record_.get("tags")).iter().filter_map(Json::as_str).map(str::to_owned).collect(),
                    chunks: chunks_read
                        .then(|| chunks.iter().find(|(shard, _)| *shard == name).map_or(0.0, |(_, count)| *count)),
                    data_size: None,
                    documents: None,
                    primary_of,
                    record: Json::Object(record_.clone()),
                    name,
                    host,
                }
            })
            .collect(),
    )
}

/// The shards with the sums of the data of the sharded collections on each; unknown when no data was read.
#[must_use]
pub fn with_shard_data(shards: Option<&[Shard]>, collections: Option<&[ShardedCollection]>) -> Option<Vec<Shard>> {
    let collections = collections.unwrap_or_default();
    let known = collections.iter().any(|collection| collection.data.is_some());
    shards.map(|shards| {
        shards
            .iter()
            .map(|shard| {
                let mut rest = Shard { data_size: None, documents: None, ..shard.clone() };
                if known {
                    let on: Vec<&ShardData> = collections
                        .iter()
                        .flat_map(|collection| collection.data.iter().flatten())
                        .filter(|data| data.shard == shard.name)
                        .collect();
                    rest.data_size = Some(on.iter().map(|data| data.size).sum());
                    rest.documents = Some(on.iter().map(|data| data.count).sum());
                }
                rest
            })
            .collect()
    })
}

/// The distinct zones of the shards and of the ranges, sorted (rule 6).
#[must_use]
pub fn zones_of(shards: Option<&[Shard]>, tags: &Json) -> Vec<String> {
    let mut zones: Vec<String> =
        shards.unwrap_or_default().iter().flat_map(|shard| shard.zones.iter().cloned()).collect();
    zones.extend(documents(tags).iter().filter_map(|range| text_of(range.get("tag"))).map(str::to_owned));
    zones.sort();
    zones.dedup();
    zones
}

/// The balancer's verdict on a collection, from the reply of `balancerCollectionStatus`.
#[must_use]
pub fn verdict_of(reply: &Json) -> BalancerVerdict {
    let fields = record(Some(reply));
    BalancerVerdict {
        compliant: fields.get("balancerCompliant") == Some(&Json::Bool(true)),
        violation: text_of(fields.get("firstComplianceViolation")).map(str::to_owned),
    }
}

/// The data per shard of a collection, from its `$collStats`: one document per shard.
#[must_use]
pub fn coll_stats_data_of(reply: &Json) -> Vec<ShardData> {
    documents(reply)
        .into_iter()
        .map(|each| {
            let storage = record(each.get("storageStats"));
            ShardData {
                shard: text_of(each.get("shard")).unwrap_or_default().to_owned(),
                size: number_of(storage.get("size")).unwrap_or(0.0),
                count: number_of(storage.get("count")).unwrap_or(0.0),
            }
        })
        .collect()
}

/// The config servers: `configsvrConnectionString` of `serverStatus`, else the `config` entry of `getShardMap`
/// (rule 7).
#[must_use]
pub fn config_server_of(server: &Json, shard_map: Option<&Json>) -> Option<String> {
    let from_status = text_of(record(record(Some(server)).get("sharding")).get("configsvrConnectionString"));
    from_status.or_else(|| text_of(record(record(shard_map).get("map")).get("config"))).map(str::to_owned)
}
