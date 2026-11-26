//! The table area: how a collection's documents are shown, paged, formatted and copied (`src/features/table`).

pub mod arrange_columns;
pub mod collapse;
pub mod commands;
pub mod copy;
pub mod copy_path;
pub mod copy_value;
pub mod detect_columns;
pub mod expand;
pub mod export_formatting;
pub mod format_field;
pub mod format_scopes;
pub mod formatting_file;
pub mod import_formatting;
pub mod layout;
pub mod match_;
pub mod matching;
pub mod move_format_rule;
pub mod page_window;
pub mod parts;
pub mod refresh;
pub mod text;
pub mod toggle_formatting;
pub mod types;

#[cfg(test)]
pub(crate) mod format_transfer;
#[cfg(test)]
pub(crate) mod testing;
