//! Rebuilding the versions of a document from the writes of the oplog, forwards and backwards. Ported from
//! `src/features/history/rebuild`.

pub mod backwards;
pub mod forwards;
