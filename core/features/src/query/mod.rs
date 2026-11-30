//! Ported from `src/features/query/index.ts`
//! The query area: the bar of a collection tab, reading what the user types (`query.parse`), writing values back
//! (`query.format`), running it (`query.run`, `query.count`), restoring it (`query.restore`), and the hints of the
//! fields of a collection (`query.field-hints`). The Reads of the area, as the runner starts them, are in
//! [`features`]; its Derivations and Views are not listed: the window calls them. Its one Operation is
//! `query.position`.

pub mod commands;
pub mod count;
pub mod field_hints;
pub mod find_options;
pub mod format;
pub mod mongosh;
pub mod parse;
pub mod position;
pub mod restore;
pub mod run;
pub mod text;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Continuing(run::RUN),
        RunnableFeature::Read(count::COUNT),
        RunnableFeature::Read(field_hints::FIELD_HINTS),
        RunnableFeature::Operation(position::POSITION),
    ]
}

#[cfg(test)]
pub(crate) mod testing;
