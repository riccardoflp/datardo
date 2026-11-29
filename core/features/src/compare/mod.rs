//! Ported from `src/features/compare/index.ts`
//! The compare area: two collections compared document by document, and what its cards share. Derivations and the
//! view are not listed in [`features`].

pub mod commands;
pub mod copy_document;
pub mod equality;
pub mod field_diff;
pub mod make_like;
pub mod page;
pub mod pairing;
pub mod read;
pub mod read_details;
pub mod show;
pub mod text;
pub mod types;
pub mod writes;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The Operations and the Reads of the compare area, as the runner starts them.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Continuing(read::FEATURE),
        RunnableFeature::Read(read_details::FEATURE),
        RunnableFeature::Operation(copy_document::FEATURE),
        RunnableFeature::Operation(make_like::FEATURE),
    ]
}
