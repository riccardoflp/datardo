//! The types every part of Datardo's core shares: the feature contract, the requests to engines, the app's state, and
//! the values as they cross the bridge. Pure: no driver, no Tauri, no clock, no file.

pub mod bridge;
pub mod color;
pub mod engine_request;
pub mod feature;
pub mod ids;
pub mod json;
pub mod question;
pub mod state;
pub mod target;
