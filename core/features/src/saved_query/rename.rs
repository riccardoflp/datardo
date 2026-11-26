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
