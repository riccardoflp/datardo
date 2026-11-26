//! The table area: how a collection's documents are shown, paged, formatted and copied (`src/features/table`).

pub mod arrange_columns;
pub mod collapse;
pub mod commands;
pub mod copy;
pub mod copy_path;
pub mod copy_value;
pub mod detect_columns;
pub mod expand;
pub mod layout;
pub mod matching;
pub mod page_window;
pub mod parts;
pub mod text;
pub mod toggle_formatting;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
