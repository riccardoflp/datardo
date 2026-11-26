//! Ported from `src/features/index/index.ts`
//! The index area: the Indexes section of a collection, its indexes and search indexes, and the dialogs that create,
//! change and drop them. The Operations and the Reads of the area, as the runner starts them, are in [`features`];
//! Derivations and views are not listed.

pub mod change_plan;
pub mod command;
pub mod commands;
pub mod create;
pub mod create_search;
pub mod dialog;
pub mod drop;
pub mod drop_search;
pub mod edit;
pub mod edit_search;
pub mod hide;
pub mod list;
pub mod list_search;
pub mod parts;
pub mod properties;
pub mod search_checks;
pub mod search_dialog;
pub mod search_form;
pub mod search_summary;
pub mod show;
#[cfg(test)]
pub(crate) mod testing;
pub mod text;
pub mod types;
pub mod wildcard_checks;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(list::FEATURE),
        RunnableFeature::Read(list_search::FEATURE),
        RunnableFeature::Operation(create::FEATURE),
        RunnableFeature::Operation(edit::FEATURE),
        RunnableFeature::Operation(hide::FEATURE),
        RunnableFeature::Operation(drop::FEATURE),
        RunnableFeature::Operation(create_search::FEATURE),
        RunnableFeature::Operation(edit_search::FEATURE),
        RunnableFeature::Operation(drop_search::FEATURE),
    ]
}
