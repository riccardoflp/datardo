//! Ported from `src/features/transfer/index.ts`
//! The transfer area: copying, exporting, importing and generating documents. Its Operations and its Reads, as the
//! runner starts them, with the reads they ask for themselves; Derivations are not listed.

pub mod ask;
pub mod commands;
pub mod copy_collection;
pub mod csv_read;
pub mod csv_write;
pub mod ends;
pub mod export;
pub mod generate;
pub mod generate_values;
pub mod import;
pub mod import_files;
pub mod json_parse;
pub mod r#move;
pub mod paste;
pub mod text;
pub mod types;
pub mod values;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::{OperationFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(OperationFeature { id: "transfer.export", plan: export::plan }),
        RunnableFeature::Read(export::FILE_READ),
        RunnableFeature::Operation(OperationFeature { id: "transfer.import", plan: import::plan }),
        RunnableFeature::Read(import::FILE_DIALOG),
        RunnableFeature::Read(import::FILE_READ),
        RunnableFeature::Operation(OperationFeature { id: "transfer.copy-collection", plan: copy_collection::plan }),
        RunnableFeature::Read(copy_collection::SOURCE_READ),
        RunnableFeature::Read(copy_collection::COUNT_READ),
        RunnableFeature::Operation(OperationFeature { id: "transfer.generate", plan: generate::plan }),
        RunnableFeature::Read(generate::SAMPLE_READ),
        RunnableFeature::Read(generate::LARGEST_ID_READ),
        RunnableFeature::Operation(paste::FEATURE),
        RunnableFeature::Operation(r#move::FEATURE),
        RunnableFeature::Read(paste::reads::LIST_READ),
        RunnableFeature::Read(paste::reads::DETAILS_READ),
    ]
}
