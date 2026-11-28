//! Ported from `src/features/monitor/read-sharding.ts`
//! Feature: monitor.read-sharding
//!
//! The kind of server and, through a mongos, its shards, sharded collections, chunks, zones, balancer and the
//! migrations of the last 24 hours. Its steps, by `step`:
//!
//! - `hello` sends `db.adminCommand({ hello: 1 })`: a mongos, a config server, a standalone server, or a replica set
//!   member, which the step `sharding-state` (with `me`) tells apart from a member of a shard;
//! - `cluster` sends the 13 requests of the card, each allowed to fail alone; the 24 hours and the routers' pings are
//!   counted from `at` (milliseconds since 1970), else from the time the request is made, else, in `parse`, from the
//!   `localTime` of `serverStatus`;
//! - `collections`, on a full read only, sends `balancerCollectionStatus` for the namespaces of `verdicts` and the
//!   `$collStats` of the namespaces of `collStats`, as [`collection_steps`] cuts them, 8 at a time;
//! - `shard-map` sends `getShardMap`, when `serverStatus` did not name the config servers.
//!
//! [`complete_cluster`] puts the steps together and [`merge_sharding`] keeps, on a read that is not full, what the
//! last full read found (rule 9).
//!
//! A continuing read (D84). Started with `{ connection, full, at }` and no `step`, as the Sharding section starts it,
//! it reads every step in turn (`parts/sharding_reading.rs › next_sharding_read`): each call carries in `run` what the
//! calls before it answered, sends nothing, and the last sends the server and the cluster ([`ShardingResult`]). The read
//! then pauses, keeping in `merge` the cluster a read that is not full is merged with: a full read keeps its own, a
//! read that is not full keeps the one it was merged with. The automatic refresh resumes it with `{ full: false, at }`;
//! `resume: true` starts a new run, from `hello`, with only `merge` from the run before. Started with a `step` and no
//! `run` (the tool `sharding_status`, the after of the balancer's buttons), it reads that step alone and gives what the
//! step read ([`ShardingRead`]). Ported from Mongoster's `src/sharding.ts › shardingStatus`, `formatShardKey`,
//! `parseShardHost`.

use super::parts::ejson::{date, date_of, int, list_of, record_of};
use super::parts::failure::{Failure, PartRead, failure_of, short_message};
use super::parts::requests::{
    CLUSTER_TIME_LIMIT_MS, CollectionCall, admin_command, collection_call, engine_read, split_namespace,
};
use super::parts::sharding_reading::{
    ShardingInput, ShardingResult, next_sharding_read, nothing_sharded, sharding_of, with_sharding_reply,
};
use super::parts::sharding_records::{
    BalancerVerdict, ShardData, ShardedCluster, ShardedCollection, balancer_of, coll_stats_data_of, collections_of,
    config_server_of, distribution_of, migrations_of, part_error, routers_of, shards_of, verdict_of, with_shard_data,
    zones_of,
};
use super::text::sharding::parts;
use super::types::{is_on, number_arg, read_connection, text_arg};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many collections a full read asks the balancer's verdict (and, before 6.0.3, the `$collStats`) of.
pub const COLLECTIONS_AT_MOST: usize = 100;

/// How many of those requests are in flight at once.
pub const COLLECTIONS_AT_ONCE: usize = 8;

/// A day, in milliseconds: the migrations counted are those of the last 24 hours.
const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// What the server is, as `hello` and `shardingState` say.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ShardingServer {
    /// A mongos.
    Mongos,
    /// A config server.
    ConfigServer {
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
    },
    /// A member of a shard.
    ShardMember {
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
        /// The shard.
        shard: String,
        /// The config servers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        config_server: Option<String>,
    },
    /// A member of a replica set.
    ReplicaSet {
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
    },
    /// A standalone server.
    Standalone {
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
    },
}

/// What the step `collections` gives for one namespace.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CollectionRead {
    /// The namespace.
    pub namespace: String,
    /// The balancer's verdict, when it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<PartRead<BalancerVerdict>>,
    /// The data per shard, when it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<PartRead<Vec<ShardData>>>,
}

/// What the step `cluster` gives: the cluster, and the failure of `$shardedDataDistribution` when it failed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterRead {
    /// The cluster.
    pub cluster: ShardedCluster,
    /// The failure of the data per shard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_failure: Option<Failure>,
}

/// What a step gives. A `replica-set` of the step `hello` is then asked `shardingState`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ShardingRead {
    /// What `hello` says.
    Hello {
        /// The server, or the failure of `hello`.
        server: PartRead<ShardingServer>,
    },
    /// What `shardingState` says.
    ShardingState {
        /// The server.
        server: ShardingServer,
    },
    /// The cluster.
    Cluster(Box<ClusterRead>),
    /// The verdicts and the data of some collections.
    Collections {
        /// Per namespace.
        collections: Vec<CollectionRead>,
    },
    /// What `getShardMap` says.
    ShardMap {
        /// The config servers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        config_server: Option<String>,
    },
}

fn config_call(collection: &str, method: &str, arguments: Vec<Json>, time_limit_ms: Option<u64>) -> MongoRequest {
    collection_call(CollectionCall {
        database: "config".to_owned(),
        collection: collection.to_owned(),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms,
    })
}

fn chunk_groups() -> Json {
    json!([{
        "$group": {
            "_id": { "uuid": "$uuid", "ns": "$ns", "shard": "$shard" },
            "n": { "$sum": int(1.0) },
            "jumbo": { "$sum": { "$cond": [{ "$eq": ["$jumbo", true] }, int(1.0), int(0.0)] } },
        },
    }])
}

fn migration_groups(since: Json) -> Json {
    json!([
        { "$match": { "time": { "$gte": since },
            "what": { "$in": ["moveChunk.commit", "moveChunk.from", "moveChunk.error"] } } },
        { "$group": { "_id": { "what": "$what", "ok": { "$eq": ["$details.note", "success"] } },
            "n": { "$sum": int(1.0) } } },
    ])
}

fn server_status_parts() -> Json {
    json!({
        "serverStatus": int(1.0),
        "repl": int(0.0),
        "metrics": int(0.0),
        "locks": int(0.0),
        "opcounters": int(0.0),
        "opcountersRepl": int(0.0),
        "network": int(0.0),
        "connections": int(0.0),
        "mem": int(0.0),
        "extra_info": int(0.0),
    })
}

/// The 13 requests of a mongos, in the order of the card.
#[must_use]
pub fn cluster_requests(at: f64) -> Vec<MongoRequest> {
    let since = date(at - DAY_MS);
    let cluster = Some(CLUSTER_TIME_LIMIT_MS);
    vec![
        admin_command(json!({ "buildInfo": int(1.0) }), None),
        admin_command(json!({ "listShards": int(1.0) }), None),
        admin_command(json!({ "balancerStatus": int(1.0) }), None),
        config_call("settings", "find", vec![json!({})], None),
        config_call(
            "collections",
            "find",
            vec![json!({ "dropped": { "$ne": true } }), json!({ "sort": { "_id": int(1.0) } })],
            None,
        ),
        config_call("chunks", "aggregate", vec![chunk_groups()], cluster),
        config_call("tags", "find", vec![json!({}), json!({ "sort": { "ns": int(1.0), "min": int(1.0) } })], None),
        config_call("databases", "find", vec![json!({}), json!({ "projection": { "primary": int(1.0) } })], None),
        admin_command(server_status_parts(), None),
        config_call("changelog", "aggregate", vec![migration_groups(since.clone())], cluster),
        config_call(
            "actionlog",
            "countDocuments",
            vec![json!({ "time": { "$gte": since },
                "$or": [{ "details.errorOccured": true }, { "details.errorOccurred": true }] })],
            cluster,
        ),
        config_call("mongos", "find", vec![json!({}), json!({ "projection": { "ping": int(1.0) } })], None),
        MongoRequest {
            database: "admin".to_owned(),
            collection: None,
            method: "aggregate".to_owned(),
            arguments: vec![json!([{ "$shardedDataDistribution": {} }])],
            limit: None,
            time_limit_ms: cluster,
            session: None,
        },
    ]
}

fn namespaces_arg(args: &Json, name: &str) -> Vec<String> {
    list_of(record_of(args).and_then(|record| record.get(name)))
        .iter()
        .filter_map(Json::as_str)
        .map(str::to_owned)
        .collect()
}

fn coll_stats_call(namespace: &str) -> MongoRequest {
    let (database, collection) = split_namespace(namespace);
    collection_call(CollectionCall {
        database,
        collection,
        method: "aggregate".to_owned(),
        arguments: vec![json!([
            { "$collStats": { "storageStats": {} } },
            { "$project": { "shard": int(1.0), "storageStats.size": int(1.0), "storageStats.count": int(1.0) } },
        ])],
        limit: None,
        time_limit_ms: Some(CLUSTER_TIME_LIMIT_MS),
    })
}

/// The step a call reads: its `step`, `hello` without one. The first call of a resumed run reads `hello`, whatever step
/// the arguments kept.
fn step_of(args: &Json) -> &str {
    if is_on(args, "resume") { "hello" } else { text_arg(args, "step").unwrap_or("hello") }
}

/// Feature: monitor.read-sharding — the requests of the step.
///
/// # Errors
/// Never.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = read_connection(args);
    let requests = match step_of(args) {
        "sharding-state" => vec![admin_command(json!({ "shardingState": int(1.0) }), None)],
        "cluster" => cluster_requests(number_arg(args, "at").unwrap_or(context.now)),
        "collections" => namespaces_arg(args, "verdicts")
            .iter()
            .map(|namespace| admin_command(json!({ "balancerCollectionStatus": namespace }), None))
            .chain(namespaces_arg(args, "collStats").iter().map(|namespace| coll_stats_call(namespace)))
            .collect(),
        "shard-map" => vec![admin_command(json!({ "getShardMap": int(1.0) }), None)],
        _ => vec![admin_command(json!({ "hello": int(1.0) }), None)],
    };
    Ok(ReadStart::Request(engine_read(&connection, requests)))
}

/// What `hello` says the server is (a replica set member until `shardingState` says more).
#[must_use]
pub fn sharding_server_of(hello: &Json) -> ShardingServer {
    let fields = record_of(hello);
    let get = |name: &str| fields.and_then(|fields| fields.get(name));
    let me = get("me").and_then(Json::as_str).map(str::to_owned);
    if get("msg").and_then(Json::as_str) == Some("isdbgrid") {
        return ShardingServer::Mongos;
    }
    if get("configsvr").is_some() {
        return ShardingServer::ConfigServer { me };
    }
    if get("setName").and_then(Json::as_str).is_none() {
        ShardingServer::Standalone { me }
    } else {
        ShardingServer::ReplicaSet { me }
    }
}

/// A member of a shard when `shardingState` says so; a replica set member otherwise, or when it is refused.
#[must_use]
pub fn shard_member_of(reply: &Json, me: Option<&str>) -> ShardingServer {
    let fields = record_of(reply);
    let get = |name: &str| fields.and_then(|fields| fields.get(name));
    let me = me.map(str::to_owned);
    let shard = get("shardName").and_then(Json::as_str);
    match shard {
        Some(shard) if failure_of(reply).is_none() && get("enabled") == Some(&Json::Bool(true)) => {
            ShardingServer::ShardMember {
                me,
                shard: shard.to_owned(),
                config_server: get("configServer").and_then(Json::as_str).map(str::to_owned),
            }
        }
        _ => ShardingServer::ReplicaSet { me },
    }
}

/// The reply at a place, `null` when there is none (`undefined` in TypeScript).
fn reply_at(replies: &[Json], index: usize) -> &Json {
    static NULL: Json = Json::Null;
    replies.get(index).unwrap_or(&NULL)
}

/// The cluster from the 13 replies of a mongos, read at `at` (rules 1 to 8).
#[must_use]
pub fn cluster_of(replies: &[Json], at: f64) -> ShardedCluster {
    let reply = |index| reply_at(replies, index);
    let (build, shard_list, status, settings, collection_list) = (reply(0), reply(1), reply(2), reply(3), reply(4));
    let (chunks, tags, databases, server) = (reply(5), reply(6), reply(7), reply(8));
    let (changelog, actionlog, routers, distribution) = (reply(9), reply(10), reply(11), reply(12));
    let data = failure_of(distribution).is_none().then(|| distribution_of(distribution));
    let collections = collections_of(collection_list, chunks, tags, data.as_ref());
    let shards = with_shard_data(shards_of(shard_list, chunks, databases).as_deref(), collections.as_deref());
    let version = if failure_of(build).is_none() {
        record_of(build).and_then(|build| build.get("version")).and_then(Json::as_str).map(str::to_owned)
    } else {
        None
    };
    let errors = [
        part_error(parts::SHARDS, shard_list),
        part_error(parts::BALANCER, status),
        part_error(parts::SETTINGS, settings),
        part_error(parts::COLLECTIONS, collection_list),
        part_error(parts::CHUNKS, chunks),
        part_error(parts::ZONES, tags),
        part_error(parts::MIGRATIONS, changelog),
    ]
    .concat();
    ShardedCluster {
        version,
        config_server: config_server_of(server, None),
        balancer: balancer_of(status, settings, server),
        migrations: migrations_of(changelog, actionlog),
        routers: routers_of(routers, at),
        zones: zones_of(shards.as_deref(), tags),
        shards,
        collections,
        errors,
        data_limited_to: None,
    }
}

/// What the step `collections` gives, from its replies: the verdicts first, then the `$collStats`.
#[must_use]
pub fn collection_reads_of(replies: &[Json], args: &Json) -> Vec<CollectionRead> {
    let verdicts = namespaces_arg(args, "verdicts");
    let coll_stats = namespaces_arg(args, "collStats");
    let mut reads: Vec<CollectionRead> = Vec::new();
    for (index, namespace) in verdicts.iter().enumerate() {
        let reply = reply_at(replies, index);
        let verdict = match failure_of(reply) {
            None => PartRead::Read { value: verdict_of(reply) },
            Some(failure) => PartRead::Failed { failure },
        };
        let read = CollectionRead { namespace: namespace.clone(), verdict: Some(verdict), data: None };
        match reads.iter_mut().find(|each| each.namespace == *namespace) {
            Some(known) => *known = read,
            None => reads.push(read),
        }
    }
    for (index, namespace) in coll_stats.iter().enumerate() {
        let reply = reply_at(replies, verdicts.len() + index);
        let data = match failure_of(reply) {
            None => PartRead::Read { value: coll_stats_data_of(reply) },
            Some(failure) => PartRead::Failed { failure },
        };
        match reads.iter_mut().find(|each| each.namespace == *namespace) {
            Some(known) => known.data = Some(data),
            None => reads.push(CollectionRead { namespace: namespace.clone(), verdict: None, data: Some(data) }),
        }
    }
    reads
}

/// What the step gives, from the replies as JSON.
#[must_use]
pub fn sharding_read(replies: &[Json], args: &Json) -> ShardingRead {
    match step_of(args) {
        "sharding-state" => {
            ShardingRead::ShardingState { server: shard_member_of(reply_at(replies, 0), text_arg(args, "me")) }
        }
        "cluster" => {
            let data_failure = failure_of(reply_at(replies, 12));
            let at = number_arg(args, "at")
                .or_else(|| date_of(record_of(reply_at(replies, 8)).and_then(|server| server.get("localTime"))))
                .unwrap_or(0.0);
            ShardingRead::Cluster(Box::new(ClusterRead { cluster: cluster_of(replies, at), data_failure }))
        }
        "collections" => ShardingRead::Collections { collections: collection_reads_of(replies, args) },
        "shard-map" => {
            let reply = reply_at(replies, 0);
            let config_server =
                if failure_of(reply).is_none() { config_server_of(&Json::Null, Some(reply)) } else { None };
            ShardingRead::ShardMap { config_server }
        }
        _ => {
            let reply = reply_at(replies, 0);
            let server = match failure_of(reply) {
                None => PartRead::Read { value: sharding_server_of(reply) },
                Some(failure) => PartRead::Failed { failure },
            };
            ShardingRead::Hello { server }
        }
    }
}

/// Feature: monitor.read-sharding — what the step gives.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&sharding_read(&replies, args)))
}

/// The arguments of the steps `collections` of a full read: the first 100 sharded collections, 8 at a time, with
/// their `$collStats` too when `$shardedDataDistribution` failed. A read that is not full has none.
#[must_use]
pub fn collection_steps(connection: &ConnectionId, read: &ClusterRead, full: bool) -> Vec<Json> {
    if !full {
        return Vec::new();
    }
    let namespaces: Vec<&str> = read
        .cluster
        .collections
        .iter()
        .flatten()
        .take(COLLECTIONS_AT_MOST)
        .map(|each| each.namespace.as_str())
        .collect();
    namespaces
        .chunks(COLLECTIONS_AT_ONCE)
        .map(|batch| {
            let coll_stats: &[&str] = if read.data_failure.is_none() { &[] } else { batch };
            json!({ "connection": connection, "step": "collections", "verdicts": batch, "collStats": coll_stats })
        })
        .collect()
}

fn failure_line<T>(part: &str, reads: &[Option<&PartRead<T>>]) -> Vec<String> {
    let asked: Vec<&PartRead<T>> = reads.iter().flatten().copied().collect();
    let failures: Vec<&Failure> = asked
        .iter()
        .filter_map(|read| match read {
            PartRead::Failed { failure } => Some(failure),
            PartRead::Read { .. } => None,
        })
        .collect();
    match failures.first() {
        Some(first) if !asked.is_empty() && failures.len() == asked.len() => {
            vec![format!("{part}: {}", short_message(&first.message))]
        }
        _ => Vec::new(),
    }
}

/// The cluster of a full read: its collections with their verdicts and the data `$collStats` gave (rules 4, 5, 8).
#[must_use]
pub fn complete_cluster(read: &ClusterRead, reads: &[CollectionRead]) -> ShardedCluster {
    let collections: Option<Vec<ShardedCollection>> = read.cluster.collections.as_ref().map(|collections| {
        collections
            .iter()
            .map(|collection| {
                let found = reads.iter().rev().find(|each| each.namespace == collection.namespace);
                let verdict = match found.and_then(|found| found.verdict.as_ref()) {
                    Some(PartRead::Read { value }) => Some(value.clone()),
                    _ => None,
                };
                let data = collection.data.clone().or_else(|| match found.and_then(|found| found.data.as_ref()) {
                    Some(PartRead::Read { value }) => Some(value.clone()),
                    _ => None,
                });
                ShardedCollection {
                    verdict: verdict.or_else(|| collection.verdict.clone()),
                    data,
                    ..collection.clone()
                }
            })
            .collect()
    });
    let data_reads: Vec<Option<&PartRead<Vec<ShardData>>>> = reads.iter().map(|each| each.data.as_ref()).collect();
    let verdict_reads: Vec<Option<&PartRead<BalancerVerdict>>> =
        reads.iter().map(|each| each.verdict.as_ref()).collect();
    let mut errors = read.cluster.errors.clone();
    if read.data_failure.is_some() {
        errors.extend(failure_line(parts::DATA, &data_reads));
    }
    errors.extend(failure_line(parts::VERDICTS, &verdict_reads));
    let limited = read.data_failure.is_some() && collections.as_ref().map_or(0, Vec::len) > COLLECTIONS_AT_MOST;
    let shards = with_shard_data(read.cluster.shards.as_deref(), collections.as_deref());
    ShardedCluster {
        collections: collections.or_else(|| read.cluster.collections.clone()),
        shards: shards.or_else(|| read.cluster.shards.clone()),
        errors,
        data_limited_to: if limited { Some(COLLECTIONS_AT_MOST) } else { read.cluster.data_limited_to },
        ..read.cluster.clone()
    }
}

/// The cluster of a read that is not full, with the verdicts, the data and the two errors of the last full read.
#[must_use]
pub fn merge_sharding(previous: Option<&ShardedCluster>, current: &ShardedCluster) -> ShardedCluster {
    let Some(previous) = previous else {
        return current.clone();
    };
    let kept = previous.collections.as_deref().unwrap_or_default();
    let collections: Option<Vec<ShardedCollection>> = current.collections.as_ref().map(|collections| {
        collections
            .iter()
            .map(|collection| {
                let last = kept.iter().rev().find(|each| each.namespace == collection.namespace);
                let verdict = last.and_then(|last| last.verdict.clone());
                let data = collection.data.clone().or_else(|| last.and_then(|last| last.data.clone()));
                ShardedCollection {
                    verdict: verdict.or_else(|| collection.verdict.clone()),
                    data,
                    ..collection.clone()
                }
            })
            .collect()
    });
    let data_prefix = format!("{}:", parts::DATA);
    let verdicts_prefix = format!("{}:", parts::VERDICTS);
    let last_errors =
        previous.errors.iter().filter(|line| line.starts_with(&data_prefix) || line.starts_with(&verdicts_prefix));
    let from_last = current.collections.iter().flatten().any(|each| each.data.is_none());
    let shards = with_shard_data(current.shards.as_deref(), collections.as_deref());
    ShardedCluster {
        collections: collections.or_else(|| current.collections.clone()),
        shards: shards.or_else(|| current.shards.clone()),
        errors: current.errors.iter().chain(last_errors).cloned().collect(),
        data_limited_to: match previous.data_limited_to {
            Some(limit) if from_last => Some(limit),
            _ => current.data_limited_to,
        },
        ..current.clone()
    }
}

/// What the arguments of a call carry from the calls and the runs before it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
struct ShardingCarried {
    /// What the calls of the run before this one answered, in order: none on the first call of a run, and on a step
    /// read alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<Vec<ShardingRead>>,
    /// The cluster of the last full read, which a read that is not full is merged with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merge: Option<ShardedCluster>,
    /// The first call of a resumed run: what the run before answered is not its own, only `merge` is.
    #[serde(default, skip_serializing)]
    resume: bool,
}

fn carried_of(args: &Json) -> ShardingCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

/// The arguments of the next call of a run: its step, whether the read is full and its time, and what is carried.
fn run_args(step: Json, input: &ShardingInput, carried: &ShardingCarried) -> Json {
    let mut following = match step {
        Json::Object(step) => step,
        _ => serde_json::Map::new(),
    };
    following.insert("full".to_owned(), Json::Bool(input.full));
    following.insert("at".to_owned(), js_number(input.at));
    if let Json::Object(carried) = to_json(carried) {
        following.extend(carried);
    }
    Json::Object(following)
}

/// Feature: monitor.read-sharding — what a call sends and what follows it. A step asked alone (a `step` and no `run`)
/// gives what it read and ends. In a run, each call adds its answer to `run` and sends nothing while a step follows
/// (`next_sharding_read`); the last sends the server and the cluster, merged with `merge` when the read is not full
/// (rule 9), and pauses with the cluster the next read that is not full is merged with: a full read's own, else the one
/// kept. A resume starts the run again from `hello`.
#[must_use]
pub fn next(context: &Context, result: &Json, args: &Json) -> ReadStep {
    let carried = carried_of(args);
    if carried.run.is_none() && !carried.resume && text_arg(args, "step").is_some() {
        return ReadStep { delta: result.clone(), next: ReadNext::End };
    }
    let Ok(read) = serde_json::from_value::<ShardingRead>(result.clone()) else {
        return ReadStep { delta: Json::Null, next: ReadNext::End };
    };
    let mut answers = if carried.resume { Vec::new() } else { carried.run.unwrap_or_default() };
    answers.push(read);
    let progress = answers.iter().cloned().fold(nothing_sharded(), with_sharding_reply);
    let input = ShardingInput {
        connection: read_connection(args),
        full: record_of(args).and_then(|record| record.get("full")) != Some(&Json::Bool(false)),
        at: number_arg(args, "at").unwrap_or(context.now),
    };
    let merge = carried.merge;
    if let Some(step) = next_sharding_read(&input, &progress) {
        let carried = ShardingCarried { run: Some(answers), merge, resume: false };
        return ReadStep { delta: Json::Null, next: ReadNext::Continue(run_args(step, &input, &carried)) };
    }
    let ShardingResult { server, cluster } = sharding_of(&progress);
    let shown = match &cluster {
        Some(cluster) if !input.full => Some(merge_sharding(merge.as_ref(), cluster)),
        _ => cluster.clone(),
    };
    let kept = if input.full { cluster } else { merge };
    let mut paused = json!({ "connection": input.connection });
    if let (Some(kept), Some(paused)) = (kept, paused.as_object_mut()) {
        paused.insert("merge".to_owned(), to_json(&kept));
    }
    ReadStep { delta: to_json(&ShardingResult { server, cluster: shown }), next: ReadNext::Pause(paused) }
}

/// Feature: monitor.read-sharding.
pub const READ_SHARDING: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "monitor.read-sharding", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod monitor_read_sharding {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::sharding_records::shard_host;
        use crate::monitor::sharding_replies::{
            cluster_replies, coll_stats_per_shard, compliant, hello_config_server, hello_mongos, hello_shard_member,
            imbalanced, shard_map, sharding_state,
        };
        use crate::monitor::testing::{NOW, cluster, context_on, failed, monitor_state, recorded, requests_of};

        fn context() -> Context {
            context_on("monitor.read-sharding", &cluster(), monitor_state())
        }

        /// A server that answers each call of the read by its step: `hello`, `shardingState`, the 13 replies of the
        /// cluster with `cluster` in their places, the verdict and the `$collStats` of each namespace asked, and
        /// `getShardMap`.
        struct Server {
            hello: Json,
            state: Json,
            cluster: Vec<(usize, Json)>,
            verdict: fn(&str) -> Json,
            coll_stats: fn(&str) -> Json,
        }

        fn orders_imbalanced(namespace: &str) -> Json {
            if namespace == "shop.orders" { imbalanced() } else { compliant() }
        }

        fn ten_bytes_on_shard01(_namespace: &str) -> Json {
            coll_stats_per_shard(&[("shard01", 10, 2)])
        }

        /// A mongos whose replies are those of `sharding_replies`, where `shop.orders` has chunks to move.
        fn mongos() -> Server {
            Server {
                hello: hello_mongos(),
                state: Json::Null,
                cluster: Vec::new(),
                verdict: orders_imbalanced,
                coll_stats: ten_bytes_on_shard01,
            }
        }

        fn answers(server: &Server, args: &Json) -> Vec<Json> {
            match step_of(args) {
                "sharding-state" => vec![server.state.clone()],
                "cluster" => cluster_replies(&server.cluster),
                "collections" => namespaces_arg(args, "verdicts")
                    .iter()
                    .map(|namespace| (server.verdict)(namespace))
                    .chain(namespaces_arg(args, "collStats").iter().map(|namespace| (server.coll_stats)(namespace)))
                    .collect(),
                "shard-map" => vec![shard_map()],
                _ => vec![server.hello.clone()],
            }
        }

        /// A run of the read, as the runner makes it: a call, answered by the server, and the next, until it pauses or
        /// ends. Gives the arguments of each call and the step of the last; the calls before the last send nothing.
        fn run(server: &Server, start: Json) -> (Vec<Json>, ReadStep) {
            let mut args = start;
            let mut calls = Vec::new();
            loop {
                let result = to_json(&sharding_read(&answers(server, &args), &args));
                let step = next(&context(), &result, &args);
                calls.push(args);
                match &step.next {
                    ReadNext::Continue(following) => {
                        assert_eq!(step.delta, Json::Null);
                        args = following.clone();
                    }
                    _ => return (calls, step),
                }
            }
        }

        fn steps_of(calls: &[Json]) -> Vec<&str> {
            calls.iter().map(step_of).collect()
        }

        fn full() -> Json {
            json!({ "connection": "c-cluster", "full": true, "at": js_number(NOW) })
        }

        fn not_full() -> Json {
            json!({ "connection": "c-cluster", "full": false, "at": js_number(NOW) })
        }

        fn paused(step: &ReadStep) -> Json {
            let ReadNext::Pause(kept) = &step.next else { panic!("not paused: {:?}", step.next) };
            kept.clone()
        }

        /// The arguments of the automatic refresh, as the runner makes them from those the pause kept: `resume: true`
        /// and `{ full: false, at }` over them.
        fn resumed(step: &ReadStep) -> Json {
            let mut more = paused(step);
            more["resume"] = Json::Bool(true);
            more["full"] = Json::Bool(false);
            more["at"] = js_number(NOW + 10_000.0);
            more
        }

        fn kept_of(step: &ReadStep) -> Option<ShardedCluster> {
            paused(step).get("merge").map(|merge| serde_json::from_value(merge.clone()).expect("a cluster"))
        }

        fn result_of(step: &ReadStep) -> ShardingResult {
            serde_json::from_value(step.delta.clone()).expect("a result")
        }

        fn shown(step: &ReadStep) -> ShardedCluster {
            result_of(step).cluster.expect("a cluster")
        }

        fn verdict_of(cluster: &ShardedCluster, namespace: &str) -> Json {
            to_json(&collection(cluster, namespace).and_then(|each| each.verdict.clone()))
        }

        fn sent_in(calls: &[Json]) -> Vec<MongoRequest> {
            calls.iter().flat_map(|args| requests_of(request(&context(), args))).collect()
        }

        fn cluster_step(replace: &[(usize, Json)]) -> ClusterRead {
            match sharding_read(&cluster_replies(replace), &json!({ "step": "cluster", "at": js_number(NOW) })) {
                ShardingRead::Cluster(read) => *read,
                _ => panic!("Expected the step cluster."),
            }
        }

        fn names_of(count: usize) -> Json {
            Json::Array(
                (0..count).map(|index| json!({ "_id": format!("shop.c{index:03}"), "key": { "_id": 1 } })).collect(),
            )
        }

        fn collection<'a>(cluster: &'a ShardedCluster, namespace: &str) -> Option<&'a ShardedCollection> {
            cluster.collections.as_ref()?.iter().find(|each| each.namespace == namespace)
        }

        fn first_arguments(requests: &[MongoRequest]) -> Vec<Json> {
            requests.iter().map(|each| each.arguments[0].clone()).collect()
        }

        #[test]
        fn sends_only_hello_and_sharding_state_in_a_replica_set_to_a_server_that_is_not_a_mongos() {
            let standalone = Server { hello: recorded("hello-standalone"), ..mongos() };
            let (calls, step) = run(&standalone, json!({ "connection": "c-local" }));
            assert_eq!(steps_of(&calls), ["hello"]);
            assert_eq!(first_arguments(&sent_in(&calls)), [json!({ "hello": { "$numberInt": "1" } })]);
            assert_match(&step.delta, &json!({ "server": { "kind": "read", "value": { "kind": "standalone" } } }));
            assert_eq!(step.next, ReadNext::Pause(json!({ "connection": "c-local" })));

            let member = Server {
                hello: recorded("hello-replica-set"),
                state: recorded("sharding-state-replica-set"),
                ..mongos()
            };
            let (calls, step) = run(&member, json!({ "connection": "c-local" }));
            assert_eq!(steps_of(&calls), ["hello", "sharding-state"]);
            assert_match(&calls[1], &json!({ "step": "sharding-state", "me": "localhost:27017" }));
            assert_eq!(
                first_arguments(&sent_in(&calls)),
                [json!({ "hello": { "$numberInt": "1" } }), json!({ "shardingState": { "$numberInt": "1" } })]
            );
            assert_eq!(
                step.delta,
                json!({ "server": { "kind": "read", "value": { "kind": "replica-set", "me": "localhost:27017" } } })
            );

            let config_server = Server { hello: hello_config_server(), ..mongos() };
            assert_eq!(steps_of(&run(&config_server, full()).0), ["hello"]);
        }

        #[test]
        fn says_a_member_of_a_shard_with_its_shard_and_config_servers_once_sharding_state_is_read() {
            let member = Server { hello: hello_shard_member(), state: sharding_state(), ..mongos() };
            let (calls, step) = run(&member, full());
            assert_eq!(steps_of(&calls), ["hello", "sharding-state"]);
            assert_eq!(
                step.delta,
                json!({ "server": { "kind": "read", "value": { "kind": "shard-member", "me": "db1.example.net:27017",
                    "shard": "shard01", "configServer": "cfg/c1:27019,c2:27019" } } })
            );
        }

        #[test]
        fn stops_after_hello_when_hello_fails() {
            let refused = Server { hello: failed("connection refused", None), ..mongos() };
            let (calls, step) = run(&refused, full());
            assert_eq!(steps_of(&calls), ["hello"]);
            assert_eq!(
                step.delta,
                json!({ "server": { "kind": "failed", "failure": { "message": "connection refused" } } })
            );
            assert_eq!(kept_of(&step), None);
        }

        #[test]
        fn reads_the_cluster_through_a_mongos_then_the_verdicts_of_a_full_read_and_pauses_keeping_its_cluster() {
            let (calls, step) = run(&mongos(), full());
            assert_eq!(steps_of(&calls), ["hello", "cluster", "collections"]);
            assert_match(&calls[1], &json!({ "connection": "c-cluster", "at": js_number(NOW), "full": true }));
            assert_match(
                &calls[2],
                &json!({ "verdicts": ["logs.events", "shop.orders", "shop.users"], "collStats": [] }),
            );
            let cluster = shown(&step);
            assert_eq!(
                verdict_of(&cluster, "shop.orders"),
                json!({ "compliant": false, "violation": "chunksImbalance" })
            );
            assert_eq!(result_of(&step).server, Some(PartRead::Read { value: ShardingServer::Mongos }));
            assert_eq!(kept_of(&step), Some(cluster));
            assert_eq!(paused(&step).as_object().map(serde_json::Map::len), Some(2));
        }

        #[test]
        fn asks_get_shard_map_last_when_server_status_does_not_name_the_config_servers_and_keeps_its_answer() {
            let unnamed = Server { cluster: vec![(8, json!({ "ok": 1 }))], ..mongos() };
            let (calls, step) = run(&unnamed, not_full());
            assert_eq!(steps_of(&calls), ["hello", "cluster", "shard-map"]);
            assert_eq!(
                first_arguments(&requests_of(request(&context(), &calls[2]))),
                [json!({ "getShardMap": { "$numberInt": "1" } })]
            );
            assert_eq!(shown(&step).config_server.as_deref(), Some("cfg/c1:27019,c2:27019,c3:27019"));
        }

        #[test]
        fn gives_a_config_server_for_hello_with_configsvr_2() {
            assert_match(
                &sharding_read(&[hello_config_server()], &json!({ "step": "hello" })),
                &json!({ "server": { "kind": "read", "value": { "kind": "config-server",
                    "me": "c1.example.net:27019" } } }),
            );
        }

        #[test]
        fn gives_a_member_of_a_shard_when_sharding_state_says_so_a_replica_set_when_it_is_refused() {
            assert_match(
                &sharding_read(&[hello_shard_member()], &json!({ "step": "hello" })),
                &json!({ "server": { "value": { "kind": "replica-set" } } }),
            );
            assert_eq!(
                to_json(&sharding_read(
                    &[sharding_state()],
                    &json!({ "step": "sharding-state", "me": "db1.example.net:27017" })
                )),
                json!({ "step": "sharding-state", "server": { "kind": "shard-member", "me": "db1.example.net:27017",
                    "shard": "shard01", "configServer": "cfg/c1:27019,c2:27019" } })
            );
            assert_eq!(
                to_json(&sharding_read(
                    &[failed("not authorized on admin", Some(13))],
                    &json!({ "step": "sharding-state" })
                )),
                json!({ "step": "sharding-state", "server": { "kind": "replica-set" } })
            );
            assert_match(
                &sharding_read(&[hello_mongos()], &json!({ "step": "hello" })),
                &json!({ "server": { "value": { "kind": "mongos" } } }),
            );
        }

        #[test]
        fn sends_the_13_requests_through_a_mongos_the_counts_from_24_hours_before_the_read() {
            let sent = requests_of(request(
                &context(),
                &json!({ "connection": "c-cluster", "step": "cluster", "at": js_number(NOW) }),
            ));
            assert_eq!(sent.len(), 13);
            let names: Vec<String> = sent
                .iter()
                .map(|each| {
                    if each.method == "runCommand" {
                        each.arguments[0].as_object().and_then(|command| command.keys().next().cloned()).unwrap()
                    } else {
                        each.collection.clone().unwrap_or_else(|| each.method.clone())
                    }
                })
                .collect();
            assert_eq!(
                names,
                [
                    "buildInfo",
                    "listShards",
                    "balancerStatus",
                    "settings",
                    "collections",
                    "chunks",
                    "tags",
                    "databases",
                    "serverStatus",
                    "changelog",
                    "actionlog",
                    "mongos",
                    "aggregate",
                ]
            );
            assert_match(&sent[12], &json!({ "database": "admin", "method": "aggregate", "timeLimitMs": 15_000 }));
            assert_match(&sent[10], &json!({ "method": "countDocuments", "timeLimitMs": 15_000 }));
            let since =
                json!({ "$date": { "$numberLong": datardo_shared::text_units::js_number_text(NOW - 86_400_000.0) } });
            assert!(to_json(&sent[9].arguments).to_string().contains(&since.to_string()));
        }

        #[test]
        fn splits_rs0_a_27018_b_27018_into_the_replica_set_rs0_and_two_members_a_27018_has_none() {
            assert_eq!(
                to_json(&shard_host("rs0/a:27018,b:27018")),
                json!({ "replicaSet": "rs0", "members": ["a:27018", "b:27018"] })
            );
            assert_eq!(to_json(&shard_host("a:27018")), json!({ "members": ["a:27018"] }));
            let shards = cluster_step(&[]).cluster.shards.unwrap_or_default();
            let found: Vec<_> = shards
                .iter()
                .map(|shard| (shard.name.as_str(), shard.replica_set.as_deref(), shard.members.clone()))
                .collect();
            assert_eq!(
                found,
                [
                    ("shard01", Some("shard01"), vec!["s1a:27018".to_owned(), "s1b:27018".to_owned()]),
                    ("shard02", None, vec!["s2a:27018".to_owned()]),
                ]
            );
        }

        #[test]
        fn counts_4_done_and_1_failed_with_4_commits_1_error_and_1_aborted_move_from() {
            assert_eq!(
                to_json(&cluster_step(&[]).cluster.migrations),
                json!({ "done": 4, "failed": 1, "failedRounds": 2 })
            );
        }

        #[test]
        fn does_not_count_a_mongos_whose_ping_is_61_seconds_old_as_active() {
            assert_eq!(to_json(&cluster_step(&[]).cluster.routers), json!({ "active": 1, "total": 2 }));
        }

        #[test]
        fn reads_the_balancer_the_chunk_size_the_config_servers_the_zones_and_the_shards() {
            let read = cluster_step(&[]).cluster;
            assert_match(
                &read.balancer,
                &json!({ "mode": "full", "inRound": false, "rounds": 1204, "window": { "start": "23:00",
                    "stop": "06:00" }, "chunkSizeMb": 128, "secondaryThrottle": false }),
            );
            assert_eq!(read.config_server.as_deref(), Some("cfg/c1:27019,c2:27019,c3:27019"));
            assert_eq!(read.version.as_deref(), Some("8.0.4"));
            assert_eq!(read.zones, ["east", "north", "west"]);
            assert_match(
                &read.shards.as_ref().and_then(|shards| shards.first()),
                &json!({ "chunks": 13, "dataSize": 3073_i64 * 1024 * 1024, "primaryOf": ["admin2", "shop"] }),
            );
            assert!(read.errors.is_empty());
        }

        #[test]
        fn takes_the_balancer_from_config_settings_without_balancer_status_and_the_chunk_size_from_server_status() {
            let read = cluster_step(&[
                (2, failed("not authorized on admin", None)),
                (3, json!([{ "_id": "balancer", "stopped": true }])),
            ])
            .cluster;
            let balancer = read.balancer.unwrap();
            assert_eq!(balancer.mode.as_deref(), Some("off"));
            assert_eq!(balancer.chunk_size_mb, Some(64.0));
            assert_eq!(read.errors, ["balancer (balancerStatus): not authorized on admin"]);
        }

        #[test]
        fn writes_a_shard_key_customer_id_1_id_hashed_exactly_so_and_counts_jumbo_chunks() {
            let read = cluster_step(&[]).cluster;
            let orders = collection(&read, "shop.orders").unwrap();
            assert_eq!(orders.key, "{ customerId: 1, _id: \"hashed\" }");
            assert_eq!(to_json(&orders.chunks), json!([["shard01", 12], ["shard02", 11]]));
            assert_eq!(
                to_json(&orders.zones),
                json!([
                    { "zone": "east", "min": "{ customerId: MinKey() }", "max": "{ customerId: 500 }" },
                    { "zone": "north", "min": "{ customerId: 500 }", "max": "{ customerId: MaxKey() }" },
                ])
            );
            assert_match(&collection(&read, "shop.users"), &json!({ "unique": true, "balancing": false }));
            assert_match(&collection(&read, "logs.events"), &json!({ "totalChunks": 4, "jumbo": 1, "data": [] }));
        }

        #[test]
        fn keeps_an_error_not_authorized_on_config_as_chunks_config_chunks_not_authorized_on_config() {
            let read = cluster_step(&[(
                5,
                failed(
                    "not authorized on config to execute command { aggregate: \"chunks\", pipeline: [ … ] }",
                    Some(13),
                ),
            )]);
            assert_eq!(read.cluster.errors, ["chunks (config.chunks): not authorized on config"]);
        }

        #[test]
        fn sends_coll_stats_for_the_first_100_collections_where_sharded_data_distribution_fails_and_says_so_with_140() {
            let old = Server {
                cluster: vec![(4, names_of(140)), (12, failed("Unrecognized pipeline stage name", Some(40324)))],
                ..mongos()
            };
            let (calls, step) = run(&old, full());
            assert_eq!(steps_of(&calls[..2]), ["hello", "cluster"]);
            let collections = &calls[2..];
            assert_eq!(collections.len(), 13);
            assert!(steps_of(collections).iter().all(|step| *step == "collections"));
            let sent = requests_of(request(&context(), &collections[0]));
            assert_eq!(sent.len(), 16);
            assert_eq!(sent[0].arguments[0], json!({ "balancerCollectionStatus": "shop.c000" }));
            assert_match(&sent[8], &json!({ "database": "shop", "collection": "c000", "method": "aggregate" }));
            let asked: usize = collections.iter().map(|args| namespaces_arg(args, "collStats").len()).sum();
            assert_eq!(asked, 100);
            let cluster = shown(&step);
            assert_eq!(cluster.data_limited_to, Some(100));
            assert_eq!(
                to_json(&collection(&cluster, "shop.c000").and_then(|each| each.data.clone())),
                json!([{ "shard": "shard01", "size": 10, "count": 2 }])
            );
        }

        #[test]
        fn sends_neither_balancer_collection_status_nor_coll_stats_on_a_read_that_is_not_full() {
            let old = Server { cluster: vec![(12, failed("Unrecognized", None))], ..mongos() };
            let (calls, step) = run(&old, not_full());
            assert_eq!(steps_of(&calls), ["hello", "cluster"]);
            let sent = sent_in(&calls);
            let asks_a_verdict = |each: &MongoRequest| {
                each.arguments.first().and_then(|first| first.get("balancerCollectionStatus")).is_some()
            };
            assert!(!sent.iter().any(asks_a_verdict));
            assert!(!sent.iter().any(|each| each.database == "shop"));
            assert_eq!(shown(&step).collections.map(|collections| collections.len()), Some(3));
        }

        #[test]
        fn puts_the_verdicts_and_the_data_of_coll_stats_on_the_collections_of_a_full_read() {
            let read = cluster_step(&[(12, failed("Unrecognized pipeline stage name", None))]);
            let replies = [
                compliant(),
                imbalanced(),
                failed("not authorized", None),
                coll_stats_per_shard(&[("shard01", 10, 2)]),
            ];
            let reads = sharding_read(
                &replies,
                &json!({ "step": "collections", "verdicts": ["logs.events", "shop.orders", "shop.users"],
                    "collStats": ["shop.orders"] }),
            );
            let ShardingRead::Collections { collections } = reads else {
                panic!("Expected the step collections.");
            };
            let full = complete_cluster(&read, &collections);
            let orders = collection(&full, "shop.orders").unwrap();
            assert_eq!(to_json(&orders.verdict), json!({ "compliant": false, "violation": "chunksImbalance" }));
            assert_eq!(to_json(&orders.data), json!([{ "shard": "shard01", "size": 10, "count": 2 }]));
            assert!(full.errors.is_empty());
        }

        #[test]
        fn names_the_balancer_status_of_the_collections_in_the_errors_only_when_every_collection_failed() {
            let read = cluster_step(&[]);
            let refused =
                failed("not authorized on admin to execute command { balancerCollectionStatus: \"x\" }", Some(13));
            let reads = sharding_read(
                &[refused.clone(), refused.clone(), refused],
                &json!({ "step": "collections", "verdicts": ["logs.events", "shop.orders", "shop.users"] }),
            );
            let ShardingRead::Collections { collections } = reads else {
                panic!("Expected the step collections.");
            };
            let full = complete_cluster(&read, &collections);
            assert_eq!(
                full.errors,
                [
                    "balancer status of the collections (balancerCollectionStatus, clusterManager role): not authorized on admin"
                ]
            );
        }

        #[test]
        fn keeps_the_verdicts_and_the_data_of_the_last_full_read_on_a_read_that_is_not_full() {
            let (_, full_read) = run(&mongos(), full());
            let last = shown(&full_read);
            let refused = Server { cluster: vec![(12, failed("refused", None))], ..mongos() };
            let (calls, step) = run(&refused, resumed(&full_read));
            assert_eq!(steps_of(&calls), ["hello", "cluster"]);
            let merged = shown(&step);
            assert_eq!(
                verdict_of(&merged, "shop.orders"),
                json!({ "compliant": false, "violation": "chunksImbalance" })
            );
            assert!(merged.collections.iter().flatten().all(|each| each.verdict.is_some()));
            let data =
                |cluster: &ShardedCluster| collection(cluster, "shop.orders").and_then(|orders| orders.data.clone());
            assert_eq!(data(&merged), data(&last));
            assert_eq!(data(&merged).map(|data| data.len()), Some(2));
            // The read that is not full keeps the full read's cluster, not the one it showed, for the next refresh.
            assert_eq!(kept_of(&step), Some(last.clone()));
            let (_, again) = run(&refused, resumed(&step));
            assert_eq!(shown(&again), merged);
            assert_eq!(kept_of(&again), Some(last));
        }

        #[test]
        fn keeps_the_two_errors_of_the_last_full_read_on_a_read_that_is_not_full() {
            let refusing = Server {
                cluster: vec![(12, failed("refused", None))],
                verdict: |_| failed("not authorized on admin", Some(13)),
                coll_stats: |_| failed("not authorized on shop", Some(13)),
                ..mongos()
            };
            let (_, full_read) = run(&refusing, full());
            let errors = [
                "data per shard ($shardedDataDistribution, $collStats): not authorized on shop",
                "balancer status of the collections (balancerCollectionStatus, clusterManager role): not authorized on admin",
            ];
            assert_eq!(shown(&full_read).errors, errors);
            let (_, step) = run(&refusing, resumed(&full_read));
            assert_eq!(shown(&step).errors, errors);
            let (_, unmerged) = run(&refusing, not_full());
            assert!(shown(&unmerged).errors.is_empty());
        }

        #[test]
        fn a_full_read_starts_afresh_and_keeps_its_own_cluster_in_turn() {
            let (_, first) = run(&mongos(), full());
            let balanced = Server { verdict: |_| compliant(), ..mongos() };
            let (calls, second) = run(&balanced, full());
            assert_eq!(steps_of(&calls), ["hello", "cluster", "collections"]);
            assert_ne!(kept_of(&second), kept_of(&first));
            let (_, step) = run(&mongos(), resumed(&second));
            assert_eq!(verdict_of(&shown(&step), "shop.orders"), json!({ "compliant": true }));
        }

        #[test]
        fn a_resume_with_nothing_kept_reads_as_before_with_nothing_to_merge() {
            // With nothing kept, the runner starts the resume with the arguments it was given alone.
            let (calls, step) = run(&mongos(), not_full());
            assert_eq!(steps_of(&calls), ["hello", "cluster"]);
            assert!(shown(&step).collections.iter().flatten().all(|each| each.verdict.is_none()));
            assert_eq!(step.next, ReadNext::Pause(json!({ "connection": "c-cluster" })));
        }

        #[test]
        fn a_resume_reads_from_hello_again_with_only_the_cluster_to_merge_with_of_the_run_before() {
            let (calls, full_read) = run(&mongos(), full());
            // The arguments of a run stopped at its step `collections`, kept and resumed.
            let mut stopped = calls[2].clone();
            stopped["merge"] = paused(&full_read)["merge"].clone();
            stopped["resume"] = Json::Bool(true);
            stopped["full"] = Json::Bool(false);
            assert_eq!(
                first_arguments(&requests_of(request(&context(), &stopped))),
                [json!({ "hello": { "$numberInt": "1" } })]
            );
            let (calls, step) = run(&mongos(), stopped);
            assert_eq!(steps_of(&calls), ["hello", "cluster"]);
            assert_eq!(calls[1].get("resume"), None);
            assert_eq!(calls[1]["run"].as_array().map(Vec::len), Some(1));
            assert_eq!(
                verdict_of(&shown(&step), "shop.orders"),
                json!({ "compliant": false, "violation": "chunksImbalance" })
            );
            assert_eq!(kept_of(&step), kept_of(&full_read));
        }

        #[test]
        fn reads_a_step_asked_alone_and_gives_what_it_read_as_the_tool_sharding_status_asks() {
            for args in [
                json!({ "connection": "c-cluster", "step": "hello" }),
                json!({ "connection": "c-cluster", "step": "cluster", "at": js_number(NOW) }),
                json!({ "connection": "c-cluster", "step": "cluster", "full": true }),
            ] {
                let read = to_json(&sharding_read(&answers(&mongos(), &args), &args));
                assert_eq!(next(&context(), &read, &args), ReadStep { delta: read.clone(), next: ReadNext::End });
                assert_eq!(read["step"], args["step"]);
            }
        }

        #[test]
        fn reads_the_config_servers_from_get_shard_map() {
            assert_eq!(
                to_json(&sharding_read(&[shard_map()], &json!({ "step": "shard-map" }))),
                json!({ "step": "shard-map", "configServer": "cfg/c1:27019,c2:27019,c3:27019" })
            );
            assert_eq!(cluster_of(&cluster_replies(&[(8, json!({ "ok": 1 }))]), NOW).config_server, None);
        }
    }
}
