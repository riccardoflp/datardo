//! MongoDB's monitor: the server's statistics, the slow queries, replication and sharding.

pub mod oplog_summary;
pub mod parts;
pub mod query_shape;
pub mod replication_lag;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
