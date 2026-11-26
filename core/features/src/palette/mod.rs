//! Ported from `src/features/palette/index.ts`
//! Go to (`src/features/palette`). [`features`] lists the Operations and the Reads of Go to, as the runner starts
//! them. Derivations and views are not listed; opening Go to from the main process (the menu bar on macOS) is.

pub mod commands;
pub mod find_collections;
pub mod find_keys;
pub mod open;
pub mod open_result;
pub mod rank;
pub mod recent;
pub mod run_command;
pub mod sources;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Read(recent::RECENT),
        RunnableFeature::Read(find_collections::FIND_COLLECTIONS),
        RunnableFeature::Read(find_keys::FIND_KEYS),
        RunnableFeature::Operation(open::OPEN),
        RunnableFeature::Operation(run_command::RUN_COMMAND),
        RunnableFeature::Operation(open_result::OPEN_RESULT),
    ]
}
