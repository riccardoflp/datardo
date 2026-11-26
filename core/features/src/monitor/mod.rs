//! MongoDB's monitor: the server's statistics, the slow queries, replication and sharding.

pub mod clear_profiler;
pub mod create_suggested_index;
pub mod kill_operation;
pub mod oplog_summary;
pub mod parts;
pub mod query_shape;
pub mod read_operations;
pub mod read_slow_queries;
pub mod replication_lag;
pub mod set_log_threshold;
pub mod set_profiler;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
