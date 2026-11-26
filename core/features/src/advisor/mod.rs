//! The Index advisor: the indexes to create, the redundant and the unused ones, from the indexes and the slow
//! operations of a deployment.

pub mod parts;
pub mod prefix;
pub mod read_indexes;
pub mod read_slow_operations;
pub mod redundant_indexes;
pub mod text;
pub mod turn_on_profiler;
pub mod types;
pub mod unused_indexes;

#[cfg(test)]
pub(crate) mod testing;
