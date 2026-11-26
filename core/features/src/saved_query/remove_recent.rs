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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_remove_recent {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::saved_query::testing::{
            answers_with_more, app_args, context_on_local, find, list_json, mine, now, plan_of, query_args, step_texts,
        };
        use crate::saved_query::types::{SavedQuery, recent_json};
        use datardo_shared::json::Json;
        use serde_json::json;

        fn three() -> Vec<RecentQuery> {
            vec![
                RecentQuery { query: find("{ a: 1 }", "", ""), at: now() - 1000.0 },
                RecentQuery { query: find("{ b: 1 }", "", ""), at: now() - 2000.0 },
                RecentQuery { query: find("{ c: 1 }", "", ""), at: now() - 3000.0 },
            ]
        }

        fn planned(answers: &Answers) -> Outcome {
            plan(&context_on_local("saved-query.remove-recent"), answers).unwrap()
        }

        #[test]
        fn removes_the_second_of_three_recent_queries_and_leaves_the_other_two_in_their_order_at_once() {
            let three = three();
            let outcome = planned(&answers_with_more(
                &query_args(&find("{ b: 1 }", "", "")),
                &json!({ "list": list_json(vec![], three.clone()) }),
            ));
            assert_eq!(step_texts(&outcome), ["remove a query from the recent queries of Local / shop / orders"]);
            assert_eq!(
                app_args(&outcome, "saved-query.set-recent")["recent"],
                json!([recent_json(&three[0]), recent_json(&three[2])])
            );
            assert_json(&plan_of(&outcome).danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn changes_neither_the_saved_queries_nor_the_query_of_the_tab() {
            let saved = vec![SavedQuery::Me(mine("A", find("{ a: 1 }", "", "")))];
            let outcome = planned(&answers_with_more(
                &query_args(&find("{ a: 1 }", "", "")),
                &json!({ "list": list_json(saved, three()) }),
            ));
            let kinds: Vec<String> = plan_of(&outcome)
                .steps
                .iter()
                .map(|step| match step {
                    Step::App(step) => step.action.clone(),
                    other => to_kind(other),
                })
                .collect();
            assert_eq!(kinds, ["saved-query.set-recent"]);
            assert!(plan_of(&outcome).after.is_empty());
        }

        fn to_kind(step: &Step) -> String {
            datardo_shared::json::to_json(step).get("kind").and_then(Json::as_str).unwrap_or("").to_owned()
        }

        #[test]
        fn removes_the_last_recent_query_leaving_none() {
            let first = three().remove(0);
            let outcome = planned(&answers_with_more(
                &query_args(&find("{ a: 1 }", "", "")),
                &json!({ "list": list_json(vec![], vec![first]) }),
            ));
            assert_eq!(app_args(&outcome, "saved-query.set-recent")["recent"], json!([]));
        }
    }
}
