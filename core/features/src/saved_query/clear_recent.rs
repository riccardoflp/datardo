//! Ported from `src/features/saved-query/clear-recent.ts`
//! Feature: saved-query.clear-recent
//!
//! Forgets every recent query of the collection, after the confirmation *Clear the recent queries of orders?* The
//! saved queries stay, and so do the recent queries of the other collections and of the other connections.

use super::recent::recent_step;
use super::text;
use super::types::{nothing_to_do, scope_of, scope_path};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Step, Undo, run};

/// Feature: saved-query.clear-recent — `clear the recent queries of Local / shop / orders`, confirmed.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(scope) = scope_of(context, answers) else {
        return Ok(nothing_to_do(text::commands::CLEAR_RECENT, text::recent::CLEAR_CANNOT_UNDO));
    };
    Ok(run(Plan {
        title: text::recent::clear_question(&scope.collection),
        steps: vec![Step::App(recent_step(&scope, &[], text::recent::clear(&scope_path(&scope))))],
        danger: Danger::Confirm {
            text: text::recent::CLEAR_TEXT.to_owned(),
            button: text::recent::CLEAR_BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::recent::CLEAR_CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.clear-recent", plan };
