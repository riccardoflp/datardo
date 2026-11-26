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
