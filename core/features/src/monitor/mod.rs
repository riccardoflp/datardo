//! Ported from `src/features/monitor/index.ts`
//! MongoDB's monitor: the server's statistics, the slow queries, replication and sharding. `features()` lists the
//! Operations and the Reads of the Monitor page, as the runner starts them. Derivations and the views of the sections
//! are not listed; `monitor.show` is, for the tree, Go to and the MCP server, which open the page. The features of the
//! Operations and Slow queries sections (M30), then those of the Stats, Replication and Sharding sections (M31).

pub mod clear_profiler;
pub mod commands;
pub mod create_suggested_index;
pub mod group_slow_queries;
pub mod kill_operation;
pub mod open_slow_query;
pub mod oplog_summary;
pub mod parts;
pub mod query_shape;
pub mod read_collection_stats;
pub mod read_database_stats;
pub mod read_operations;
pub mod read_oplog;
pub mod read_replication;
pub mod read_server_status;
pub mod read_sharding;
pub mod read_sharding_events;
pub mod read_slow_queries;
pub mod replication_lag;
pub mod set_balancer;
pub mod set_collection_balancing;
pub mod set_log_threshold;
pub mod set_profiler;
pub mod show;
pub mod step_down;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod sharding_replies;
#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply, RunnableFeature};
use datardo_shared::json::Json;

fn read(
    id: &'static str,
    request: fn(&Context, &Json) -> Decided<ReadStart>,
    parse: fn(&[Reply], &Json) -> Decided<Json>,
) -> RunnableFeature {
    RunnableFeature::Read(ReadFeature { id, request, parse, after: None })
}

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        read("monitor.read-operations", read_operations::request, read_operations::parse),
        RunnableFeature::Operation(kill_operation::KILL_OPERATION),
        read("monitor.read-slow-queries", read_slow_queries::request, read_slow_queries::parse),
        RunnableFeature::Operation(set_profiler::SET_PROFILER),
        RunnableFeature::Operation(set_log_threshold::SET_LOG_THRESHOLD),
        RunnableFeature::Operation(clear_profiler::CLEAR_PROFILER),
        RunnableFeature::Operation(create_suggested_index::CREATE_SUGGESTED_INDEX),
        RunnableFeature::Operation(open_slow_query::FEATURE),
        read("monitor.read-server-status", read_server_status::request, read_server_status::parse),
        read("monitor.read-database-stats", read_database_stats::request, read_database_stats::parse),
        read("monitor.read-collection-stats", read_collection_stats::request, read_collection_stats::parse),
        read("monitor.read-replication", read_replication::request, read_replication::parse),
        read("monitor.read-oplog", read_oplog::request, read_oplog::parse),
        read("monitor.read-sharding", read_sharding::request, read_sharding::parse),
        read("monitor.read-sharding-events", read_sharding_events::request, read_sharding_events::parse),
        RunnableFeature::Operation(step_down::STEP_DOWN),
        RunnableFeature::Operation(set_balancer::SET_BALANCER),
        RunnableFeature::Operation(set_collection_balancing::SET_COLLECTION_BALANCING),
    ]
}
