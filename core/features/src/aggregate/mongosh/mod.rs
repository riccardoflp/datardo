//! mongosh syntax, read and written without being evaluated: the stand-ins for `query.parse` and `query.format` that
//! the pipeline editor needs, and the helpers (`ObjectId("…")`, `ISODate("…")`) they share.

pub mod format;
pub mod helpers;
pub mod parse;
