//! Ported from `src/features/gridfs/index.ts`
//! The GridFS area: the buckets of a database, their files, and what the inspector shows of a file. Ported from
//! `src/features/gridfs`. Derivations and the views are not listed in [`features`]; `gridfs.show` is, for the tree,
//! the notification of an upload and Go to, which open the page of a bucket.

pub mod buckets;
pub mod commands;
pub mod content_type;
pub mod create_bucket;
pub mod delete;
pub mod download;
pub mod drop_bucket;
pub mod edit_metadata;
pub mod filter;
pub mod hex_dump;
pub mod list;
pub mod open;
pub mod preview;
pub mod rename;
pub mod show;
pub mod size_text;
#[cfg(test)]
pub(crate) mod testing;
pub mod text;
pub mod types;
pub mod upload;
pub mod write;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start, with the auxiliary reads of its operations.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(list::FEATURE),
        RunnableFeature::Read(list::FILE_READ),
        RunnableFeature::Continuing(preview::FEATURE),
        RunnableFeature::Operation(upload::FEATURE),
        RunnableFeature::Read(write::upload::EXISTING_READ),
        RunnableFeature::Read(write::upload::REPLACED_READ),
        RunnableFeature::Read(write::file::CHOOSE_READ),
        RunnableFeature::Operation(create_bucket::FEATURE),
        RunnableFeature::Operation(download::FEATURE),
        RunnableFeature::Operation(open::FEATURE),
        RunnableFeature::Read(write::file::TEMPORARY_READ),
        RunnableFeature::Operation(rename::FEATURE),
        RunnableFeature::Operation(edit_metadata::FEATURE),
        RunnableFeature::Operation(delete::FEATURE),
        RunnableFeature::Operation(drop_bucket::FEATURE),
        RunnableFeature::Read(drop_bucket::COUNT_READ),
    ]
}
