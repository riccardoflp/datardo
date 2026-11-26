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
