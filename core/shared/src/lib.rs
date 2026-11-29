//! The types every part of Datardo's core shares: the feature contract, the requests to engines, the app's state, and
//! the values as they cross the bridge. Pure: no driver, no Tauri, no clock, no file.

// A test may read its recorded files (clippy.toml forbids it to the crate's own code, R1.5).
#![cfg_attr(test, allow(clippy::disallowed_methods, clippy::disallowed_types))]

pub mod bridge;
pub mod color;
pub mod connection;
pub mod credentials;
pub mod engine_request;
pub mod exclusion;
pub mod feature;
pub mod feed;
pub mod formatting_rules;
pub mod ids;
pub mod js;
pub mod json;
pub mod mongosh_value;
pub mod product;
pub mod question;
pub mod state;
pub mod target;
pub mod text_units;
pub mod typed_reply;
pub mod utf8;
pub mod zone;
