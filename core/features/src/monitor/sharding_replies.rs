//! The replies of a sharded cluster, BUILT BY HAND (`test/unit/monitor/sharding-replies.ts`): the throwaway servers
//! of the tests are a standalone server and a one-member replica set, not a cluster. They follow the shapes MongoDB
//! 8.2 documents for `listShards`, `balancerStatus`, `config.collections`, `config.chunks`, `config.tags`,
//! `config.databases`, `serverStatus`, `config.changelog`, `config.actionlog`, `config.mongos`,
//! `$shardedDataDistribution`, `balancerCollectionStatus` and `getShardMap`, in canonical Extended JSON. A mongos
//! with 2 shards and 3 sharded collections, read at [`NOW`].

#![allow(dead_code, reason = "the replies of every test of the section, some used by few")]

use crate::monitor::testing::{NOW, date, int, long};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde_json::json;

fn uuid(last: &str) -> Json {
    json!({ "$binary": { "base64": format!("AAAAAAAAAAAAAAAAAAAAA{last}=="), "subType": "04" } })
}

const MEGABYTE: i64 = 1024 * 1024;

fn now_date(minus: f64) -> Json {
    json!({ "$date": { "$numberLong": js_number_text(NOW - minus) } })
}

/// `buildInfo` of the mongos.
pub(crate) fn build_info() -> Json {
    json!({ "version": "8.0.4", "ok": int(1) })
}

/// `listShards`: shard01 (zone east) and shard02 (zone west, a host without a replica set).
pub(crate) fn list_shards() -> Json {
    json!({
        "shards": [
            { "_id": "shard01", "host": "shard01/s1a:27018,s1b:27018", "state": int(1), "tags": ["east"],
                "topologyTime": date("2026-01-01T00:00:00Z") },
            { "_id": "shard02", "host": "s2a:27018", "state": int(1), "tags": ["west"] },
        ],
        "ok": int(1),
    })
}

/// `balancerStatus`: on, idle.
pub(crate) fn balancer_status() -> Json {
    json!({ "mode": "full", "inBalancerRound": false, "numBalancerRounds": long(1204), "ok": int(1) })
}

/// `config.settings`: the balancer with an active window and no secondary throttle; the chunk size.
pub(crate) fn settings() -> Json {
    json!([
        { "_id": "balancer", "mode": "full", "stopped": false, "activeWindow": { "start": "23:00", "stop": "06:00" },
            "_secondaryThrottle": false },
        { "_id": "chunksize", "value": int(128) },
    ])
}

/// `config.collections`: shop.orders (hashed), shop.users (balancing off), logs.events.
pub(crate) fn collections() -> Json {
    json!([
        { "_id": "logs.events", "uuid": uuid("C"), "key": { "ts": int(1) }, "unique": false,
            "lastmodEpoch": { "$oid": "000000000000000000000003" } },
        { "_id": "shop.orders", "uuid": uuid("A"), "key": { "customerId": int(1), "_id": "hashed" }, "unique": false },
        { "_id": "shop.users", "uuid": uuid("B"), "key": { "_id": int(1) }, "unique": true, "noBalance": true },
    ])
}

/// The groups of `config.chunks` by collection and shard.
pub(crate) fn chunk_groups() -> Json {
    json!([
        { "_id": { "uuid": uuid("A"), "shard": "shard01" }, "n": int(12), "jumbo": int(0) },
        { "_id": { "uuid": uuid("A"), "shard": "shard02" }, "n": int(11), "jumbo": int(0) },
        { "_id": { "uuid": uuid("B"), "shard": "shard01" }, "n": int(1), "jumbo": int(0) },
        { "_id": { "uuid": uuid("C"), "shard": "shard02" }, "n": int(3), "jumbo": int(1) },
        { "_id": { "uuid": uuid("C"), "shard": "shard03" }, "n": int(1), "jumbo": int(0) },
    ])
}

/// `config.tags`: two ranges of shop.orders.
pub(crate) fn tags() -> Json {
    json!([
        { "_id": { "$oid": "000000000000000000000010" }, "ns": "shop.orders",
            "min": { "customerId": { "$minKey": 1 } }, "max": { "customerId": int(500) }, "tag": "east" },
        { "_id": { "$oid": "000000000000000000000011" }, "ns": "shop.orders",
            "min": { "customerId": int(500) }, "max": { "customerId": { "$maxKey": 1 } }, "tag": "north" },
    ])
}

/// `config.databases`.
pub(crate) fn databases() -> Json {
    json!([
        { "_id": "shop", "primary": "shard01" },
        { "_id": "logs", "primary": "shard02" },
        { "_id": "admin2", "primary": "shard01" },
    ])
}

/// `serverStatus` of the mongos, with the parts the read excludes left out.
pub(crate) fn server_status() -> Json {
    json!({
        "host": "router1:27017",
        "process": "mongos",
        "localTime": now_date(0.0),
        "sharding": { "configsvrConnectionString": "cfg/c1:27019,c2:27019,c3:27019",
            "maxChunkSizeInBytes": long(64 * MEGABYTE) },
        "ok": int(1),
    })
}

/// The groups of `config.changelog`: 4 commits, 1 error, 1 move from that was aborted, 3 that succeeded.
pub(crate) fn migration_groups() -> Json {
    json!([
        { "_id": { "what": "moveChunk.commit", "ok": false }, "n": int(4) },
        { "_id": { "what": "moveChunk.error", "ok": false }, "n": int(1) },
        { "_id": { "what": "moveChunk.from", "ok": false }, "n": int(1) },
        { "_id": { "what": "moveChunk.from", "ok": true }, "n": int(3) },
    ])
}

/// The count of the balancer rounds with errors.
pub(crate) fn failed_rounds() -> Json {
    int(2)
}

/// `config.mongos`: one router that pinged 10 seconds ago, one 61 seconds ago.
pub(crate) fn routers() -> Json {
    json!([
        { "_id": "router1:27017", "ping": now_date(10_000.0) },
        { "_id": "router2:27017", "ping": now_date(61_000.0) },
    ])
}

/// `$shardedDataDistribution`.
pub(crate) fn distribution() -> Json {
    json!([
        { "ns": "shop.orders", "shards": [
            { "shardName": "shard01", "numOrphanedDocs": int(0), "numOwnedDocuments": long(30_000),
                "ownedSizeBytes": long(3072 * MEGABYTE), "orphanedSizeBytes": int(0) },
            { "shardName": "shard02", "numOrphanedDocs": int(0), "numOwnedDocuments": long(10_000),
                "ownedSizeBytes": long(1024 * MEGABYTE), "orphanedSizeBytes": int(0) },
        ] },
        { "ns": "shop.users", "shards": [
            { "shardName": "shard01", "numOrphanedDocs": int(0), "numOwnedDocuments": int(500),
                "ownedSizeBytes": int(MEGABYTE), "orphanedSizeBytes": int(0) },
        ] },
    ])
}

/// The 13 replies of a mongos, in the order of `cluster_requests`; `replace` puts other replies at their places.
pub(crate) fn cluster_replies(replace: &[(usize, Json)]) -> Vec<Json> {
    let mut replies = vec![
        build_info(),
        list_shards(),
        balancer_status(),
        settings(),
        collections(),
        chunk_groups(),
        tags(),
        databases(),
        server_status(),
        migration_groups(),
        failed_rounds(),
        routers(),
        distribution(),
    ];
    for (index, reply) in replace {
        if let Some(place) = replies.get_mut(*index) {
            *place = reply.clone();
        }
    }
    replies
}

/// `balancerCollectionStatus` of a compliant collection.
pub(crate) fn compliant() -> Json {
    json!({ "balancerCompliant": true, "ok": int(1) })
}

/// `balancerCollectionStatus` of a collection with chunks to move.
pub(crate) fn imbalanced() -> Json {
    json!({ "balancerCompliant": false, "firstComplianceViolation": "chunksImbalance", "ok": int(1) })
}

/// `$collStats` of a collection through a mongos, before 6.0.3: one document per shard.
pub(crate) fn coll_stats_per_shard(sizes: &[(&str, i64, i64)]) -> Json {
    Json::Array(
        sizes
            .iter()
            .map(|(shard, size, count)| {
                json!({ "shard": shard, "storageStats": { "size": long(*size),
                "count": long(*count) } })
            })
            .collect(),
    )
}

/// `hello` of a mongos.
pub(crate) fn hello_mongos() -> Json {
    json!({ "isWritablePrimary": true, "msg": "isdbgrid", "ok": int(1) })
}

/// `hello` of a config server.
pub(crate) fn hello_config_server() -> Json {
    json!({ "setName": "cfg", "me": "c1.example.net:27019", "configsvr": int(2), "ok": int(1) })
}

/// `hello` of a shard member.
pub(crate) fn hello_shard_member() -> Json {
    json!({ "setName": "shard01", "me": "db1.example.net:27017", "ok": int(1) })
}

/// `shardingState` of a member of a shard.
pub(crate) fn sharding_state() -> Json {
    json!({ "enabled": true, "configServer": "cfg/c1:27019,c2:27019", "shardName": "shard01", "ok": int(1) })
}

/// `getShardMap` of a mongos.
pub(crate) fn shard_map() -> Json {
    json!({
        "map": { "shard01": "shard01/s1a:27018,s1b:27018", "config": "cfg/c1:27019,c2:27019,c3:27019" },
        "ok": int(1),
    })
}

/// Events of `config.changelog`.
pub(crate) fn changelog() -> Vec<Json> {
    vec![
        json!({
            "_id": "router1-2026-11-17T13:59:00.000Z-1", "server": "router1", "shard": "shard01",
            "time": date("2026-11-17T13:59:00Z"), "what": "moveChunk.commit", "ns": "shop.orders",
            "details": { "min": { "a": int(0) }, "max": { "a": int(100) }, "from": "shard01", "to": "shard02",
                "counts": { "cloned": long(12_400) } },
        }),
        json!({
            "_id": "router1-2026-11-17T13:58:00.000Z-2", "server": "router1", "shard": "shard01",
            "time": date("2026-11-17T13:58:00Z"), "what": "moveChunk.from", "ns": "shop.orders",
            "details": { "min": { "a": int(100) }, "max": { "a": int(200) }, "from": "shard01", "to": "shard02",
                "note": "aborted" },
        }),
        json!({
            "_id": "router1-2026-11-17T13:56:00.000Z-3", "server": "s1a:27018",
            "time": date("2026-11-17T13:56:00Z"), "what": "split", "ns": "shop.orders",
            "details": {
                "before": { "min": { "a": int(0) }, "max": { "a": int(100) } },
                "left": { "min": { "a": int(0) }, "max": { "a": int(50) } },
                "right": { "min": { "a": int(50) }, "max": { "a": int(100) } },
            },
        }),
    ]
}

/// Events of `config.actionlog`.
pub(crate) fn actionlog() -> Vec<Json> {
    vec![json!({
        "_id": { "$oid": "000000000000000000000020" }, "server": "cfg1", "time": date("2026-11-17T13:57:00Z"),
        "what": "balancer.round", "ns": "",
        "details": { "executionTimeMillis": int(340), "errorOccured": false, "candidateChunks": int(5),
            "chunksMoved": int(1) },
    })]
}
