//! Ported from `src/features/document/index.ts`
//! The document area: reading, editing, inserting and deleting documents (`src/features/document`). Its Operations
//! and its Read are listed in [`features`], as the runner starts them; Derivations and views are not listed.

pub mod commands;
pub mod copy_path;
pub mod copy_value;
pub mod delete;
pub mod delete_many;
pub mod delete_selected;
pub mod duplicate;
pub mod inline_edit;
pub mod insert;
pub mod insert_from_tab;
pub mod keep_numeric_types;
pub mod parse_insert_text;
pub mod read;
pub mod restore_version;
pub mod save;
#[cfg(test)]
pub(crate) mod testing;
pub mod text;
pub mod types;
pub mod update_many;
pub mod update_selected;
pub mod write;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Read(read::FEATURE),
        RunnableFeature::Operation(inline_edit::FEATURE),
        RunnableFeature::Operation(copy_value::FEATURE),
        RunnableFeature::Operation(copy_path::FEATURE),
        RunnableFeature::Operation(save::FEATURE),
        RunnableFeature::Operation(insert::FEATURE),
        RunnableFeature::Operation(insert_from_tab::FEATURE),
        RunnableFeature::Operation(duplicate::FEATURE),
        RunnableFeature::Operation(delete::FEATURE),
        RunnableFeature::Operation(delete_selected::FEATURE),
        RunnableFeature::Operation(update_many::FEATURE),
        RunnableFeature::Operation(update_selected::FEATURE),
        RunnableFeature::Operation(delete_many::FEATURE),
        RunnableFeature::Operation(restore_version::FEATURE),
    ]
}
