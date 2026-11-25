//! The history area: the writes to one document found in the oplog, the versions rebuilt from them, and which were
//! Datardo's. Ported from `src/features/history`.

pub mod own_writes;
pub mod rebuild;
pub mod text;
pub mod time;
pub mod types;
pub mod update_changes;
