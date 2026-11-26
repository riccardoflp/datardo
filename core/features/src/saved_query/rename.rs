//! Ported from `src/features/saved-query/rename.ts`
//! Feature: saved-query.rename
//!
//! Gives a saved query another name: **Rename…** in its **…** menu, started with `{ connection, database, collection,
//! saved }` (`saved_ref_of`). A query for me is renamed in Datardo's data; a query in the folder keeps its folder, its
//! description, its `connection` and its query, and its file takes the file name of the new name, `-2`, `-3`… when
//! another file has it. The same name does nothing.

use super::file_format::query_file_text;
use super::file_path::renamed_file_path;
use super::list::CollectionQueries;
use super::recent::{list_answer, read_list};
use super::text;
use super::types::{
    CollectionScope, FolderSavedQuery, MySavedQuery, SavedQuery, file_step, find_saved, full_path, mine_step,
    namespace_of, nothing_to_do, pin_steps, saved_ref_of, scope_of,
};
use datardo_shared::feature::{
    Answers, Context, Decided, FileAction, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Field, Question, TextField, TextRule};

/// The question of the new name, starting with the name it has; a name another query of the same place has is refused.
#[must_use]
pub fn rename_question(query: &SavedQuery, list: &CollectionQueries) -> Question {
    let others: Vec<String> = list
        .saved
        .iter()
        .filter(|each| each.place() == query.place() && !std::ptr::eq(*each, query))
        .map(|each| each.name().to_owned())
        .collect();
    let (label, taken) = match query {
        SavedQuery::Folder(query) => (text::rename::new_name_of_file(&query.file), text::rename::TAKEN_FOLDER),
        SavedQuery::Me(_) => (text::rename::NEW_NAME.to_owned(), text::rename::TAKEN_MINE),
    };
    Question {
        title: text::rename::TITLE.to_owned(),
        text: None,
        button: text::rename::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label,
            default: Some(query.name().to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![
                TextRule::NotEmpty { message: text::rename::ENTER_NAME.to_owned() },
                TextRule::NotOneOf { values: others, message: taken.to_owned() },
            ]),
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn plain_plan(steps: Vec<Step>) -> Outcome {
    run(Plan {
        title: text::rename::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::rename::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

fn rename_mine(
    context: &Context,
    scope: &CollectionScope,
    list: &CollectionQueries,
    saved: &SavedQuery,
    query: &MySavedQuery,
    name: &str,
) -> Outcome {
    let renamed = MySavedQuery { name: name.to_owned(), ..query.clone() };
    let queries: Vec<MySavedQuery> = list
        .saved
        .iter()
        .filter_map(|each| match each {
            SavedQuery::Me(_) if std::ptr::eq(each, saved) => Some(renamed.clone()),
            SavedQuery::Me(mine) => Some(mine.clone()),
            SavedQuery::Folder(_) => None,
        })
        .collect();
    let namespace = namespace_of(&scope.database, &scope.collection);
    let mut steps =
        vec![Step::App(mine_step(scope, &queries, text::rename::for_me_step(&query.name, &namespace, name)))];
    steps.extend(pin_steps(context, scope, saved, Some(&SavedQuery::Me(renamed))).into_iter().map(Step::App));
    plain_plan(steps)
}

fn rename_file(
    context: &Context,
    scope: &CollectionScope,
    list: &CollectionQueries,
    saved: &SavedQuery,
    query: &FolderSavedQuery,
    name: &str,
) -> Outcome {
    let Some(folder) = &scope.queries_folder else {
        return nothing_to_do(text::rename::TITLE, text::rename::CANNOT_UNDO);
    };
    let file = renamed_file_path(&query.file, name, &list.files);
    let mut content = query.content();
    content.name = name.to_owned();
    let mut more = JsonObject::new();
    more.insert("text".to_owned(), Json::from(query_file_text(&content)));
    more.insert("failure".to_owned(), Json::from(text::rename::COULD_NOT_RENAME));
    let write = Step::File(file_step(
        FileAction::Write,
        folder,
        &file,
        context.platform,
        text::steps::write(&full_path(folder, &file, context.platform)),
        more,
    ));
    let renamed = SavedQuery::Folder(FolderSavedQuery { name: name.to_owned(), file: file.clone(), ..query.clone() });
    let pins = pin_steps(context, scope, saved, Some(&renamed)).into_iter().map(Step::App);
    if file == query.file {
        return plain_plan(std::iter::once(write).chain(pins).collect());
    }
    let new_name = file.rfind('/').map_or(file.as_str(), |slash| &file[slash + 1..]);
    let mut more = JsonObject::new();
    more.insert("to".to_owned(), Json::from(file.as_str()));
    more.insert("failure".to_owned(), Json::from(text::rename::COULD_NOT_RENAME));
    let rename_step = Step::File(file_step(
        FileAction::Rename,
        folder,
        &query.file,
        context.platform,
        text::steps::rename(&full_path(folder, &query.file, context.platform), new_name),
        more,
    ));
    plain_plan([rename_step, write].into_iter().chain(pins).collect())
}

/// Feature: saved-query.rename — asks the new name, then renames the query for me, or the file and its `name`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (Some(scope), Some(reference)) = (scope_of(context, answers), saved_ref_of(answers)) else {
        return Ok(nothing_to_do(text::rename::TITLE, text::rename::CANNOT_UNDO));
    };
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let Some(saved) = find_saved(&list.saved, &reference) else {
        return Ok(nothing_to_do(text::rename::TITLE, text::rename::CANNOT_UNDO));
    };
    let name = match answers.get("name").and_then(Json::as_str).map(js_trim) {
        Some(name) if !name.is_empty() => name,
        _ => return Ok(ask(rename_question(saved, &list))),
    };
    if name == saved.name() {
        return Ok(nothing_to_do(text::rename::TITLE, text::rename::CANNOT_UNDO));
    }
    Ok(match saved {
        SavedQuery::Me(query) => rename_mine(context, &scope, &list, saved, query, name),
        SavedQuery::Folder(query) => rename_file(context, &scope, &list, saved, query, name),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.rename", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_rename {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::saved_query::testing::{
            REPO_FOLDER, app_args, context_on_local, file_steps, find, in_folder, mine, names_of_mine, on,
            paid as harness_paid, plan_of, question_of, step_texts, written_text,
        };
        use crate::saved_query::types::QueryText;
        use serde_json::json;

        fn paid() -> QueryText {
            find("{ status: \"paid\" }", "{ at: -1 }", "{ total: 1 }")
        }

        fn planned(answers: &Answers) -> Outcome {
            plan(&context_on_local("saved-query.rename"), answers).unwrap()
        }

        fn written_json(outcome: &Outcome, index: usize) -> Json {
            serde_json::from_str(&written_text(file_steps(outcome).get(index).copied())).unwrap()
        }

        fn first_field(question: &datardo_shared::question::Question) -> Json {
            question.fields.first().map(datardo_shared::json::to_json).unwrap_or(Json::Null)
        }

        #[test]
        fn asks_the_new_name_starting_with_the_name_it_has_and_renames_paid_for_me_to_paid_this_month_with_the_same_filter()
         {
            let query = SavedQuery::Me(mine("Paid", paid()));
            let saved = vec![query.clone(), SavedQuery::Me(mine("Other", harness_paid()))];
            let question = planned(&on(&query, saved.clone(), &json!({})));
            assert_match(
                question_of(&question),
                &json!({ "title": "Rename saved query", "fields": [{ "label": "New name", "default": "Paid" }] }),
            );
            let outcome = planned(&on(&query, saved, &json!({ "name": "Paid this month" })));
            assert_eq!(step_texts(&outcome), ["rename the query \"Paid\" of shop.orders to \"Paid this month\""]);
            assert_eq!(names_of_mine(&outcome), ["Paid this month", "Other"]);
            assert_match(
                &app_args(&outcome, "saved-query.set-mine")["queries"][0]["query"],
                &json!({ "filter": "{ status: \"paid\" }" }),
            );
        }

        #[test]
        fn renames_shop_orders_paid_json_to_paid_this_month_json_whose_name_is_paid_this_month() {
            let query = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let question = planned(&on(&query, vec![query.clone()], &json!({})));
            assert_match(
                &first_field(question_of(&question)),
                &json!({ "label": "New name (the file shop/orders/paid.json is renamed too)" }),
            );
            let outcome = planned(&on(&query, vec![query.clone()], &json!({ "name": "Paid this month" })));
            assert_eq!(
                step_texts(&outcome),
                [
                    format!("rename {REPO_FOLDER}\\shop\\orders\\paid.json to paid-this-month.json"),
                    format!("write {REPO_FOLDER}\\shop\\orders\\paid-this-month.json"),
                ]
            );
            assert_match(
                &file_steps(&outcome)[0],
                &json!({
                    "action": "rename",
                    "content": { "args": { "file": "shop/orders/paid.json", "to": "shop/orders/paid-this-month.json" } },
                }),
            );
            assert_match(&written_json(&outcome, 1), &json!({ "name": "Paid this month" }));
        }

        #[test]
        fn keeps_the_file_paid_json_when_paid_is_renamed_paid_in_the_folder_and_changes_only_its_name() {
            let query = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let outcome = planned(&on(&query, vec![query.clone()], &json!({ "name": "PAID!" })));
            assert_eq!(step_texts(&outcome), [format!("write {REPO_FOLDER}\\shop\\orders\\paid.json")]);
            assert_match(&written_json(&outcome, 0), &json!({ "name": "PAID!", "filter": "{ status: \"paid\" }" }));
        }

        #[test]
        fn refuses_the_name_of_another_saved_query_of_the_same_place_one_in_the_folder_may_have_the_name_of_one_for_me()
        {
            let query = SavedQuery::Me(mine("Paid", harness_paid()));
            let saved = vec![
                query.clone(),
                SavedQuery::Me(mine("Other", harness_paid())),
                SavedQuery::Folder(in_folder("Shared", "s.json", harness_paid())),
            ];
            let question = planned(&on(&query, saved, &json!({})));
            assert_match(
                &first_field(question_of(&question)),
                &json!({
                    "rules": [
                        { "kind": "not-empty", "message": "Enter a name" },
                        { "kind": "not-one-of", "values": ["Other"], "message": "Another saved query of yours has this name" },
                    ],
                }),
            );
            let file = SavedQuery::Folder(in_folder("Shared", "s.json", harness_paid()));
            let saved = vec![
                SavedQuery::Me(mine("Paid", harness_paid())),
                file.clone(),
                SavedQuery::Folder(in_folder("B", "b.json", harness_paid())),
            ];
            let in_the_folder = planned(&on(&file, saved, &json!({})));
            assert_match(
                &first_field(question_of(&in_the_folder)),
                &json!({
                    "rules": [{}, { "values": ["B"], "message": "Another saved query in the folder has this name" }],
                }),
            );
        }

        #[test]
        fn keeps_the_connection_and_the_description_of_a_file_after_a_rename() {
            let query = SavedQuery::Folder(FolderSavedQuery {
                connection: Some("Production".to_owned()),
                description: Some("Mine".to_owned()),
                ..in_folder("Paid", "paid.json", paid())
            });
            let outcome = planned(&on(&query, vec![query.clone()], &json!({ "name": "Paid this month" })));
            assert_match(
                &written_json(&outcome, 1),
                &json!({ "name": "Paid this month", "connection": "Production", "description": "Mine" }),
            );
        }

        #[test]
        fn does_nothing_when_the_same_name_is_confirmed() {
            let query = SavedQuery::Me(mine("Paid", harness_paid()));
            let outcome = planned(&on(&query, vec![query.clone()], &json!({ "name": " Paid " })));
            assert_json(&plan_of(&outcome).steps, &json!([]));
        }

        #[test]
        fn numbers_the_file_when_the_new_name_is_taken_by_another_file() {
            let query = SavedQuery::Folder(in_folder("Paid", "paid.json", harness_paid()));
            let other = SavedQuery::Folder(FolderSavedQuery {
                connection: Some("Production".to_owned()),
                ..in_folder("Top", "top.json", find("{}", "", ""))
            });
            let outcome = planned(&on(&query, vec![query.clone(), other], &json!({ "name": "Top" })));
            assert_eq!(
                file_steps(&outcome).get(1).map(|step| step.path.clone()),
                Some(format!("{REPO_FOLDER}\\shop\\orders\\top-2.json"))
            );
        }
    }

    mod the_pin_of_a_saved_query {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::testing::{app_args, app_state, context_on, in_folder, mine, on, paid, with_pins};
        use crate::saved_query::types::pin_of_saved;
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn follows_a_query_renamed_in_the_folder_and_for_me() {
            let folder = in_folder("Paid", "paid.json", paid());
            let me = SavedQuery::Me(mine("Mine", paid()));
            let state = with_pins(app_state(), &[SavedQuery::Folder(folder.clone()), me.clone()]);
            let context = context_on("saved-query.rename", "c-local", state);
            let pinned = SavedQuery::Folder(folder.clone());
            let renamed = plan(&context, &on(&pinned, vec![pinned.clone()], &json!({ "name": "Paid now" }))).unwrap();
            let moved = SavedQuery::Folder(FolderSavedQuery {
                name: "Paid now".to_owned(),
                file: "shop/orders/paid-now.json".to_owned(),
                ..folder
            });
            assert_eq!(
                app_args(&renamed, "saved-query.set-pin"),
                json!({
                    "connection": "c-local",
                    "from": to_json(&pin_of_saved(&pinned)),
                    "to": to_json(&pin_of_saved(&moved)),
                })
            );
            let renamed_mine = plan(&context, &on(&me, vec![me.clone()], &json!({ "name": "Ours" }))).unwrap();
            assert_match(
                &app_args(&renamed_mine, "saved-query.set-pin")["to"],
                &json!({ "place": "me", "name": "Ours" }),
            );
        }
    }
}
