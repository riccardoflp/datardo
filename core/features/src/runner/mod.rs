//! Ported from `src/features/runner/index.ts`
//! The runner area: the errors in the product's words, the notifications and the Log, the one text of a step, and what
//! stops a cancelled query on the server (`runner.cancel`).
//! Derivations and views are not listed in [`features`].

pub mod commands;
pub mod error;
pub mod kill;
pub mod log;
pub mod notify;
pub mod step_text;
pub mod text;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![RunnableFeature::Operation(log::OPEN)]
}
