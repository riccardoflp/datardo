//! Ported from `src/features/saved-query/remove-recent.ts`
//! Feature: saved-query.remove-recent
//!
//! Forgets one recent query of the collection, at once and without a question: **Remove from history** on an item of
//! **Recent**, started with `{ connection, database, collection, query }`. The others keep their order; the saved
//! queries and the query of the tab are not touched.

use super::recent::{list_answer, read_list, recent_step, same_query};
use super::text;
use super::types::{RecentQuery, arguments_of, nothing_to_do, read_query_text, scope_of, scope_path};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};

/// Feature: saved-query.remove-recent — `remove a query from the recent queries of Local / shop / orders`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let scope = scope_of(context, answers);
    let query = read_query_text(arguments_of(answers).get("query"));
    let (Some(scope), Some(query)) = (scope, query) else {
        return Ok(nothing_to_do(text::recent::REMOVE_TITLE, text::recent::REMOVE_CANNOT_UNDO));
    };
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let kept: Vec<RecentQuery> = list.recent.iter().filter(|each| !same_query(&each.query, &query)).cloned().collect();
    if kept.len() == list.recent.len() {
        return Ok(nothing_to_do(text::recent::REMOVE_TITLE, text::recent::REMOVE_CANNOT_UNDO));
    }
    Ok(run(Plan {
        title: text::recent::REMOVE_TITLE.to_owned(),
        steps: vec![Step::App(recent_step(&scope, &kept, text::recent::remove(&scope_path(&scope))))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::recent::REMOVE_CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.remove-recent", plan };
