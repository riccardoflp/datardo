//! Every Operation and Read of Datardo's catalog, and the Derivations they use (feature-contract.md). Each area is a
//! module, `src/<area>/`, ported from `src/features/<area>` of the TypeScript core; it lists its runnable features in
//! its `features()`, and [`registry`] gathers them.
//!
//! Pure: no driver, no Tauri, no clock, no file, no environment. What a feature needs is in its context, or it asks
//! for a read.

pub mod backup;
pub mod codegen;
pub mod command;
pub mod document;
pub mod explain;
pub mod field;
pub mod home;
pub mod key;
pub mod manage;
pub mod nav;
pub mod oplog;
pub mod palette;
pub mod pubsub;
pub mod registry;
pub mod runner;
pub mod saved_query;
pub mod search;
pub mod settings;
pub mod structure;
pub mod tab;
pub mod table;
pub mod undo;
pub mod value;
pub mod watch;

mod js_like;
mod unicode;
