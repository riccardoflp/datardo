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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_clear_recent {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::testing::{answers_with, app_args, context_on_local, plan_of, step_texts};
        use serde_json::json;

        fn planned() -> Outcome {
            plan(&context_on_local("saved-query.clear-recent"), &answers_with(&json!({}))).unwrap()
        }

        #[test]
        fn asks_clear_the_recent_queries_of_orders_with_saved_queries_are_kept_and_the_button_clear() {
            let outcome = planned();
            assert_match(
                plan_of(&outcome),
                &json!({
                    "title": "Clear the recent queries of orders?",
                    "danger": { "kind": "confirm", "text": "Saved queries are kept.", "button": "Clear" },
                    "undo": { "cannot": "The recent queries are forgotten." },
                }),
            );
            assert_eq!(step_texts(&outcome), ["clear the recent queries of Local / shop / orders"]);
        }

        #[test]
        fn empties_the_recent_queries_of_this_collection_of_this_connection_only_and_touches_no_saved_query() {
            let outcome = planned();
            assert_eq!(plan_of(&outcome).steps.len(), 1);
            assert_eq!(
                app_args(&outcome, "saved-query.set-recent"),
                json!({ "connection": "c-local", "database": "shop", "collection": "orders", "recent": [] })
            );
        }
    }
}
