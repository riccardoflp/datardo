//! Ported from `src/features/saved-query/move.ts`
//! Feature: saved-query.move
//!
//! Moves a saved query between the two places: **Move to the folder** writes a query for me as a file of the queries
//! folder (asking the folder when the connection has none, and to replace another query of that name), then forgets it
//! for me; **Move to my queries**, confirmed, saves it for me, without its `connection`, then deletes its file. Started
//! with `{ connection, database, collection, saved }` (`saved_ref_of`). The main process deletes the folders the file
//! leaves empty, up to the queries folder, which is kept.

use super::delete::mine_without;
use super::list::CollectionQueries;
use super::recent::{list_answer, read_list};
use super::save::{LAST_PLACE_KEY, Saving, WriteWhere, folder_write};
use super::text;
use super::types::{
    CollectionScope, FolderSavedQuery, MySavedQuery, SavedQuery, file_step, find_saved, full_path, mine_in, mine_step,
    namespace_of, nothing_to_do, pin_steps, saved_ref_of, scope_of,
};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, FileAction, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, JsonObject};

fn to_folder(
    context: &Context,
    answers: &Answers,
    scope: &CollectionScope,
    list: &CollectionQueries,
    saved: &SavedQuery,
    query: &MySavedQuery,
) -> Outcome {
    let saving =
        Saving { name: query.name.clone(), description: query.description.clone(), query: query.query.clone() };
    let place = WriteWhere { scope, list, failure: Some(text::move_::COULD_NOT_MOVE) };
    let write = match folder_write(context, answers, place, &saving) {
        Ok(write) => write,
        Err(outcome) => return outcome,
    };
    let remaining = mine_without(list, saved);
    let namespace = namespace_of(&scope.database, &scope.collection);
    let forget =
        mine_step(scope, &remaining, text::move_::remove_mine(&query.name, &namespace, &scope.connection_name));
    let moved = SavedQuery::Folder(FolderSavedQuery {
        name: query.name.clone(),
        description: None,
        connection: None,
        database: scope.database.clone(),
        collection: scope.collection.clone(),
        query: query.query.clone(),
        file: write.file.clone(),
    });
    let (title, danger) = match &write.replaced {
        None => (text::move_::TO_FOLDER_TITLE.to_owned(), NO_DANGER),
        Some(replaced) => (
            text::save::replace_question(&scope.collection, &query.name),
            Danger::Confirm {
                text: text::save::replace_text(&replaced.file),
                button: text::save::REPLACE_BUTTON.to_owned(),
            },
        ),
    };
    let mut steps = write.steps;
    steps.push(Step::App(forget));
    steps.extend(pin_steps(context, scope, saved, Some(&moved)).into_iter().map(Step::App));
    let mut after = write.after;
    after.push(After::Remember { key: LAST_PLACE_KEY.to_owned(), value: Json::from("folder") });
    run(Plan {
        title,
        steps,
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: text::move_::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

fn to_mine(
    context: &Context,
    scope: &CollectionScope,
    list: &CollectionQueries,
    saved: &SavedQuery,
    query: &FolderSavedQuery,
) -> Outcome {
    let Some(folder) = &scope.queries_folder else {
        return nothing_to_do(text::move_::TO_MINE_TITLE, text::move_::CANNOT_UNDO);
    };
    let entry = MySavedQuery {
        name: query.name.clone(),
        description: query.description.clone(),
        database: scope.database.clone(),
        collection: scope.collection.clone(),
        query: query.query.clone(),
        at: context.now,
    };
    let mine: Vec<MySavedQuery> = std::iter::once(entry.clone())
        .chain(mine_in(&list.saved).into_iter().filter(|each| each.name != query.name))
        .collect();
    let namespace = namespace_of(&scope.database, &scope.collection);
    let mut more = JsonObject::new();
    more.insert("failure".to_owned(), Json::from(text::move_::COULD_NOT_MOVE));
    let mut steps = vec![
        Step::App(mine_step(scope, &mine, text::save::for_me_step(&query.name, &namespace, &scope.connection_name))),
        Step::File(file_step(
            FileAction::Delete,
            folder,
            &query.file,
            context.platform,
            text::steps::delete(&full_path(folder, &query.file, context.platform)),
            more,
        )),
    ];
    steps.extend(pin_steps(context, scope, saved, Some(&SavedQuery::Me(entry))).into_iter().map(Step::App));
    run(Plan {
        title: text::move_::question(&query.name),
        steps,
        danger: Danger::Confirm { text: text::move_::text(&query.file), button: text::move_::BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: text::move_::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// Feature: saved-query.move — writes a query for me in the folder, or brings one of the folder back for me.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (Some(scope), Some(reference)) = (scope_of(context, answers), saved_ref_of(answers)) else {
        return Ok(nothing_to_do(text::move_::TO_FOLDER_TITLE, text::move_::CANNOT_UNDO));
    };
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let Some(saved) = find_saved(&list.saved, &reference) else {
        return Ok(nothing_to_do(text::move_::TO_FOLDER_TITLE, text::move_::CANNOT_UNDO));
    };
    Ok(match saved {
        SavedQuery::Me(query) => to_folder(context, answers, &scope, &list, saved, query),
        SavedQuery::Folder(query) => to_mine(context, &scope, &list, saved, query),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.move", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_move {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::testing::saved_ref;
        use crate::saved_query::testing::{
            REPO_FOLDER, app_args, app_state, context_on, context_on_local, file_steps, find, in_folder, mine,
            names_of_mine, now, on, paid as harness_paid, plan_of, question_of, step_texts, written_text,
        };
        use crate::saved_query::types::{QueryText, query_json};
        use datardo_shared::json::js_number;
        use serde_json::json;

        fn paid() -> QueryText {
            find("{ status: \"paid\" }", "{ at: -1 }", "{ total: 1 }")
        }

        fn planned(answers: &Answers) -> Outcome {
            plan(&context_on_local("saved-query.move"), answers).unwrap()
        }

        #[test]
        fn writes_paid_in_the_folder_with_its_filter_sort_projection_and_description_then_forgets_it_for_me() {
            let query = SavedQuery::Me(MySavedQuery {
                description: Some("Since the first".to_owned()),
                ..mine("Paid", paid())
            });
            let outcome = planned(&on(&query, vec![query.clone()], &json!({})));
            assert_eq!(
                step_texts(&outcome),
                [
                    format!("write {REPO_FOLDER}\\shop\\orders\\paid.json"),
                    "remove the query \"Paid\" of shop.orders for me on Local".to_owned(),
                ]
            );
            let written: Json = serde_json::from_str(&written_text(file_steps(&outcome).first().copied())).unwrap();
            assert_eq!(
                written,
                json!({
                    "name": "Paid",
                    "description": "Since the first",
                    "database": "shop",
                    "collection": "orders",
                    "filter": "{ status: \"paid\" }",
                    "sort": "{ at: -1 }",
                    "projection": "{ total: 1 }",
                })
            );
            assert_eq!(app_args(&outcome, "saved-query.set-mine")["queries"], json!([]));
        }

        #[test]
        fn asks_before_moving_paid_from_the_folder_to_my_queries_then_saves_it_for_me_and_deletes_its_file() {
            let query = SavedQuery::Folder(FolderSavedQuery {
                connection: Some("Local".to_owned()),
                ..in_folder("Paid", "paid.json", paid())
            });
            let outcome = planned(&on(&query, vec![query.clone()], &json!({})));
            assert_match(
                plan_of(&outcome),
                &json!({
                    "title": "Move \"Paid\" from the folder to your queries?",
                    "danger": {
                        "kind": "confirm",
                        "text": "Its file shop/orders/paid.json is deleted from the folder: once the change is committed, the others no longer have it.",
                        "button": "Move",
                    },
                }),
            );
            assert_eq!(
                step_texts(&outcome),
                [
                    "save the query \"Paid\" of shop.orders for me on Local".to_owned(),
                    format!("delete {REPO_FOLDER}\\shop\\orders\\paid.json"),
                ]
            );
            assert_eq!(
                app_args(&outcome, "saved-query.set-mine")["queries"][0],
                json!({
                    "name": "Paid",
                    "database": "shop",
                    "collection": "orders",
                    "query": query_json(&paid()),
                    "at": js_number(now()),
                })
            );
        }

        #[test]
        fn replaces_the_query_for_me_of_the_same_name_when_one_in_the_folder_is_moved_to_my_queries() {
            let query = SavedQuery::Folder(in_folder("Paid", "paid.json", harness_paid()));
            let saved = vec![
                SavedQuery::Me(mine("Paid", find("{ old: 1 }", "", ""))),
                query.clone(),
                SavedQuery::Me(mine("Other", harness_paid())),
            ];
            let outcome = planned(&on(&query, saved, &json!({})));
            assert_eq!(names_of_mine(&outcome), ["Paid", "Other"]);
        }

        #[test]
        fn asks_to_replace_another_paid_of_the_folder_the_confirmation_covers_the_whole_move() {
            let query = SavedQuery::Me(mine("Paid", find("{ mine: 1 }", "", "")));
            let saved = vec![SavedQuery::Folder(in_folder("Paid", "paid.json", harness_paid())), query.clone()];
            let outcome = planned(&on(&query, saved, &json!({})));
            assert_match(
                plan_of(&outcome),
                &json!({
                    "title": "The folder already has a query of orders named \"Paid\". Replace it?",
                    "danger": { "kind": "confirm", "button": "Replace" },
                }),
            );
            assert_eq!(plan_of(&outcome).steps.len(), 2);
        }

        #[test]
        fn asks_the_queries_folder_of_a_connection_that_has_none_before_moving_to_the_folder() {
            let query = SavedQuery::Me(mine("Paid", harness_paid()));
            let mut answers = on(&query, vec![query.clone()], &json!({}));
            answers.insert(
                "args".to_owned(),
                json!({ "connection": "c-bare", "database": "shop", "collection": "orders", "saved": saved_ref(&query) }),
            );
            let outcome = plan(&context_on("saved-query.move", "c-bare", app_state()), &answers).unwrap();
            assert_match(question_of(&outcome), &json!({ "title": "Queries folder of Bare" }));
        }
    }

    mod the_pin_of_a_saved_query {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::testing::{app_args, app_state, context_on, in_folder, on, paid, with_pins};
        use serde_json::json;

        #[test]
        fn follows_a_query_moved_from_the_folder_to_my_queries() {
            let folder = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let context =
                context_on("saved-query.move", "c-local", with_pins(app_state(), std::slice::from_ref(&folder)));
            let moved = plan(&context, &on(&folder, vec![folder.clone()], &json!({}))).unwrap();
            assert_match(&app_args(&moved, "saved-query.set-pin")["to"], &json!({ "place": "me", "name": "Paid" }));
        }
    }
}
