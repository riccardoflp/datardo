//! Ported from `src/features/monitor/parts/sharding-reading.ts`
//! The reads of `monitor.read-sharding` one after the other, as the Sharding section and the tool `sharding_status`
//! send them: `hello`; then `shardingState` in a replica set, or, through a mongos, the 13 requests of the cluster,
//! the steps `collections` of a full read (8 namespaces each), and `getShardMap` when `serverStatus` did not name the
//! config servers. Each step is given what the previous ones answered ([`ShardingProgress`]); [`next_sharding_read`]
//! says what follows, and nothing once everything is read; [`sharding_of`] puts the answers together.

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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_read_sharding {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::read_sharding::sharding_read;
        use crate::monitor::sharding_replies::{
            cluster_replies, compliant, hello_mongos, imbalanced, shard_map, sharding_state,
        };
        use crate::monitor::testing::{NOW, failed, recorded};
        use datardo_shared::json::to_json;

        fn input() -> ShardingInput {
            ShardingInput { connection: ConnectionId::from("c-cluster"), full: true, at: NOW }
        }

        /// The progress after answering `replies` to the step `args`.
        fn answered(progress: ShardingProgress, args: Option<Json>, replies: &[Json]) -> ShardingProgress {
            let args = args.expect("Expected a step.");
            with_sharding_reply(progress, sharding_read(replies, &args))
        }

        #[test]
        fn stops_after_hello_on_a_standalone_server_and_after_sharding_state_in_a_replica_set() {
            let first = next_sharding_read(&input(), &nothing_sharded());
            assert_eq!(first, Some(json!({ "connection": "c-cluster", "step": "hello" })));
            let standalone = answered(nothing_sharded(), first.clone(), &[recorded("hello-standalone")]);
            assert_eq!(next_sharding_read(&input(), &standalone), None);
            assert_match(
                &sharding_of(&standalone).server,
                &json!({ "kind": "read", "value": { "kind": "standalone" } }),
            );

            let member = answered(nothing_sharded(), first, &[recorded("hello-replica-set")]);
            let state = next_sharding_read(&input(), &member);
            assert_eq!(
                state,
                Some(json!({ "connection": "c-cluster", "step": "sharding-state", "me": "localhost:27017" }))
            );
            let shard = answered(member, state, &[sharding_state()]);
            assert_eq!(next_sharding_read(&input(), &shard), None);
            assert_eq!(
                to_json(&sharding_of(&shard)),
                json!({ "server": { "kind": "read", "value": { "kind": "shard-member", "me": "localhost:27017",
                    "shard": "shard01", "configServer": "cfg/c1:27019,c2:27019" } } })
            );
        }

        #[test]
        fn stops_after_hello_when_hello_fails() {
            let progress =
                answered(nothing_sharded(), Some(json!({ "step": "hello" })), &[failed("connection refused", None)]);
            assert_eq!(next_sharding_read(&input(), &progress), None);
            assert_eq!(sharding_of(&progress).cluster, None);
        }

        #[test]
        fn reads_the_cluster_through_a_mongos_then_the_collections_of_a_full_read_then_nothing_more() {
            let mongos = answered(nothing_sharded(), Some(json!({ "step": "hello" })), &[hello_mongos()]);
            let cluster_args = next_sharding_read(&input(), &mongos);
            assert_eq!(
                cluster_args,
                Some(json!({ "connection": "c-cluster", "step": "cluster", "at": js_number(NOW) }))
            );
            let read = answered(mongos, cluster_args, &cluster_replies(&[]));
            let collections = next_sharding_read(&input(), &read);
            assert_eq!(
                collections,
                Some(json!({ "connection": "c-cluster", "step": "collections",
                    "verdicts": ["logs.events", "shop.orders", "shop.users"], "collStats": [] }))
            );
            let done = answered(read, collections, &[compliant(), imbalanced(), compliant()]);
            assert_eq!(next_sharding_read(&input(), &done), None);
            let result = sharding_of(&done);
            let orders = result
                .cluster
                .as_ref()
                .and_then(|cluster| cluster.collections.as_ref())
                .and_then(|collections| collections.iter().find(|each| each.namespace == "shop.orders"));
            assert_eq!(
                to_json(&orders.and_then(|orders| orders.verdict.clone())),
                json!({ "compliant": false, "violation": "chunksImbalance" })
            );
        }

        #[test]
        fn sends_no_collections_step_on_a_read_that_is_not_full() {
            let mongos = answered(nothing_sharded(), Some(json!({ "step": "hello" })), &[hello_mongos()]);
            let read =
                answered(mongos, Some(json!({ "step": "cluster", "at": js_number(NOW) })), &cluster_replies(&[]));
            assert_eq!(next_sharding_read(&ShardingInput { full: false, ..input() }, &read), None);
            let result = sharding_of(&read);
            assert_eq!(result.cluster.and_then(|cluster| cluster.collections).map(|each| each.len()), Some(3));
        }

        #[test]
        fn asks_get_shard_map_last_when_server_status_does_not_name_the_config_servers_and_keeps_its_answer() {
            let mongos = answered(nothing_sharded(), Some(json!({ "step": "hello" })), &[hello_mongos()]);
            let read = answered(
                mongos,
                Some(json!({ "step": "cluster", "at": js_number(NOW) })),
                &cluster_replies(&[(8, json!({ "ok": 1 }))]),
            );
            let partial = ShardingInput { full: false, ..input() };
            let map = next_sharding_read(&partial, &read);
            assert_eq!(map, Some(json!({ "connection": "c-cluster", "step": "shard-map" })));
            let done = answered(read, map, &[shard_map()]);
            assert_eq!(next_sharding_read(&partial, &done), None);
            assert_eq!(
                sharding_of(&done).cluster.and_then(|cluster| cluster.config_server).as_deref(),
                Some("cfg/c1:27019,c2:27019,c3:27019")
            );
        }
    }
}
