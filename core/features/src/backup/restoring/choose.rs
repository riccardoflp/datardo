//! Ported from `src/features/backup/restoring/choose.ts`
//! The questions of **Restore from backup…** (`backup.restore`): the backup, archive or folder, or on a collection a
//! `.bson` file or an archive; the databases of the backup and the names they are restored under; the collections of
//! each; whether existing collections are added to or dropped. Each answer has its own key.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use super::guards::{OfferedDatabases, offered_databases, refused_database};
use crate::backup::text::{counted, restore_text as text, size_text};
use crate::backup::types::{BackupCollection, BackupDatabase, text_of, texts_of};
use crate::transfer::ask::choose_path::{
    ChosenPath, PathDialog, PathFilter, PathMode, chosen_path, dialog_args, nothing, path_parse, path_request,
};
use datardo_shared::feature::{
    Answers, Context, Decided, Outcome, ReadFeature, ReadStart, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What a restore reads: an archive, a folder of `.bson` files, or one `.bson` file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum BackupKind {
    Archive,
    Folder,
    Bson,
}

/// The backup chosen, and its databases.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChosenBackup {
    /// What it is.
    pub kind: BackupKind,
    /// Its path.
    pub path: String,
    /// Its databases.
    pub databases: Vec<BackupDatabase>,
}

/// A collection of the backup and the name it is restored under.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RestoredCollection {
    /// The collection of the backup.
    pub from: BackupCollection,
    /// The name it is restored under.
    pub name: String,
}

/// A database of the backup, the database it is restored into, and its collections.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RestoredDatabase {
    /// The database of the backup.
    pub source: BackupDatabase,
    /// The database it is restored into.
    pub database: String,
    /// Its collections.
    pub collections: Vec<RestoredCollection>,
}

/// The title of a step of the questions, from the step's name.
pub type Title<'a> = &'a dyn Fn(&str) -> String;

/// What `/^(.*?)\.bson(\.gz)?$/iu` finds in a name: what comes before `.bson`, and `.gz` as written when it is there.
struct BsonFile<'a> {
    base: &'a str,
    gzip: &'a str,
}

/// Whether two characters are the same under the case folding of a regular expression with the flags `iu`.
fn same_folded(one: char, other: char) -> bool {
    let fold = |character: char| match character {
        'ſ' => 's',
        'K' => 'k',
        _ => character.to_lowercase().next().unwrap_or(character),
    };
    fold(one) == fold(other)
}

/// Whether a text ends with `ending` under the case folding of `iu`, and where that ending starts.
fn folded_suffix(text: &str, ending: &str) -> Option<usize> {
    let count = ending.chars().count();
    let (start, _) = text.char_indices().rev().nth(count.checked_sub(1)?)?;
    let tail = text.get(start..)?;
    (tail.chars().count() == count && tail.chars().zip(ending.chars()).all(|(one, other)| same_folded(one, other)))
        .then_some(start)
}

/// `/^(.*?)\.bson(\.gz)?$/iu`: the shortest name before an ending `.bson` or `.bson.gz`, in any case.
fn bson_file(name: &str) -> Option<BsonFile<'_>> {
    if name.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    if let Some(start) = folded_suffix(name, ".bson.gz") {
        let gzip_at = name.char_indices().rev().nth(2).map_or(start, |(at, _)| at);
        return Some(BsonFile { base: name.get(..start)?, gzip: name.get(gzip_at..)? });
    }
    folded_suffix(name, ".bson").and_then(|start| Some(BsonFile { base: name.get(..start)?, gzip: "" }))
}

fn choice(value: &str, label: &str, description: Option<String>) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description, color: None, element: None }
}

fn pick_one(title: String, key: &str, choices: Vec<Choice>) -> Outcome {
    ask(Question {
        title: title.clone(),
        text: None,
        button: text::CHOOSE.to_owned(),
        fields: vec![Field::PickOne(PickOne { key: key.to_owned(), label: title, choices, default: None })],
        element: None,
        about: None,
        key: None,
    })
}

fn pick_many(title: String, key: &str, choices: Vec<Choice>, not_offered: &[String]) -> Outcome {
    let all = choices.iter().map(|choice| choice.value.clone()).collect();
    ask(Question {
        title: title.clone(),
        text: (!not_offered.is_empty()).then(|| text::not_offered(not_offered)),
        button: text::CHOOSE.to_owned(),
        fields: vec![Field::PickMany(PickMany { key: key.to_owned(), label: title, choices, default: Some(all) })],
        element: None,
        about: None,
        key: None,
    })
}

/// The folder of a path and its last name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SplitPath {
    /// The folder, empty when there is none.
    pub folder: String,
    /// The last name.
    pub name: String,
}

/// The folder of a path and its last name.
#[must_use]
pub fn split_path(path: &str) -> SplitPath {
    match path.rfind(['/', '\\']) {
        Some(at) => SplitPath {
            folder: path.get(..at).unwrap_or_default().to_owned(),
            name: path.get(at + 1..).unwrap_or_default().to_owned(),
        },
        None => SplitPath { folder: String::new(), name: path.to_owned() },
    }
}

/// A `.bson` or `.bson.gz` file as the one collection of one database; its metadata file is the one next to it.
fn bson_backup(path: &str, database: &str, collection: &str) -> ChosenBackup {
    let SplitPath { folder, name } = split_path(path);
    let (base, gzip) = bson_file(&name).map_or((name.as_str(), ""), |found| (found.base, found.gzip));
    let metadata = format!("{base}.metadata.json{gzip}");
    let only = BackupCollection {
        name: collection.to_owned(),
        bson: Some(name.clone()),
        metadata: Some(metadata),
        meta: None,
        size: 0.0,
    };
    ChosenBackup {
        kind: BackupKind::Bson,
        path: path.to_owned(),
        databases: vec![BackupDatabase { name: database.to_owned(), folder: Some(folder), collections: vec![only] }],
    }
}

/// What the read of a backup's list gave: its databases, or why it could not be read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct BackupListing {
    /// Its databases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<BackupDatabase>>,
    /// Why it could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The read of the dialog of a restore's archive, file or folder.
pub const PATH_READ_ID: &str = "backup.restore:path";

fn path_dialog_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(path_request("backup.choose-path", args))
}

/// `backup.restore:path`: the system's dialog, which answers the path, or null when it was closed.
pub const PATH_DIALOG: ReadFeature =
    ReadFeature { id: "backup.restore:path", request: path_dialog_request, parse: path_parse, after: None };

/// The backup: its kind, its path, then its list of databases and collections, read. `Err` holds the outcome that comes
/// first: a question, a read, or a plan that does nothing once a dialog was closed.
///
/// # Errors
/// A listing in the answers that is not what the reads of the listing give.
pub fn choose_backup(context: &Context, answers: &Answers, title: Title<'_>) -> Decided<Result<ChosenBackup, Outcome>> {
    let target = &context.target;
    let on_collection = matches!(target, Target::Collection { .. });
    let kind = if on_collection { Some("archive") } else { answers.get("kind").and_then(Json::as_str) };
    let kind = match kind {
        Some("archive") => BackupKind::Archive,
        Some("folder") => BackupKind::Folder,
        _ => {
            use text::kinds::{archive, folder};
            let choices = vec![
                choice("archive", archive::LABEL, Some(archive::DESCRIPTION.to_owned())),
                choice("folder", folder::LABEL, Some(folder::DESCRIPTION.to_owned())),
            ];
            return Ok(Err(pick_one(title(text::BACKUP_STEP), "kind", choices)));
        }
    };
    let path = match chosen_path(answers.get("path")) {
        ChosenPath::NotShown => {
            let step = title(if on_collection {
                text::BSON_STEP
            } else if kind == BackupKind::Archive {
                text::ARCHIVE_STEP
            } else {
                text::FOLDER_STEP
            });
            let filter = if on_collection {
                PathFilter {
                    name: text::BSON_FILTER.to_owned(),
                    extensions: ["bson", "gz", "agz", "archive"].map(str::to_owned).to_vec(),
                }
            } else {
                PathFilter {
                    name: text::ARCHIVE_FILTER.to_owned(),
                    extensions: ["agz", "archive", "gz"].map(str::to_owned).to_vec(),
                }
            };
            let dialog = if kind == BackupKind::Folder && !on_collection {
                PathDialog {
                    mode: PathMode::Folder,
                    title: step,
                    button: text::RESTORE.to_owned(),
                    name: None,
                    filters: None,
                }
            } else {
                PathDialog {
                    mode: PathMode::Open,
                    title: step,
                    button: text::RESTORE.to_owned(),
                    name: None,
                    filters: Some(vec![
                        filter,
                        PathFilter { name: text::ALL_FILES.to_owned(), extensions: vec!["*".to_owned()] },
                    ]),
                }
            };
            return Ok(Err(need_read("path", PATH_READ_ID, dialog_args(&dialog))));
        }
        ChosenPath::Closed => return Ok(Err(run(nothing(&title(text::BACKUP_STEP), text::CANNOT_UNDO)))),
        ChosenPath::Path(path) => path,
    };
    if let Target::Collection { database, collection, .. } = target
        && bson_file(&path).is_some()
    {
        return Ok(Ok(bson_backup(&path, database, collection)));
    }
    let Some(listing) = answers.get("listing") else {
        let read = if kind == BackupKind::Archive { "backup.restore:archive" } else { "backup.restore:folder" };
        return Ok(Err(need_read("listing", read, json!({ "path": path }))));
    };
    let listing: BackupListing = serde_json::from_value(listing.clone())?;
    Ok(Ok(ChosenBackup { kind, path, databases: listing.databases.unwrap_or_default() }))
}

/// A database of the backup chosen, and the database it is restored into.
#[derive(Clone, PartialEq, Debug)]
struct Chosen {
    source: BackupDatabase,
    database: String,
}

/// On a connection: the databases that can be restored under their names, all checked, the others said under the list
/// (`admin`, `local`, `config`, an invalid name); then the name of the one chosen when it is alone, its own proposed only
/// when it can be the target.
fn on_connection(
    context: &Context,
    backup: &ChosenBackup,
    answers: &Answers,
    title: Title<'_>,
) -> Result<Vec<Chosen>, Outcome> {
    let several = backup.databases.len() > 1;
    let OfferedDatabases { offered, not_offered } = offered_databases(&backup.databases);
    if several && offered.is_empty() {
        return Err(refuse(
            "backup.restore/system-databases",
            text::nothing_under_its_names(&split_path(&backup.path).name, &not_offered),
        ));
    }
    let listed = if several { &offered } else { &backup.databases };
    let names: Vec<String> = listed.iter().map(|each| each.name.clone()).collect();
    let picked = if several && offered.len() > 1 { texts_of(answers.get("databases")) } else { Some(names) };
    let Some(picked) = picked else {
        #[allow(clippy::cast_precision_loss)]
        let choices = offered
            .iter()
            .map(|each| {
                choice(&each.name, &each.name, Some(counted(each.collections.len() as f64, "collection", None)))
            })
            .collect();
        return Err(pick_many(title(text::DATABASES_STEP), "databases", choices, &not_offered));
    };
    let chosen: Vec<&BackupDatabase> = listed.iter().filter(|each| picked.contains(&each.name)).collect();
    let [only] = chosen.as_slice() else {
        return Ok(chosen
            .into_iter()
            .map(|source| Chosen { source: source.clone(), database: source.name.clone() })
            .collect());
    };
    let typed = text_of(answers.get("database-name")).map(|typed| js_trim(&typed).to_owned()).unwrap_or_default();
    if typed.is_empty() {
        return Err(database_question(context, only, title));
    }
    Ok(vec![Chosen { source: (*only).clone(), database: typed }])
}

/// **database**: the name to restore the one database chosen under, its own by default unless it cannot be the target.
fn database_question(context: &Context, only: &BackupDatabase, title: Title<'_>) -> Outcome {
    let connection = context.target.connection().and_then(|id| saved_connection(&context.state.connections, id));
    let refused = refused_database(&only.name);
    let step = title(text::DATABASE_STEP);
    let prompt = text::database_prompt(connection.map_or("", |connection| connection.saved.name.as_str()), &only.name);
    ask(Question {
        title: step.clone(),
        text: Some(format!("{prompt}{}", refused.map(text::own_name_not_proposed).unwrap_or_default())),
        button: text::CHOOSE.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "database-name".to_owned(),
            label: step,
            default: Some(if refused.is_none() { only.name.clone() } else { String::new() }),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::NotEmpty { message: text::DATABASE_NEEDED.to_owned() }]),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The databases of a backup left out on a connection, with why: `admin (a system database)`; none elsewhere.
#[must_use]
pub fn databases_left_out(context: &Context, backup: &ChosenBackup) -> Vec<String> {
    if matches!(context.target, Target::Connection { .. }) && backup.databases.len() > 1 {
        offered_databases(&backup.databases).not_offered
    } else {
        Vec::new()
    }
}

/// On a database: the database of the backup restored into it, asked when there are several.
fn on_database(
    database: &str,
    backup: &ChosenBackup,
    answers: &Answers,
    title: Title<'_>,
) -> Result<Vec<Chosen>, Outcome> {
    let picked = if backup.databases.len() > 1 {
        let answer = answers.get("backup-database").and_then(Json::as_str);
        backup.databases.iter().find(|each| Some(each.name.as_str()) == answer)
    } else {
        backup.databases.first()
    };
    let Some(picked) = picked else {
        let choices = backup.databases.iter().map(|each| choice(&each.name, &each.name, None)).collect();
        return Err(pick_one(title(text::DATABASE_OF_BACKUP_STEP), "backup-database", choices));
    };
    Ok(vec![Chosen { source: picked.clone(), database: database.to_owned() }])
}

/// On a collection: the collection of the archive restored into it, the same name first, unless there is only one.
fn on_collection(
    database: &str,
    collection: &str,
    backup: &ChosenBackup,
    answers: &Answers,
    title: Title<'_>,
) -> Result<Vec<RestoredDatabase>, Outcome> {
    let all: Vec<(&BackupDatabase, &BackupCollection, String)> = backup
        .databases
        .iter()
        .flat_map(|source| {
            source.collections.iter().map(move |from| (source, from, format!("{}.{}", source.name, from.name)))
        })
        .collect();
    let picked = if all.len() == 1 {
        all.first()
    } else {
        let answer = answers.get("archive-collection").and_then(Json::as_str);
        all.iter().find(|(_, _, key)| Some(key.as_str()) == answer)
    };
    let Some((source, from, _)) = picked else {
        let same = all.iter().filter(|(_, from, _)| from.name == collection);
        let others = all.iter().filter(|(_, from, _)| from.name != collection);
        let choices = same.chain(others).map(|(_, _, key)| choice(key, key, None)).collect();
        return Err(pick_one(title(text::COLLECTION_OF_ARCHIVE_STEP), "archive-collection", choices));
    };
    Ok(vec![RestoredDatabase {
        source: (*source).clone(),
        database: database.to_owned(),
        collections: vec![RestoredCollection { from: (*from).clone(), name: collection.to_owned() }],
    }])
}

/// The collections of each database with several, all checked, each with the size of its file.
fn collections_of(chosen: Vec<Chosen>, answers: &Answers, title: Title<'_>) -> Result<Vec<RestoredDatabase>, Outcome> {
    let mut restored = Vec::new();
    for each in chosen {
        let key = format!("collections-of-{}", each.source.name);
        let picked = if each.source.collections.len() > 1 {
            texts_of(answers.get(&key))
        } else {
            Some(each.source.collections.iter().map(|collection| collection.name.clone()).collect())
        };
        let Some(picked) = picked else {
            let choices = each
                .source
                .collections
                .iter()
                .map(|collection| {
                    let description =
                        if collection.bson.is_none() && collection.size == 0.0 && collection.meta.is_none() {
                            text::METADATA_ONLY.to_owned()
                        } else {
                            size_text(collection.size)
                        };
                    choice(&collection.name, &collection.name, Some(description))
                })
                .collect();
            return Err(pick_many(title(&text::collections_step(&each.source.name)), &key, choices, &[]));
        };
        let collections = each
            .source
            .collections
            .iter()
            .filter(|collection| picked.contains(&collection.name))
            .map(|from| RestoredCollection { from: from.clone(), name: from.name.clone() })
            .collect();
        restored.push(RestoredDatabase { source: each.source, database: each.database, collections });
    }
    Ok(restored)
}

/// What is restored where: the databases, their names, their collections. `Err` holds the question or the refusal
/// that comes first.
pub fn choose_restored(
    context: &Context,
    backup: &ChosenBackup,
    answers: &Answers,
    title: Title<'_>,
) -> Result<Vec<RestoredDatabase>, Outcome> {
    let chosen = match &context.target {
        Target::Collection { database, collection, .. } => {
            return on_collection(database, collection, backup, answers, title);
        }
        Target::Database { database, .. } => on_database(database, backup, answers, title)?,
        _ => on_connection(context, backup, answers, title)?,
    };
    collections_of(chosen, answers, title)
}

/// How a restore treats a collection that exists: its documents added to, or dropped first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RestoreMode {
    /// **Add documents**.
    Add,
    /// **Drop and restore**.
    Drop,
}

/// Whether existing collections are added to or dropped first: asked when one of them exists. `Err` holds the question.
pub fn choose_mode(answers: &Answers, any_exists: bool, title: Title<'_>) -> Result<RestoreMode, Outcome> {
    if !any_exists {
        return Ok(RestoreMode::Add);
    }
    match answers.get("mode").and_then(Json::as_str) {
        Some("add") => Ok(RestoreMode::Add),
        Some("drop") => Ok(RestoreMode::Drop),
        _ => {
            use text::modes::{add, drop};
            let choices = vec![
                choice("add", add::LABEL, Some(add::DESCRIPTION.to_owned())),
                choice("drop", drop::LABEL, Some(drop::DESCRIPTION.to_owned())),
            ];
            Err(pick_one(title(text::EXISTING_STEP), "mode", choices))
        }
    }
}
