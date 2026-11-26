//! Ported from `src/features/saved-query/save.ts`
//! Feature: saved-query.save
//!
//! Keeps the query or the pipeline of the tab, or a recent one, under a name: *for me*, in Datardo's data for this
//! connection, or *in the folder*, as a file of the connection's queries folder in Mongoster's format. What is saved is
//! what is typed, run or not: `args.query` (`read_query_text`), or the pipeline editor as the pipeline editor sends it
//! (`args.pipeline`), every stage included. `args.place` (`folder` for **Save query in the folder…**) says where
//! without asking.
//!
//! The answers, in order: `list` (`saved-query.list`), `name`, `place`, then for a connection with no queries folder
//! `folder` (`saved-query.choose-folder`) and `chosen`, the files already in the folder chosen.

use super::choose_folder::{FolderAsker, chosen_folder, chosen_notice, folder_need, folder_step};
use super::file_format::query_file_text;
use super::file_path::query_file_path;
use super::list::{CollectionQueries, CollectionWhere, matches_collection};
use super::read_folder::FolderQueries;
use super::recent::{list_answer, read_list, same_query};
use super::text;
use super::types::{
    CollectionScope, FindText, FolderSavedQuery, MySavedQuery, PipelineText, QueryFile, QueryText, SavedQuery,
    SavedQueryPlace, arguments_of, file_step, full_path, is_empty_find, kept_query, mine_in, mine_step, namespace_of,
    nothing_to_do, read_query_text, scope_of,
};
use crate::aggregate::edit_as_text::stages_of_editor;
use crate::aggregate::types::{makers_of, read_editor};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, FileAction, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step,
    Undo, ask, need_read, refuse, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use serde_json::json;

/// The key under which the place chosen last is remembered until Datardo quits.
pub const LAST_PLACE_KEY: &str = "saved-query.save";

/// A query about to be saved: its name, its description when it keeps one, and the query.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Saving {
    /// Its name.
    pub name: String,
    /// Its description.
    pub description: Option<String>,
    /// The query.
    pub query: QueryText,
}

/// The query of the tab, or (`Err`) the refusal that says there is nothing to save.
///
/// # Errors
/// The refusal, as an outcome: the text of the pipeline is not one, or there is nothing typed.
#[allow(clippy::result_large_err)]
pub fn query_to_save(context: &Context, answers: &Answers) -> Result<QueryText, Outcome> {
    let args = arguments_of(answers);
    let editor = read_editor(args.get("pipeline"));
    let mut query = read_query_text(args.get("query"));
    if let (None, Some(editor)) = (&query, &editor) {
        match stages_of_editor(editor, &mut makers_of(context)) {
            Ok(read) => query = Some(QueryText::Pipeline(PipelineText { stages: read.stages })),
            Err(message) => return Err(refuse("saved-query.save/invalid-text", message)),
        }
    }
    let kept = kept_query(&query.unwrap_or_else(|| QueryText::Find(FindText::new("", "", ""))));
    match &kept {
        QueryText::Find(find) if is_empty_find(find) => Err(refuse("saved-query.save/empty", text::save::EMPTY_FIND)),
        QueryText::Pipeline(pipeline) if pipeline.stages.is_empty() => {
            Err(refuse("saved-query.save/empty", text::save::EMPTY_PIPELINE))
        }
        _ => Ok(kept),
    }
}

fn place_of(value: Option<&Json>) -> Option<SavedQueryPlace> {
    match value.and_then(Json::as_str) {
        Some("me") => Some(SavedQueryPlace::Me),
        Some("folder") => Some(SavedQueryPlace::Folder),
        _ => None,
    }
}

fn place_arg(answers: &Answers) -> Option<SavedQueryPlace> {
    place_of(arguments_of(answers).get("place"))
}

fn name_question(
    scope: &CollectionScope,
    list: &CollectionQueries,
    query: &QueryText,
    place: Option<SavedQueryPlace>,
) -> Question {
    let equal = list.saved.iter().find(|each| same_query(each.query(), query));
    Question {
        title: if place == Some(SavedQueryPlace::Folder) { text::save::TITLE_IN_FOLDER } else { text::save::TITLE }
            .to_owned(),
        text: None,
        button: text::save::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text::save::name(&scope.collection),
            default: equal.map(|each| each.name().to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::NotEmpty { message: text::save::ENTER_NAME.to_owned() }]),
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn choice(value: &str, label: &str, description: String) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: Some(description),
        color: None,
        element: None,
    }
}

/// The question of where, with the place chosen last time first (the first time, **For me**).
#[must_use]
pub fn place_question(context: &Context, scope: &CollectionScope) -> Question {
    let last = if context.state.runner.remembered.get(LAST_PLACE_KEY) == Some(&Json::from("folder")) {
        "folder"
    } else {
        "me"
    };
    let place = scope.queries_folder.as_deref().unwrap_or("");
    let mut choices = vec![
        choice("me", text::save::FOR_ME, text::save::for_me_description(&scope.connection_name)),
        choice(
            "folder",
            text::save::IN_FOLDER,
            if place.is_empty() {
                text::save::IN_CHOSEN_FOLDER.to_owned()
            } else {
                text::save::in_folder_description(place, &namespace_of(&scope.database, &scope.collection))
            },
        ),
    ];
    if last == "folder" {
        choices.reverse();
    }
    Question {
        title: text::save::TITLE.to_owned(),
        text: None,
        button: text::save::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "place".to_owned(),
            label: text::save::WHERE.to_owned(),
            choices,
            default: Some(last.to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    }
}

/// What a write to the folder needs once the folder is known: its steps, and the file of the same name it replaces.
#[derive(Clone, PartialEq, Debug)]
pub struct FolderWrite {
    /// The steps.
    pub steps: Vec<Step>,
    /// What follows.
    pub after: Vec<After>,
    /// The path of the file inside the queries folder.
    pub file: String,
    /// The file of this collection with this name and no `connection`, when its query is another.
    pub replaced: Option<FolderSavedQuery>,
}

/// Where a write to the folder goes: the collection, its queries, and the message of a write that fails.
#[derive(Clone, Copy, Debug)]
pub struct WriteWhere<'a> {
    /// The collection.
    pub scope: &'a CollectionScope,
    /// Its queries.
    pub list: &'a CollectionQueries,
    /// The message of a write that fails, when it is not *Could not save the query in the folder:*.
    pub failure: Option<&'a str>,
}

/// The saved queries of this collection and every file of a folder just chosen.
fn folder_files(scope: &CollectionScope, folder: &FolderQueries) -> (Vec<SavedQuery>, Vec<String>) {
    let place = CollectionWhere {
        connection_name: &scope.connection_name,
        database: &scope.database,
        collection: &scope.collection,
    };
    let saved =
        folder.queries.iter().filter(|each| matches_collection(each, place)).cloned().map(SavedQuery::Folder).collect();
    (saved, folder.files.clone())
}

/// The steps that write a query in the folder (`saved-query.save`, `saved-query.move`): the folder asked first when
/// the connection has none, and the file of the same name with no `connection` written again in place, its
/// description kept.
///
/// # Errors
/// What to ask or read first, when something is missing, or the plan with nothing to do, as an outcome.
#[allow(clippy::result_large_err)]
pub fn folder_write(
    context: &Context,
    answers: &Answers,
    place: WriteWhere<'_>,
    saving: &Saving,
) -> Result<FolderWrite, Outcome> {
    let scope = place.scope;
    let connection = context.state.connections.saved.iter().find(|each| each.saved.id == scope.connection);
    let chosen = if scope.queries_folder.is_none() { chosen_folder(answers) } else { None };
    if scope.queries_folder.is_none() {
        if let Some(need) = connection.and_then(|connection| folder_need(connection, answers, FolderAsker::Save)) {
            return Err(need);
        }
        if connection.is_none() || chosen.is_none() {
            // No connection, or the system's folder dialog closed without a folder: nothing is saved.
            return Err(nothing_to_do(text::save::TITLE, text::save::CANNOT_UNDO));
        }
    }
    if let Some(chosen) = &chosen
        && !answers.contains_key("chosen")
    {
        return Err(need_read(
            "chosen",
            "saved-query.read-folder",
            json!({ "connection": scope.connection.as_str(), "queriesFolder": chosen }),
        ));
    }
    let folder = scope.queries_folder.clone().or_else(|| chosen.clone()).unwrap_or_default();
    let (saved, files) = if chosen.is_none() {
        (place.list.saved.clone(), place.list.files.clone())
    } else {
        let read: FolderQueries =
            answers.get("chosen").and_then(|chosen| serde_json::from_value(chosen.clone()).ok()).unwrap_or_default();
        folder_files(scope, &read)
    };
    let same = saved.iter().find_map(|each| match each {
        SavedQuery::Folder(query) if query.connection.is_none() && query.name == saving.name => Some(query),
        _ => None,
    });
    let file = same.map_or_else(
        || query_file_path(&scope.database, &scope.collection, &saving.name, &files),
        |same| same.file.clone(),
    );
    let description = saving.description.clone().or_else(|| same.and_then(|same| same.description.clone()));
    let content = query_file_text(&QueryFile {
        name: saving.name.clone(),
        description,
        connection: None,
        database: scope.database.clone(),
        collection: scope.collection.clone(),
        query: saving.query.clone(),
    });
    let mut more = JsonObject::new();
    more.insert("text".to_owned(), Json::from(content));
    more.insert("failure".to_owned(), Json::from(place.failure.unwrap_or(text::save::COULD_NOT_SAVE)));
    let write = file_step(
        FileAction::Write,
        &folder,
        &file,
        context.platform,
        text::steps::write(&full_path(&folder, &file, context.platform)),
        more,
    );
    let mut steps = Vec::new();
    if let (Some(chosen), Some(connection)) = (&chosen, connection) {
        steps.push(Step::App(folder_step(connection, chosen)));
    }
    steps.push(Step::File(write));
    Ok(FolderWrite {
        steps,
        after: chosen.as_deref().map(chosen_notice).into_iter().collect(),
        file,
        replaced: same.filter(|same| !same_query(&same.query, &saving.query)).cloned(),
    })
}

fn remember(value: &str) -> After {
    After::Remember { key: LAST_PLACE_KEY.to_owned(), value: Json::from(value) }
}

fn in_folder(context: &Context, answers: &Answers, place: WriteWhere<'_>, saving: &Saving) -> Outcome {
    let write = match folder_write(context, answers, place, saving) {
        Ok(write) => write,
        Err(outcome) => return outcome,
    };
    let (title, danger) = match &write.replaced {
        None => (text::save::TITLE.to_owned(), NO_DANGER),
        Some(replaced) => (
            text::save::replace_question(&place.scope.collection, &saving.name),
            Danger::Confirm {
                text: text::save::replace_text(&replaced.file),
                button: text::save::REPLACE_BUTTON.to_owned(),
            },
        ),
    };
    let mut after = write.after;
    after.push(After::Notify {
        level: Level::Success,
        text: text::save::saved(&write.file),
        actions: None,
        details: None,
        element: None,
    });
    after.push(remember("folder"));
    run(Plan {
        title,
        steps: write.steps,
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: text::save::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

fn for_me(context: &Context, scope: &CollectionScope, list: &CollectionQueries, saving: &Saving) -> Outcome {
    let mine = mine_in(&list.saved);
    let before = mine.iter().find(|each| each.name == saving.name);
    let description = saving.description.clone().or_else(|| before.and_then(|before| before.description.clone()));
    let entry = MySavedQuery {
        name: saving.name.clone(),
        description,
        database: scope.database.clone(),
        collection: scope.collection.clone(),
        query: saving.query.clone(),
        at: context.now,
    };
    let queries: Vec<MySavedQuery> =
        std::iter::once(entry).chain(mine.iter().filter(|each| each.name != saving.name).cloned()).collect();
    let namespace = namespace_of(&scope.database, &scope.collection);
    run(Plan {
        title: text::save::TITLE.to_owned(),
        steps: vec![Step::App(mine_step(
            scope,
            &queries,
            text::save::for_me_step(&saving.name, &namespace, &scope.connection_name),
        ))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::save::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![remember("me")],
    })
}

fn answered_text(answers: &Answers, key: &str) -> Option<String> {
    let value = js_trim(answers.get(key)?.as_str()?);
    (!value.is_empty()).then(|| value.to_owned())
}

/// Feature: saved-query.save — asks the name and where, then saves for me or writes the file in the folder.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(scope) = scope_of(context, answers) else {
        return Ok(nothing_to_do(text::save::TITLE, text::save::CANNOT_UNDO));
    };
    let query = match query_to_save(context, answers) {
        Ok(query) => query,
        Err(outcome) => return Ok(outcome),
    };
    let Some(list) = list_answer(answers) else {
        return Ok(read_list(&scope));
    };
    let fixed = place_arg(answers);
    let Some(name) = answered_text(answers, "name") else {
        return Ok(ask(name_question(&scope, &list, &query, fixed)));
    };
    let Some(place) = fixed.or_else(|| place_of(answers.get("place"))) else {
        return Ok(ask(place_question(context, &scope)));
    };
    let saving = Saving { name, description: None, query };
    Ok(match place {
        SavedQueryPlace::Me => for_me(context, &scope, &list, &saving),
        SavedQueryPlace::Folder => {
            in_folder(context, answers, WriteWhere { scope: &scope, list: &list, failure: None }, &saving)
        }
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.save", plan };
