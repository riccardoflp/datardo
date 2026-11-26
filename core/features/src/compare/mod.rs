//! The compare area: two collections compared document by document, and what its cards share.

pub mod commands;
pub mod copy_document;
pub mod equality;
pub mod field_diff;
pub mod make_like;
pub mod page;
pub mod pairing;
pub mod read;
pub mod read_details;
pub mod text;
pub mod types;
pub mod writes;

#[cfg(test)]
pub(crate) mod testing;
