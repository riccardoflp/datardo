//! MongoDB's monitor: the server's statistics, the slow queries, replication and sharding.

pub mod oplog_summary;
pub mod parts;
pub mod query_shape;
pub mod read_sharding;
pub mod read_sharding_events;
pub mod replication_lag;
pub mod set_balancer;
pub mod set_collection_balancing;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod sharding_replies;
#[cfg(test)]
pub(crate) mod testing;
