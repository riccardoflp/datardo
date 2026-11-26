//! Ported from `src/features/settings/index.ts`
//! The settings area: the Settings page, and the Operations that change and reset a setting. Derivations and views
//! are not listed in [`features`].

pub mod change;
pub mod commands;
pub mod page;
pub mod read;
pub mod reset;
pub mod text;
pub mod types;
pub mod validate;

use datardo_shared::feature::{OperationFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(OperationFeature { id: "settings.change", plan: change::plan }),
        RunnableFeature::Operation(OperationFeature { id: "settings.reset", plan: reset::plan }),
        RunnableFeature::Operation(page::OPEN),
    ]
}
