//! Ported from `src/features/undo/index.ts`
//! The undo history (`src/features/undo`): the Operations and the Reads of the area, as the runner starts them
//! ([`features`]). Derivations and views are not listed. Two Reads have no card of their own: what `undo.record`
//! keeps (`undo.keep`) and an operation's file with its records as they are now (`undo.read-operation`), both
//! answered by the main process.
//!
//! What the runner calls around a plan that keeps something (`runner.run`, step 3): [`plans::record_args`] turns the
//! plan into the arguments of `undo.record` ([`record::RECORD`]), whose reads are [`reads::keep::KEEP`]; the
//! confirmation's line on undo is [`note::undo_note`]; the notification's **Undo** is [`notification::view`]. An
//! undo's steps and what it keeps of its own are [`revert_plan::revert_steps`], and its result as the card says it
//! [`revert::revert_report`].

pub mod changed_since;
pub mod clear;
pub mod commands;
pub mod details;
pub mod files;
pub mod forget_connection;
pub mod kept;
pub mod last;
pub mod limits;
pub mod note;
pub mod notification;
pub mod per_connection;
pub mod plans;
pub mod prune_order;
pub mod reads;
pub mod record;
pub mod remove;
pub mod revert;
pub mod revert_plan;
pub mod show;
pub mod state;
pub mod text;
pub mod types;
pub mod writes_of;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start. The runner records a plan only when the registry has
/// `undo.record`.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::OPEN),
        RunnableFeature::Operation(record::RECORD),
        RunnableFeature::Operation(revert::REVERT),
        RunnableFeature::Operation(last::LAST),
        RunnableFeature::Operation(clear::CLEAR),
        RunnableFeature::Operation(remove::REMOVE),
        RunnableFeature::Operation(limits::LIMITS),
        RunnableFeature::Operation(per_connection::PER_CONNECTION),
        RunnableFeature::Operation(forget_connection::FORGET_CONNECTION),
        RunnableFeature::Read(details::DETAILS),
        RunnableFeature::Read(reads::keep::KEEP),
        RunnableFeature::Read(reads::operation::OPERATION),
    ]
}
