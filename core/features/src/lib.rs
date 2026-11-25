//! Every Operation and Read of Datardo's catalog, and the Derivations they use (feature-contract.md). Each area is a
//! module, `src/<area>/`, ported from `src/features/<area>` of the TypeScript core; it lists its runnable features in
//! its `features()`, and [`registry`] gathers them.
//!
//! Pure: no driver, no Tauri, no clock, no file, no environment. What a feature needs is in its context, or it asks
//! for a read.

pub mod gridfs;
pub mod playground;
pub mod query;
pub mod registry;
pub mod task;
pub mod tree;
