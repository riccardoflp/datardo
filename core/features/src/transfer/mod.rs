//! The transfer area: copying, exporting, importing and generating documents. The modules are ported from
//! `src/features/transfer` as the rounds of the port reach them (rust-port.md).

pub mod ask;
pub mod commands;
pub mod generate;
pub mod generate_values;
pub mod text;
pub mod types;
pub mod values;

#[cfg(test)]
pub(crate) mod testing;
