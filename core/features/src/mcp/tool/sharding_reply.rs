//! Ported from `src/features/mcp/tool/sharding-reply.ts`
//! The reply of the app action `monitor.sharding`, which the tool `sharding_status` writes (`mcp.deployment-tools`):
//! the sharded cluster as `monitor.read-sharding` reads it through a mongos, in full, and the recent events of
//! `monitor.read-sharding-events`. The main process makes the reads; this puts their results in the shape the tool's
//! text is written from. It writes nothing: the balancer is never started or stopped.

use super::changes::iso_text;
use super::sharding::{
    BalancerInfo, MigrationsCount, RoutersCount, ShardBytes, ShardInfo, ShardedCollection, ShardingEvent, ShardingReply,
};
use crate::monitor::parts::failure::PartRead;
use crate::monitor::parts::sharding_records::{Shard, ShardedCluster, ShardedCollection as ClusterCollection};
use crate::monitor::read_sharding_events::ShardingEvent as ClusterEvent;
use datardo_shared::feature::Failure;
use datardo_shared::state::{JsNumber, Record};

fn collection_of(collection: &ClusterCollection) -> ShardedCollection {
    let verdict = collection.verdict.as_ref();
    ShardedCollection {
        ns: collection.namespace.clone(),
        key: collection.key.clone(),
        unique: collection.unique.then_some(true),
        balancing: collection.balancing,
        total_chunks: collection.total_chunks,
        chunks: collection.chunks.iter().map(|(shard, count)| (shard.clone(), *count)).collect::<Record<JsNumber>>(),
        jumbo: (collection.jumbo > 0.0).then_some(collection.jumbo),
        data: collection.data.as_ref().map(|data| {
            data.iter()
                .map(|each| (each.shard.clone(), ShardBytes { size: each.size, count: each.count }))
                .collect::<Record<ShardBytes>>()
        }),
        balanced: verdict.map(|verdict| verdict.compliant),
        violation: verdict.and_then(|verdict| verdict.violation.clone()),
    }
}

fn shard_of(shard: &Shard) -> ShardInfo {
    ShardInfo {
        name: shard.name.clone(),
        repl_set: shard.replica_set.clone(),
        members: shard.members.clone(),
        draining: shard.draining.then_some(true),
        state: shard.state,
        chunks: shard.chunks,
        data_size: shard.data_size,
        documents: shard.documents,
        zones: shard.zones.clone(),
        primary_of: shard.primary_of.clone(),
    }
}

fn event_of(event: &ClusterEvent) -> Result<ShardingEvent, Failure> {
    Ok(ShardingEvent {
        time: if event.time == 0.0 { String::new() } else { iso_text(event.time)? },
        what: event.what.clone(),
        ns: (!event.namespace.is_empty()).then(|| event.namespace.clone()),
        shard: event.shard.clone(),
        summary: (!event.summary.is_empty()).then(|| event.summary.clone()),
        failed: event.failure,
    })
}

/// The events of the reply, and why they could not be read.
type EventsPart = (Option<Vec<ShardingEvent>>, Option<String>);

fn events_of(events: Option<&PartRead<Vec<ClusterEvent>>>, most: usize) -> Result<EventsPart, Failure> {
    match events {
        None => Ok((None, None)),
        Some(_) if most == 0 => Ok((None, None)),
        Some(PartRead::Failed { failure }) => Ok((None, Some(failure.message.clone()))),
        Some(PartRead::Read { value }) => {
            Ok((Some(value.iter().take(most).map(event_of).collect::<Result<Vec<_>, _>>()?), None))
        }
    }
}

/// The reply of `sharding_status`, from the cluster of a full read and the events, `most` of them at most.
///
/// # Errors
/// When `Date` cannot hold the time of an event.
pub fn sharding_reply(
    cluster: &ShardedCluster,
    events: Option<&PartRead<Vec<ClusterEvent>>>,
    most: usize,
) -> Result<ShardingReply, Failure> {
    let balancer = cluster.balancer.as_ref().and_then(|balancer| {
        balancer.mode.as_ref().map(|mode| BalancerInfo {
            enabled: mode != "off",
            mode: Some(mode.clone()),
            running: balancer.in_round,
            chunk_size_mb: balancer.chunk_size_mb,
        })
    });
    let (events, events_error) = events_of(events, most)?;
    Ok(ShardingReply {
        version: cluster.version.clone(),
        config_server: cluster.config_server.clone(),
        routers: cluster.routers.map(|routers| RoutersCount { active: routers.active, total: routers.total }),
        balancer,
        migrations: cluster
            .migrations
            .map(|migrations| MigrationsCount { done: migrations.done, failed: migrations.failed }),
        shards: cluster.shards.iter().flatten().map(shard_of).collect(),
        zones: cluster.zones.clone(),
        collections: cluster.collections.iter().flatten().map(collection_of).collect(),
        events,
        events_error,
        errors: cluster.errors.clone(),
    })
}
