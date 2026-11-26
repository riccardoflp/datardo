//! The types every part of Datardo's core shares: the feature contract, the requests to engines, the app's state, and
//! the values as they cross the bridge. Pure: no driver, no Tauri, no clock, no file.

pub mod bridge;
pub mod color;
pub mod connection;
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
