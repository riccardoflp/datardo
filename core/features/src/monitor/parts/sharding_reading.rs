//! Ported from `src/features/monitor/parts/sharding-reading.ts`
//! The steps of `monitor.read-sharding` one after the other, as its run reads them (`read_sharding.rs › next`, whose
//! tests go through them) and the tool `sharding_status` sends them one by one: `hello`; then `shardingState` in a
//! replica set, or, through a mongos, the 13 requests of the cluster, the steps `collections` of a full read (8
//! namespaces each), and `getShardMap` when `serverStatus` did not name the config servers. Each step is given what the
//! previous ones answered ([`ShardingProgress`]); [`next_sharding_read`] says what follows, and nothing once everything
//! is read; [`sharding_of`] puts the answers together.

use super::failure::PartRead;
use super::sharding_records::ShardedCluster;
use crate::monitor::read_sharding::complete_cluster;
use crate::monitor::read_sharding::{ClusterRead, CollectionRead, ShardingRead, ShardingServer, collection_steps};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the reads of the cluster are for: the connection, whether the read is full, and its time.
#[derive(Clone, PartialEq, Debug)]
pub struct ShardingInput {
    /// The connection.
    pub connection: ConnectionId,
    /// A full read also asks the balancer's verdict of each collection (`monitor.read-sharding`, rule 9).
    pub full: bool,
    /// When the read is made, in milliseconds since 1970: the 24 hours and the routers' pings count from it.
    pub at: f64,
}

/// What the steps have answered so far.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ShardingProgress {
    /// What `hello` said.
    pub hello: Option<PartRead<ShardingServer>>,
    /// What `shardingState` said.
    pub state: Option<ShardingServer>,
    /// The cluster.
    pub cluster: Option<ClusterRead>,
    /// The answers of the steps `collections`, in order.
    pub collections: Vec<Vec<CollectionRead>>,
    /// The answer of `getShardMap`, once asked: the config servers it names.
    pub shard_map: Option<Option<String>>,
}

/// Nothing answered yet.
#[must_use]
pub fn nothing_sharded() -> ShardingProgress {
    ShardingProgress::default()
}

/// What the steps gave: the kind of server, and through a mongos the cluster once it is read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ShardingResult {
    /// The server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<PartRead<ShardingServer>>,
    /// The cluster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster: Option<ShardedCluster>,
}

/// The progress with the answer of a step.
#[must_use]
pub fn with_sharding_reply(mut progress: ShardingProgress, read: ShardingRead) -> ShardingProgress {
    match read {
        ShardingRead::Hello { server } => progress.hello = Some(server),
        ShardingRead::ShardingState { server } => progress.state = Some(server),
        ShardingRead::Cluster(cluster) => progress.cluster = Some(*cluster),
        ShardingRead::Collections { collections } => progress.collections.push(collections),
        ShardingRead::ShardMap { config_server } => progress.shard_map = Some(config_server),
    }
    progress
}

/// The arguments of the next step of `monitor.read-sharding`, or `None` once everything is read.
#[must_use]
pub fn next_sharding_read(input: &ShardingInput, progress: &ShardingProgress) -> Option<Json> {
    let connection = &input.connection;
    let server = match progress.hello.as_ref() {
        None => return Some(json!({ "connection": connection, "step": "hello" })),
        Some(PartRead::Failed { .. }) => return None,
        Some(PartRead::Read { value }) => value,
    };
    if let ShardingServer::ReplicaSet { me } = server {
        if progress.state.is_some() {
            return None;
        }
        let mut step = json!({ "connection": connection, "step": "sharding-state" });
        if let (Some(me), Some(step)) = (me, step.as_object_mut()) {
            step.insert("me".to_owned(), Json::String(me.clone()));
        }
        return Some(step);
    }
    if *server != ShardingServer::Mongos {
        return None;
    }
    let Some(cluster) = progress.cluster.as_ref() else {
        return Some(json!({ "connection": connection, "step": "cluster", "at": js_number(input.at) }));
    };
    let steps = collection_steps(connection, cluster, input.full);
    if let Some(step) = steps.into_iter().nth(progress.collections.len()) {
        return Some(step);
    }
    (cluster.cluster.config_server.is_none() && progress.shard_map.is_none())
        .then(|| json!({ "connection": connection, "step": "shard-map" }))
}

/// What the steps gave, put together: the server as `shardingState` says, the cluster with its collections.
#[must_use]
pub fn sharding_of(progress: &ShardingProgress) -> ShardingResult {
    let Some(hello) = progress.hello.as_ref() else {
        return ShardingResult::default();
    };
    let server = match &progress.state {
        None => hello.clone(),
        Some(state) => PartRead::Read { value: state.clone() },
    };
    let Some(read) = progress.cluster.as_ref() else {
        return ShardingResult { server: Some(server), cluster: None };
    };
    let reads: Vec<CollectionRead> = progress.collections.iter().flatten().cloned().collect();
    let mut complete = complete_cluster(read, &reads);
    if complete.config_server.is_none() {
        complete.config_server = progress.shard_map.clone().flatten();
    }
    ShardingResult { server: Some(server), cluster: Some(complete) }
}
