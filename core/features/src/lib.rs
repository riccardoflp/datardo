//! Every Operation and Read of Datardo's catalog, and the Derivations they use (feature-contract.md). Each area is a
//! module, `src/<area>/`, ported from `src/features/<area>` of the TypeScript core; it lists its runnable features in
//! its `features()`, and [`registry`] gathers them.
//!
//! Pure: no driver, no Tauri, no clock, no file, no environment. What a feature needs is in its context, or it asks
//! for a read.

// A test fails by unwrapping, expecting or panicking.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// A test may read its recorded replies from files (clippy.toml forbids it to the crate's own code, R1.5).
#![cfg_attr(test, allow(clippy::disallowed_methods, clippy::disallowed_types))]

pub mod advisor;
pub mod aggregate;
pub mod backup;
pub mod chart;
pub mod codegen;
pub mod command;
pub mod compare;
pub mod connection;
pub mod console;
pub mod document;
pub mod explain;
pub mod field;
pub mod gridfs;
pub mod history;
pub mod home;
pub mod index;
pub mod key;
pub mod manage;
pub mod mcp;
pub mod monitor;
pub mod nav;
pub mod oplog;
pub mod palette;
pub mod playground;
pub mod pubsub;
pub mod query;
pub mod registry;
pub mod relation;
pub mod runner;
pub mod saved_query;
pub mod schema;
pub mod search;
pub mod server;
pub mod settings;
pub mod structure;
pub mod tab;
pub mod table;
pub mod task;
pub mod transfer;
pub mod tree;
pub mod undo;
pub mod user;
pub mod value;
pub mod watch;
pub mod window;
