//! The relation area: the references between collections, found from samples, and the Relationship diagram. The
//! modules are ported from `src/features/relation` as the rounds of the port reach them (rust-port.md).

pub mod candidates;
pub mod commands;
pub mod detect;
pub mod fields;
pub mod kept;
pub mod layout;
pub mod model;
pub mod name_match;
pub mod referrers;
pub mod svg;
pub mod targets;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
