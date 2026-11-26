//! The search area: the Search documents page (`src/features/search`).

pub mod collections;
pub mod commands;
pub mod match_;
pub mod model;
pub mod scan;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
