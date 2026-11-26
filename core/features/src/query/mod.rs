//! The query area: the bar of a collection tab, reading what the user types (`query.parse`), writing values back
//! (`query.format`), and the hints of the fields of a collection (`query.field-hints`).

pub mod commands;
pub mod field_hints;
pub mod format;
pub mod mongosh;
pub mod parse;
pub mod position;
pub mod text;

#[cfg(test)]
pub(crate) mod testing;
