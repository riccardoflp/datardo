//! Ported from `src/features/backup/index.ts`
//! Backups and restores of databases (`src/features/backup`): the Operations and the Reads of the area, as the runner
//! starts them, with the reads they ask for themselves. Derivations are not listed.

use datardo_shared::feature::RunnableFeature;

pub mod archive_read;
pub mod archive_write;
pub mod commands;
pub mod create;
pub mod creating;
pub mod folder_layout;
pub mod restore;
pub mod restoring;
pub mod text;
pub mod types;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(create::CREATE),
        RunnableFeature::Read(create::PATH_DIALOG),
        RunnableFeature::Read(create::LIST_READ),
        RunnableFeature::Read(create::DETAILS_READ),
        RunnableFeature::Read(create::NAMES_READ),
        RunnableFeature::Operation(restore::RESTORE),
        RunnableFeature::Read(restoring::choose::PATH_DIALOG),
        RunnableFeature::Read(restoring::reads::ARCHIVE_LIST_READ),
        RunnableFeature::Read(restoring::reads::FOLDER_LIST_READ),
        RunnableFeature::Read(restoring::reads::METADATA_READ),
        RunnableFeature::Read(restoring::reads::EXISTING_READ),
        RunnableFeature::Read(restoring::guards::INDEXES_READ),
    ]
}

#[cfg(test)]
pub(crate) mod testing;
