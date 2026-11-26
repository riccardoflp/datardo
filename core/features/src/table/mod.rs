//! The table area: how a collection's documents are shown, paged, formatted and copied (`src/features/table`).

pub mod export_formatting;
pub mod format_field;
pub mod format_scopes;
pub mod formatting_file;
pub mod import_formatting;
pub mod matching;
pub mod move_format_rule;
pub mod page_window;
pub mod parts;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod format_transfer;
#[cfg(test)]
pub(crate) mod testing;
