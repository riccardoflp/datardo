//! The table area: how a collection's documents are shown, paged, formatted and copied (`src/features/table`).

pub mod match_;
pub mod matching;
pub mod page_window;
pub mod parts;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
