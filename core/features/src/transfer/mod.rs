//! The transfer area: copying, exporting, importing and generating documents. The modules are ported from
//! `src/features/transfer` as the rounds of the port reach them (rust-port.md).

pub mod ask;
pub mod commands;
pub mod csv_read;
pub mod csv_write;
pub mod export;
pub mod generate;
pub mod generate_values;
pub mod import_files;
pub mod json_parse;
pub mod text;
pub mod types;
pub mod values;

#[cfg(test)]
pub(crate) mod testing;
