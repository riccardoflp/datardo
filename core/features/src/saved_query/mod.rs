//! Ported from `src/features/saved-query/index.ts`
//! Saved and recent queries (`src/features/saved-query`). [`features`] lists the Operations and the Reads of the
//! saved-query area, as the runner starts them; Derivations and views are not listed.

pub mod choose_folder;
pub mod clear_recent;
pub mod commands;
pub mod connection_list;
pub mod delete;
pub mod file_format;
pub mod file_path;
pub mod list;
pub mod move_;
pub mod parse_file;
pub mod read_folder;
pub mod recent;
pub mod remove_recent;
pub mod rename;
pub mod reveal_file;
pub mod run;
pub mod save;
pub mod show;
pub mod text;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Read(list::FEATURE),
        RunnableFeature::Read(read_folder::FEATURE),
        RunnableFeature::Read(connection_list::FEATURE),
        RunnableFeature::Operation(recent::FEATURE),
        RunnableFeature::Operation(remove_recent::FEATURE),
        RunnableFeature::Operation(clear_recent::FEATURE),
        RunnableFeature::Operation(save::FEATURE),
        RunnableFeature::Operation(rename::FEATURE),
        RunnableFeature::Operation(move_::FEATURE),
        RunnableFeature::Operation(delete::FEATURE),
        RunnableFeature::Operation(reveal_file::FEATURE),
        RunnableFeature::Operation(choose_folder::FEATURE),
        RunnableFeature::Read(choose_folder::DIALOG_FEATURE),
        RunnableFeature::Operation(run::FEATURE),
    ]
}

#[cfg(test)]
pub(crate) mod testing;
