//! Datardo's data folder and secret storage (data.md; security.md, "Secrets"): every stored file with its format, its
//! migrations and its atomic, private writes, and the secret storage encrypted with a key the system's keychain holds
//! (D26, D79), which reads once what the Electron application kept (Q148). Ported from `src/storage` and from
//! `src/main/secrets.ts` and `src/main/file-crypto.ts`.
//!
//! The Rust application opens the Electron application's data folder (D77): every file is read and written as
//! TypeScript read and wrote it, byte for byte (`JSON.stringify(value, null, 2)` and a line ending, JavaScript's order
//! of keys).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod connection_state;
pub mod connections;
pub mod electron;
pub mod file_crypto;
pub mod formatting;
mod js;
pub mod keychain;
pub mod known_hosts;
pub mod modes;
pub mod queries_folder;
pub mod saved_queries;
pub mod secret;
pub mod secrets;
pub mod store;
pub mod tasks;
pub mod undo;

pub use secret::Secret;
pub use store::{
    Found, Migration, PRIVATE_MODES, Store, StoredFile, Unreadable, WRITE_DELAY, write_atomically, write_once,
};
