//! Ported from `src/features/saved-query/delete.ts`
//! Feature: saved-query.delete
//!
//! Deletes a saved query: one for me at once, one in the folder after a confirmation, with its file. Started with
//! `{ connection, database, collection, saved }` (`saved_ref_of`). The recent query equal to it stays. The main process
//! deletes the folders the file leaves empty, up to the queries folder, which is kept.

use super::list::CollectionQueries;
use super::recent::{list_answer, read_list};
use super::text;
use super::types::{
    CollectionScope, FolderSavedQuery, MySavedQuery, SavedQuery, file_step, find_saved, full_path, mine_step,
    namespace_of, nothing_to_do, pin_steps, saved_ref_of, scope_of,
};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, FileAction, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, JsonObject};

/// The saved queries for me of a list, without the one given (the same item, not an equal one).
pub(crate) fn mine_without(list: &CollectionQueries, query: &SavedQuery) -> Vec<MySavedQuery> {
    list.saved
        .iter()
        .filter(|each| !std::ptr::eq(*each, query))
        .filter_map(|each| match each {
            SavedQuery::Me(mine) => Some(mine.clone()),
            SavedQuery::Folder(_) => None,
        })
        .collect()
}

fn delete_mine(
    context: &Context,
    scope: &CollectionScope,
    list: &CollectionQueries,
    saved: &SavedQuery,
    query: &MySavedQuery,
) -> Outcome {
    let queries = mine_without(list, saved);
    let namespace = namespace_of(&scope.database, &scope.collection);
    let mut steps = vec![Step::App(mine_step(
        scope,
        &queries,
        text::delete::for_me_step(&query.name, &namespace, &scope.connection_name),
    ))];
    steps.extend(pin_steps(context, scope, saved, None).into_iter().map(Step::App));
    run(Plan {
        title: text::delete::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::delete::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

fn delete_file(context: &Context, scope: &CollectionScope, saved: &SavedQuery, query: &FolderSavedQuery) -> Outcome {
    let Some(folder) = &scope.queries_folder else {
        return nothing_to_do(text::delete::TITLE, text::delete::CANNOT_UNDO);
    };
    let mut more = JsonObject::new();
    more.insert("failure".to_owned(), Json::from(text::delete::COULD_NOT_DELETE));
    let mut steps = vec![Step::File(file_step(
        FileAction::Delete,
        folder,
        &query.file,
        context.platform,
        text::steps::delete(&full_path(folder, &query.file, context.platform)),
        more,
    ))];
    steps.extend(pin_steps(context, scope, saved, None).into_iter().map(Step::App));
    run(Plan {
        title: text::delete::question(&query.name),
        steps,
        danger: Danger::Confirm { text: text::delete::text(&query.file), button: text::delete::BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: text::delete::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// Feature: saved-query.delete — forgets a query for me, or deletes the file of one in the folder, confirmed.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (Some(scope), Some(reference)) = (scope_of(context, answers), saved_ref_of(answers)) else {
        return Ok(nothing_to_do(text::delete::TITLE, text::delete::CANNOT_UNDO));
    };
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let Some(saved) = find_saved(&list.saved, &reference) else {
        return Ok(nothing_to_do(text::delete::TITLE, text::delete::CANNOT_UNDO));
    };
    Ok(match saved {
        SavedQuery::Me(query) => delete_mine(context, &scope, &list, saved, query),
        SavedQuery::Folder(query) => delete_file(context, &scope, saved, query),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.delete", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_delete {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::saved_query::testing::{
            REPO_FOLDER, context_on_local, file_steps, in_folder, mine, names_of_mine, on, paid, plan_of, step_texts,
        };
        use serde_json::json;

        fn planned(answers: &Answers) -> Outcome {
            plan(&context_on_local("saved-query.delete"), answers).unwrap()
        }

        #[test]
        fn removes_a_query_for_me_at_once_without_a_question() {
            let query = SavedQuery::Me(mine("Paid", paid()));
            let outcome = planned(&on(&query, vec![query.clone(), SavedQuery::Me(mine("Other", paid()))], &json!({})));
            assert_json(&plan_of(&outcome).danger, &json!({ "kind": "none" }));
            assert_eq!(step_texts(&outcome), ["delete the query \"Paid\" of shop.orders for me on Local"]);
            assert_eq!(names_of_mine(&outcome), ["Other"]);
        }

        #[test]
        fn asks_before_deleting_the_file_of_a_query_in_the_folder_and_deletes_that_file_only() {
            let query = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let other = SavedQuery::Folder(in_folder("Other", "other.json", paid()));
            let outcome = planned(&on(&query, vec![query.clone(), other], &json!({})));
            assert_match(
                plan_of(&outcome),
                &json!({
                    "title": "Delete the saved query \"Paid\" from the folder?",
                    "danger": { "kind": "confirm", "text": "Its file shop/orders/paid.json is deleted.", "button": "Delete" },
                }),
            );
            assert_eq!(step_texts(&outcome), [format!("delete {REPO_FOLDER}\\shop\\orders\\paid.json")]);
            assert_match(
                &file_steps(&outcome),
                &json!([{
                    "action": "delete",
                    "content": { "args": { "queriesFolder": REPO_FOLDER, "file": "shop/orders/paid.json" } },
                }]),
            );
        }

        #[test]
        fn does_not_touch_the_recent_query_equal_to_the_one_deleted() {
            let query = SavedQuery::Me(mine("Paid", paid()));
            let outcome = planned(&on(&query, vec![query.clone()], &json!({})));
            assert!(
                !plan_of(&outcome)
                    .steps
                    .iter()
                    .any(|step| matches!(step, Step::App(step) if step.action == "saved-query.set-recent"))
            );
        }
    }

    mod the_pin_of_a_saved_query {
        use super::super::*;
        use crate::saved_query::testing::{app_args, app_state, context_on, in_folder, on, paid, plan_of, with_pins};
        use crate::saved_query::types::pin_of_saved;
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn goes_with_a_query_deleted_and_is_not_touched_for_a_query_that_is_not_pinned() {
            let folder = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let context =
                context_on("saved-query.delete", "c-local", with_pins(app_state(), std::slice::from_ref(&folder)));
            let deleted = plan(&context, &on(&folder, vec![folder.clone()], &json!({}))).unwrap();
            assert_eq!(
                app_args(&deleted, "saved-query.set-pin"),
                json!({ "connection": "c-local", "from": to_json(&pin_of_saved(&folder)), "to": null })
            );
            let other = SavedQuery::Folder(in_folder("Other", "other.json", paid()));
            let untouched = plan(&context, &on(&other, vec![other.clone()], &json!({}))).unwrap();
            assert!(
                !plan_of(&untouched)
                    .steps
                    .iter()
                    .any(|step| matches!(step, Step::App(step) if step.action == "saved-query.set-pin"))
            );
        }
    }

    mod the_file_steps_of_the_queries_folder {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::rename::plan as rename_plan;
        use crate::saved_query::testing::{context_on_local, file_steps, in_folder, on, paid};
        use serde_json::json;

        #[test]
        fn say_what_failed_before_the_reason_of_the_system() {
            let folder = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let deleted =
                plan(&context_on_local("saved-query.delete"), &on(&folder, vec![folder.clone()], &json!({}))).unwrap();
            assert_match(
                &file_steps(&deleted)[0].content.as_ref().map(|content| &content.args),
                &json!({ "failure": "Could not delete the query:" }),
            );
            let renamed = rename_plan(
                &context_on_local("saved-query.rename"),
                &on(&folder, vec![folder.clone()], &json!({ "name": "Paid now" })),
            )
            .unwrap();
            let args: Vec<Option<&Json>> =
                file_steps(&renamed).iter().map(|step| step.content.as_ref().map(|content| &content.args)).collect();
            assert_match(
                &args,
                &json!([{ "failure": "Could not rename the query:" }, { "failure": "Could not rename the query:" }]),
            );
        }
    }
}
