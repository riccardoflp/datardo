//! Ported from `src/features/backup/create.ts`
//! Feature: backup.create
//!
//! Backs up the chosen databases of a connection, the chosen collections of a database, or one collection or view, to
//! an archive or a folder that `mongorestore` and **Restore from backup…** read back. The plan writes files only: the
//! main process carries out each `write` with the writer it names, reading the documents as stored, in batches of
//! 1,000, and deleting what it wrote when the backup fails or is cancelled. A scheduled task writes the same files with
//! the same writer, without asking (`task.run`).
//!
//! The name the dialog proposes is in local time, which the TypeScript read from its process: here the zone is given
//! as `task.run` is given it, under `zone` in the answers or in the arguments ([`zone_of`]), UTC when none is.

use super::creating::message::{backup_what, notification_action};
use super::folder_layout::{backup_collections, collection_metadata, unique_path, write};
use super::text::create_text as text;
use super::types::{
    BackupChoice, BackupDetails, BackupFormat, DatabaseCollections, JsonDocument, SYSTEM_DATABASES, is_json_document,
    namespace_of, texts_of,
};
use crate::task::file_names::{PatternValues, expand_pattern, safe_file_name};
use crate::task::local_time::{LocalZone, zone_of};
use crate::task::run::path_in;
use crate::task::types::nothing_to_do;
use crate::transfer::ask::choose_path::{
    ChosenPath, PathDialog, PathFilter, PathMode, chosen_path, dialog_args, path_parse, path_request,
};
use crate::tree::list_databases::list_databases_args;
use crate::tree::types::{args_of as fields_of, failure_of, is_object, number_of, text_arg};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, ReadFeature,
    ReadRequest, ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::{JsNumber, Record};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// What the archive's writer is given of a collection to back up: its metadata and its estimated documents.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct WrittenCollection {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Its type.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its metadata.
    pub metadata: Json,
    /// Its estimated documents.
    #[serde(serialize_with = "serialize_js_number")]
    pub total: f64,
}

/// What to back up, as chosen, with the server's version for the archive's header.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriterPlan {
    /// The server's version.
    pub server_version: String,
    /// The collections.
    pub collections: Vec<WrittenCollection>,
}

/// What `backup.create`'s writer of an archive is given (`FileStep.content`), also by `task.run` without `plan`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BackupWriterArgs {
    /// The connection.
    pub connection: ConnectionId,
    /// The database, `null` for the whole connection.
    pub database: Option<String>,
    /// The collection, `null` for a whole database.
    pub collection: Option<String>,
    /// The format.
    pub format: BackupFormat,
    /// What to back up, as chosen: without it the writer backs up everything of the source, as a task does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<WriterPlan>,
}

/// The name the dialog proposes: `<what>_<YYYY-MM-DD_HH-MM-SS>`, in local time, `Local_shop_2026-10-08_16-45-12`.
#[must_use]
pub fn proposed_name(what: &str, now: f64, zone: &LocalZone) -> String {
    let values = PatternValues {
        name: String::new(),
        connection: String::new(),
        database: String::new(),
        collection: String::new(),
    };
    let stamp = expand_pattern("{date}_{time}", now, &values, zone);
    format!("{}_{stamp}", safe_file_name(what))
}

/// What a backup keeps of a choice, and the time series collections it leaves out.
#[derive(Clone, PartialEq, Debug)]
pub struct TimeSeriesLeftOut {
    /// The choice without them.
    pub kept: BackupChoice,
    /// The time series collections, as `<database>.<collection>`.
    pub left: Vec<String>,
}

/// The time series collections a backup leaves out, as `<database>.<collection>`, and the choice without them.
#[must_use]
pub fn leave_out_time_series(choice: &BackupChoice) -> TimeSeriesLeftOut {
    let left = choice
        .iter()
        .flat_map(|each| {
            each.collections
                .iter()
                .filter(|info| info.type_ == "timeseries")
                .map(|info| format!("{}.{}", each.database, info.name))
        })
        .collect();
    let kept = choice
        .iter()
        .map(|each| DatabaseCollections {
            database: each.database.clone(),
            collections: each.collections.iter().filter(|info| info.type_ != "timeseries").cloned().collect(),
        })
        .collect();
    TimeSeriesLeftOut { kept, left }
}

fn choice(value: &str, label: &str, description: Option<&str>) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
        color: None,
        element: None,
    }
}

fn pick_many(title: String, key: &str, choices: Vec<Choice>) -> Outcome {
    let default = choices.iter().map(|choice| choice.value.clone()).collect();
    ask(Question {
        title: title.clone(),
        text: None,
        button: text::CHOOSE.to_owned(),
        fields: vec![Field::PickMany(PickMany { key: key.to_owned(), label: title, choices, default: Some(default) })],
        element: None,
        about: None,
        key: None,
    })
}

/// The databases of a connection target: asked when there is more than one.
#[allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]
fn chosen_databases(
    context: &Context,
    connection: &ConnectionId,
    what: &str,
    answers: &Answers,
) -> Result<Vec<String>, Outcome> {
    let Some(listed) = answers.get("listed-databases") else {
        return Err(need_read(
            "listed-databases",
            "tree.list-databases",
            list_databases_args(&context.state, connection),
        ));
    };
    let names: Vec<String> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|each| each.get("name").and_then(Json::as_str))
        .filter(|name| !SYSTEM_DATABASES.contains(name))
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        return Err(refuse("backup.create/no-databases", text::no_databases(what)));
    }
    if names.len() == 1 {
        return Ok(names);
    }
    let Some(picked) = texts_of(answers.get("databases")) else {
        let title = text::title(what, text::DATABASES_STEP);
        return Err(pick_many(title, "databases", names.iter().map(|name| choice(name, name, None)).collect()));
    };
    Ok(names.into_iter().filter(|name| picked.contains(name)).collect())
}

fn type_description(type_: &str) -> Option<&'static str> {
    match type_ {
        "view" => Some(text::VIEW),
        "timeseries" => Some(text::TIMESERIES),
        _ => None,
    }
}

/// The collections of the databases to back up, and the server's version for the archive's header.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupList {
    /// The server's version, empty when `buildInfo` did not give one.
    pub server_version: String,
    /// The databases, with their collections.
    pub databases: Vec<DatabaseCollections>,
}

fn is_backup_list(value: Option<&Json>) -> bool {
    value.is_some_and(|value| {
        is_object(value)
            && value.get("databases").is_some_and(Json::is_array)
            && value.get("serverVersion").is_some_and(Json::is_string)
    })
}

/// The list read, as the answers hold it.
fn backup_list(value: Option<&Json>) -> Decided<BackupList> {
    Ok(serde_json::from_value(value.cloned().unwrap_or(Json::Null))?)
}

/// What to back up: the databases, then their collections, the collections of a database asked when several.
fn backup_choice(context: &Context, what: &str, answers: &Answers) -> Decided<Result<BackupChoice, Outcome>> {
    let (connection, databases) = match &context.target {
        Target::Connection { connection } => match chosen_databases(context, connection, what, answers) {
            Ok(databases) => (connection, databases),
            Err(outcome) => return Ok(Err(outcome)),
        },
        Target::Database { connection, database } | Target::Collection { connection, database, .. } => {
            (connection, vec![database.clone()])
        }
        _ => return Ok(Err(nothing_to_do(text::plan_title(what), text::CANNOT_UNDO))),
    };
    if !is_backup_list(answers.get("listed")) {
        return Ok(Err(need_read(
            "listed",
            "backup.create:read",
            json!({ "connection": connection, "databases": databases }),
        )));
    }
    let list = backup_list(answers.get("listed"))?;
    let found: Vec<DatabaseCollections> =
        list.databases.into_iter().filter(|each| databases.contains(&each.database)).collect();
    if let Target::Collection { collection, .. } = &context.target {
        return Ok(Ok(found
            .into_iter()
            .map(|each| DatabaseCollections {
                database: each.database,
                collections: each.collections.into_iter().filter(|info| &info.name == collection).collect(),
            })
            .collect()));
    }
    if let (Target::Database { .. }, Some(only)) = (&context.target, found.first())
        && only.collections.len() > 1
    {
        let Some(picked) = texts_of(answers.get("collections")) else {
            let choices = only
                .collections
                .iter()
                .map(|info| choice(&info.name, &info.name, type_description(&info.type_)))
                .collect();
            return Ok(Err(pick_many(text::title(what, text::COLLECTIONS_STEP), "collections", choices)));
        };
        return Ok(Ok(vec![DatabaseCollections {
            database: only.database.clone(),
            collections: only.collections.iter().filter(|info| picked.contains(&info.name)).cloned().collect(),
        }]));
    }
    Ok(Ok(found))
}

/// The read of the save dialog of an archive and of the folder dialog of a folder backup.
pub const PATH_READ_ID: &str = "backup.create:path";

fn path_dialog_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(path_request("backup.choose-path", args))
}

/// `backup.create:path`: the system's dialog, which answers the path, or null when it was closed.
pub const PATH_DIALOG: ReadFeature =
    ReadFeature { id: "backup.create:path", request: path_dialog_request, parse: path_parse, after: None };

/// Where a backup is written, as far as it is known.
enum Destination {
    /// A question or a read first.
    Asked(Outcome),
    /// A dialog was closed.
    Closed,
    /// The format and the path chosen.
    Chosen(BackupFormat, String),
}

/// The format, then the file of an archive or the folder a new folder is made in.
fn destination(what: &str, now: f64, zone: &LocalZone, answers: &Answers) -> Destination {
    let format = match answers.get("format").and_then(Json::as_str) {
        Some("archive") => BackupFormat::Archive,
        Some("gzip") => BackupFormat::Gzip,
        Some("plain") => BackupFormat::Plain,
        _ => {
            use text::formats::{archive, gzip, plain};
            let choices = vec![
                choice("archive", archive::LABEL, Some(archive::DESCRIPTION)),
                choice("gzip", gzip::LABEL, Some(gzip::DESCRIPTION)),
                choice("plain", plain::LABEL, Some(plain::DESCRIPTION)),
            ];
            let title = text::title(what, text::FORMAT_STEP);
            return Destination::Asked(ask(Question {
                title: title.clone(),
                text: None,
                button: text::CHOOSE.to_owned(),
                fields: vec![Field::PickOne(PickOne {
                    key: "format".to_owned(),
                    label: title,
                    choices,
                    default: None,
                })],
                element: None,
                about: None,
                key: None,
            }));
        }
    };
    let archive = format == BackupFormat::Archive;
    let key = if archive { "file" } else { "folder" };
    match chosen_path(answers.get(key)) {
        ChosenPath::NotShown => {
            let title = text::title(what, if archive { text::ARCHIVE_STEP } else { text::FOLDER_STEP });
            let dialog = if archive {
                PathDialog {
                    mode: PathMode::Save,
                    title,
                    button: text::BACK_UP.to_owned(),
                    name: Some(format!("{}.agz", proposed_name(what, now, zone))),
                    filters: Some(vec![PathFilter {
                        name: text::ARCHIVE_FILTER.to_owned(),
                        extensions: vec!["agz".to_owned()],
                    }]),
                }
            } else {
                PathDialog {
                    mode: PathMode::Folder,
                    title,
                    button: text::BACK_UP_HERE.to_owned(),
                    name: None,
                    filters: None,
                }
            };
            Destination::Asked(need_read(key, PATH_READ_ID, dialog_args(&dialog)))
        }
        ChosenPath::Closed => Destination::Closed,
        ChosenPath::Path(path) => Destination::Chosen(format, path),
    }
}

/// What the archive's writer is given of what was read: the server's version and the details of the collections.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WriterRead<'a> {
    /// The server's version.
    pub server_version: &'a str,
    /// The indexes and the estimated documents of each collection.
    pub details: &'a BackupDetails,
}

/// The arguments of the archive's writer: what was chosen, with the metadata and the totals of each collection.
#[must_use]
pub fn archive_args(
    connection: &ConnectionId,
    target: &Target,
    choice: &BackupChoice,
    read: &WriterRead<'_>,
) -> BackupWriterArgs {
    let (database, collection) = match target {
        Target::Database { database, .. } => (Some(database.clone()), None),
        Target::Collection { database, collection, .. } => (Some(database.clone()), Some(collection.clone())),
        _ => (None, None),
    };
    let collections = choice
        .iter()
        .flat_map(|each| {
            each.collections.iter().map(|info| {
                let namespace = namespace_of(&each.database, &info.name);
                let indexes = read.details.indexes.get(&namespace).map(Vec::as_slice).unwrap_or_default();
                WrittenCollection {
                    database: each.database.clone(),
                    collection: info.name.clone(),
                    type_: info.type_.clone(),
                    metadata: Json::Object(collection_metadata(info, indexes)),
                    total: read.details.counts.get(&namespace).map_or(0.0, |count| count.0),
                }
            })
        })
        .collect();
    BackupWriterArgs {
        connection: connection.clone(),
        database,
        collection,
        format: BackupFormat::Archive,
        plan: Some(WriterPlan { server_version: read.server_version.to_owned(), collections }),
    }
}

fn backup_plan(what: &str, steps: Vec<Step>) -> Plan {
    Plan {
        title: text::plan_title(what),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

fn is_details(value: Option<&Json>) -> bool {
    value.is_some_and(|value| {
        is_object(value) && value.get("indexes").is_some_and(is_object) && value.get("counts").is_some_and(is_object)
    })
}

/// The plan once everything is known: the archive written at once, or the new folder and its files.
fn plan_of(context: &Context, what: &str, choice: &BackupChoice, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = context.target.connection() else {
        return Ok(nothing_to_do(text::plan_title(what), text::CANNOT_UNDO));
    };
    let (format, path) = match destination(what, context.now, &zone_of(answers), answers) {
        Destination::Closed => return Ok(run(backup_plan(what, Vec::new()))),
        Destination::Asked(outcome) => return Ok(outcome),
        Destination::Chosen(format, path) => (format, path),
    };
    if !is_details(answers.get("details")) {
        let collections: Vec<Json> = choice
            .iter()
            .flat_map(|each| {
                each.collections
                    .iter()
                    .map(|info| json!({ "database": each.database, "collection": info.name, "type": info.type_ }))
            })
            .collect();
        return Ok(need_read(
            "details",
            "backup.create:details",
            json!({ "connection": connection, "collections": collections }),
        ));
    }
    let details: BackupDetails = serde_json::from_value(answers.get("details").cloned().unwrap_or(Json::Null))?;
    let list = backup_list(answers.get("listed"))?;
    let read = WriterRead { server_version: &list.server_version, details: &details };
    let args = BackupWriterArgs { format, ..archive_args(connection, &context.target, choice, &read) };
    if format == BackupFormat::Archive {
        return Ok(run(backup_plan(what, vec![Step::File(write(&path, "backup.create", to_json(&args)))])));
    }
    let Some(taken) = texts_of(answers.get("taken")) else {
        return Ok(need_read("taken", "backup.create:names", json!({ "folder": path })));
    };
    // The new folder and its files are written by one writer, so that Cancel and a failure delete the whole folder; the
    // files it writes are those of `backup.folder-layout`.
    let taken: HashSet<String> = taken.into_iter().collect();
    let name = unique_path(&proposed_name(what, context.now, &zone_of(answers)), &taken, "");
    let root = path_in(&path, &name, context.platform);
    let step = write(&root, "backup.create", to_json(&args));
    Ok(run(backup_plan(
        what,
        vec![Step::File(datardo_shared::feature::FileStep { text: format!("write folder {root}"), ..step })],
    )))
}

/// Feature: backup.create — on a connection, a database, a collection or a view: the databases and the collections
/// when there are several, the format, the file or the folder; then the plan, which writes files only.
///
/// # Errors
/// Answers that are not what the reads of the feature gave.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let target = &context.target;
    let connection = target.connection().and_then(|id| saved_connection(&context.state.connections, id));
    let what = backup_what(target, connection.map_or("", |connection| connection.saved.name.as_str()));
    let Some(connection) = connection else {
        return Ok(nothing_to_do(text::plan_title(&what), text::CANNOT_UNDO));
    };
    if let Some(shown) = notification_action(answers) {
        return Ok(run(Plan { after: shown.after, ..backup_plan(&what, shown.steps) }));
    }
    let live = context.state.connections.live.get(connection.saved.id.as_str());
    if live.map(|live| live.state) != Some(ConnectionStateName::Connected) {
        let reason = live.and_then(|live| live.reason.as_deref()).unwrap_or(text::NOT_CONNECTED_ERROR);
        return Ok(refuse("backup.create/not-connected", text::not_connected(&connection.saved.name, reason)));
    }
    let choice = match backup_choice(context, &what, answers)? {
        Ok(choice) => choice,
        Err(outcome) => return Ok(outcome),
    };
    let TimeSeriesLeftOut { kept, left } = leave_out_time_series(&choice);
    if !kept.iter().any(|each| !each.collections.is_empty()) {
        return Ok(if left.is_empty() {
            refuse("backup.create/empty", text::empty(&what))
        } else {
            refuse("backup.create/unsupported", text::ONLY_TIME_SERIES)
        });
    }
    let kept: BackupChoice = kept.into_iter().filter(|each| !each.collections.is_empty()).collect();
    let outcome = plan_of(context, &what, &kept, answers)?;
    match outcome {
        Outcome::Run { mut plan } if !left.is_empty() => {
            let warning = text::left_out(&left);
            plan.after.push(After::Notify {
                level: Level::Warning,
                text: datardo_shared::text_units::js_trim(&warning).to_owned(),
                actions: None,
                details: None,
                element: None,
            });
            Ok(Outcome::Run { plan })
        }
        outcome => Ok(outcome),
    }
}

/// Feature: backup.create, as the runner starts it.
pub const CREATE: OperationFeature = OperationFeature { id: "backup.create", plan };

/// How long a read of the backup may take, in milliseconds (R9.2; Datardo's choice).
pub const READ_TIME_LIMIT_MS: u64 = 30_000;

/// The most collections a database lists, and the most indexes a collection does (R9.2; Datardo's choice).
pub const MOST_LISTED: u64 = 10_000;

/// A failed reply as the message of a backup that failed before writing.
fn checked(reply: &Json) -> Decided<&Json> {
    match failure_of(reply) {
        Some(failure) => Err(Failure::new(text::failed_before(&failure))),
        None => Ok(reply),
    }
}

/// A request of these reads on a database, or on a collection of it.
fn mongo_request(database: &str, method: &str, on: Option<&str>) -> MongoRequest {
    let (collection, arguments) = match on {
        None => (None, vec![json!({}), json!({ "authorizedCollections": true })]),
        Some(collection) => (Some(collection.to_owned()), Vec::new()),
    };
    MongoRequest {
        database: database.to_owned(),
        collection,
        method: method.to_owned(),
        arguments,
        limit: if method == "estimatedDocumentCount" || method == "runCommand" { None } else { Some(MOST_LISTED) },
        time_limit_ms: Some(READ_TIME_LIMIT_MS),
        session: None,
    }
}

fn build_info() -> MongoRequest {
    MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "buildInfo": { "$numberInt": "1" } })],
        limit: None,
        time_limit_ms: Some(READ_TIME_LIMIT_MS),
        session: None,
    }
}

/// The texts of a list of the arguments, `[]` when it is not one.
fn texts_in(args: &Json, name: &str) -> Vec<String> {
    texts_of(fields_of(args).and_then(|fields| fields.get(name))).unwrap_or_default()
}

fn engine_requests(connection: &ConnectionId, requests: Vec<MongoRequest>) -> ReadRequest {
    ReadRequest::Engine {
        requests: requests
            .into_iter()
            .map(|request| ConnectionRequest {
                connection: connection.clone(),
                request: EngineRequest::Mongodb(request),
            })
            .collect(),
        failed_requests: None,
    }
}

/// `backup.create:read` — the request: `buildInfo`, then `listCollections` of each database of `args.databases`.
#[must_use]
pub fn list_request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    let mut requests = vec![build_info()];
    requests
        .extend(texts_in(args, "databases").iter().map(|database| mongo_request(database, "listCollections", None)));
    engine_requests(&connection, requests)
}

/// `backup.create:read` — the server's version and the collections of each database.
///
/// # Errors
/// `Backup failed: <error>` when a list was refused.
pub fn list_parse(replies: &[Reply], args: &Json) -> Decided<BackupList> {
    let reply = |index: usize| replies.get(index).map_or(Json::Null, Reply::to_json);
    let info = reply(0);
    let version = if is_object(&info) && failure_of(&info).is_none() { info.get("version") } else { None };
    let databases = texts_in(args, "databases")
        .into_iter()
        .enumerate()
        .map(|(index, database)| {
            let listed = reply(index + 1);
            Ok(DatabaseCollections { database, collections: backup_collections(checked(&listed)?)? })
        })
        .collect::<Decided<_>>()?;
    Ok(BackupList { server_version: version.and_then(Json::as_str).unwrap_or_default().to_owned(), databases })
}

fn list_start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(list_request(context, args)))
}

fn list_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    list_parse(replies, args).map(|list| to_json(&list))
}

/// `backup.create:read`: `buildInfo`, then `listCollections` of each database of `args.databases`.
pub const LIST_READ: ReadFeature =
    ReadFeature { id: "backup.create:read", request: list_start, parse: list_parse_json, after: None };

/// A collection whose indexes and documents are read.
struct Listed {
    database: String,
    collection: String,
}

fn listed_of(args: &Json) -> Vec<Listed> {
    fields_of(args)
        .and_then(|fields| fields.get("collections"))
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|each| text_arg(each, "type", "") != "view")
        .map(|each| Listed { database: text_arg(each, "database", ""), collection: text_arg(each, "collection", "") })
        .collect()
}

/// `backup.create:details` — the request: `listIndexes` and `estimatedDocumentCount` of each collection that is not a
/// view.
#[must_use]
pub fn details_request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    let requests = listed_of(args)
        .iter()
        .flat_map(|each| {
            [
                mongo_request(&each.database, "listIndexes", Some(&each.collection)),
                mongo_request(&each.database, "estimatedDocumentCount", Some(&each.collection)),
            ]
        })
        .collect();
    engine_requests(&connection, requests)
}

/// `backup.create:details` — the indexes and the estimated documents of each collection.
///
/// # Errors
/// `Backup failed: <error>` when the indexes of a collection were refused.
pub fn details_parse(replies: &[Reply], args: &Json) -> Decided<BackupDetails> {
    let reply = |index: usize| replies.get(index).map_or(Json::Null, Reply::to_json);
    let mut indexes = Record::new();
    let mut counts = Record::new();
    for (index, each) in listed_of(args).into_iter().enumerate() {
        let listed = reply(index * 2);
        let specs: Vec<JsonDocument> = checked(&listed)?
            .as_array()
            .into_iter()
            .flatten()
            .filter(|spec| is_json_document(Some(spec)))
            .filter_map(|spec| spec.as_object().cloned())
            .collect();
        let key = namespace_of(&each.database, &each.collection);
        indexes.insert(key.clone(), specs);
        counts.insert(key, JsNumber(number_of(&reply(index * 2 + 1)).unwrap_or(0.0)));
    }
    Ok(BackupDetails { indexes, counts })
}

fn details_start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(details_request(context, args)))
}

fn details_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    details_parse(replies, args).map(|details| to_json(&details))
}

/// `backup.create:details`: `listIndexes` and `estimatedDocumentCount` of each collection that is not a view.
pub const DETAILS_READ: ReadFeature =
    ReadFeature { id: "backup.create:details", request: details_start, parse: details_parse_json, after: None };

fn names_start(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App {
        action: "backup.list-names".to_owned(),
        args: json!({ "folder": text_arg(args, "folder", "") }),
    }))
}

#[allow(clippy::unnecessary_wraps)]
fn names_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let names = texts_of(replies.first().map(Reply::to_json).as_ref()).unwrap_or_default();
    Ok(to_json(&names))
}

/// `backup.create:names`: the names of what the chosen folder holds, so that a new backup folder replaces nothing.
pub const NAMES_READ: ReadFeature =
    ReadFeature { id: "backup.create:names", request: names_start, parse: names_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::backup::creating::message::{BackupEnded, MessageArgs, backup_message};
    use crate::backup::folder_layout::{CollectionFileNames, collection_file_names};
    use crate::backup::testing::{context_on, default_state, local, next, plan_of, production, state_with};
    use crate::backup::text::BackupTotals;
    use crate::connection::testing::{answers, assert_json, assert_match};

    fn shop_orders() -> Target {
        Target::Collection { connection: local().saved.id, database: "shop".into(), collection: "orders".into() }
    }

    fn shop() -> Target {
        Target::Database { connection: local().saved.id, database: "shop".into() }
    }

    fn on_local() -> Target {
        Target::Connection { connection: local().saved.id }
    }

    fn listed() -> Json {
        json!({
            "serverVersion": "8.2.0",
            "databases": [{
                "database": "shop",
                "collections": [
                    { "name": "events", "type": "timeseries" },
                    { "name": "orders", "type": "collection", "options": { "capped": true, "size": { "$numberInt": "4096" } } },
                    { "name": "recent", "type": "view", "options": { "viewOn": "orders", "pipeline": [] } },
                ],
            }],
        })
    }

    fn details() -> Json {
        json!({
            "indexes": { "shop.orders": [{ "v": { "$numberInt": "2" }, "key": { "_id": { "$numberInt": "1" } }, "name": "_id_" }] },
            "counts": { "shop.orders": 3 },
        })
    }

    fn on(target: Target) -> Context {
        context_on(target, "backup.create", default_state())
    }

    fn planned(target: Target, given: Json) -> Decided<Outcome> {
        plan(&on(target), &answers(given))
    }

    fn outcome(target: Target, given: Json) -> Outcome {
        planned(target, given).unwrap()
    }

    fn first_field(outcome: &Outcome) -> Json {
        match outcome {
            Outcome::Ask { question } => to_json(&question.fields.first()),
            other => panic!("Expected a question, got {other:?}"),
        }
    }

    fn read_need(outcome: &Outcome) -> Json {
        match outcome {
            Outcome::Read { need } => to_json(need),
            other => panic!("Expected a read, got {other:?}"),
        }
    }

    fn replies(values: Vec<Json>) -> Vec<Reply> {
        values.into_iter().map(Reply::Mongo).collect()
    }

    mod backup_create {
        use super::*;

        #[test]
        fn offers_the_databases_of_a_connection_but_admin_local_and_config_all_checked() {
            let asked = outcome(
                on_local(),
                json!({ "listed-databases": [{ "name": "admin" }, { "name": "shop" }, { "name": "logs" }] }),
            );
            assert_match(
                &first_field(&asked),
                &json!({
                    "kind": "pick-many",
                    "key": "databases",
                    "choices": [{ "value": "shop", "label": "shop" }, { "value": "logs", "label": "logs" }],
                    "default": ["shop", "logs"],
                }),
            );
        }

        #[test]
        fn does_not_ask_which_of_one_database_nor_of_a_database_with_one_collection() {
            let one = outcome(on_local(), json!({ "listed-databases": [{ "name": "admin" }, { "name": "shop" }] }));
            assert_json(
                &one,
                &json!({
                    "kind": "read",
                    "need": { "key": "listed", "read": "backup.create:read", "args": { "connection": "c-local", "databases": ["shop"] } },
                }),
            );
            let single = json!({
                "serverVersion": "8.2.0",
                "databases": [{ "database": "shop", "collections": [{ "name": "orders", "type": "collection" }] }],
            });
            assert_eq!(next(&outcome(shop(), json!({ "listed": single }))), "format");
        }

        #[test]
        fn asks_which_collections_of_a_database_with_several_views_and_time_series_said() {
            let asked = outcome(shop(), json!({ "listed": listed() }));
            assert_match(
                &first_field(&asked),
                &json!({
                    "key": "collections",
                    "choices": [
                        { "value": "events", "label": "events", "description": "time series" },
                        { "value": "orders", "label": "orders" },
                        { "value": "recent", "label": "recent", "description": "view" },
                    ],
                }),
            );
            // `orders` has no description: the key is left out, not null.
            assert_eq!(first_field(&asked)["choices"][1].get("description"), None);
        }

        #[test]
        fn proposes_what_date_time_agz_in_local_time() {
            let when = LocalZone::UTC.time(2026, 9, 8, 16, 45, 12).unwrap();
            assert_eq!(
                format!("{}.agz", proposed_name("Local shop", when, &LocalZone::UTC)),
                "Local_shop_2026-10-08_16-45-12.agz"
            );
            let context = on(shop_orders());
            let asked = plan(&context, &answers(json!({ "listed": listed(), "format": "archive" }))).unwrap();
            assert_match(
                &read_need(&asked),
                &json!({
                    "key": "file",
                    "read": "backup.create:path",
                    "args": {
                        "mode": "save",
                        "title": "Back up shop.orders: archive",
                        "button": "Back up",
                        "name": format!("{}.agz", proposed_name("shop.orders", context.now, &LocalZone::UTC)),
                        "filters": [{ "name": "mongodump archive (gzip)", "extensions": ["agz"] }],
                    },
                }),
            );
            let folder = plan(&context, &answers(json!({ "listed": listed(), "format": "gzip" }))).unwrap();
            assert_match(
                &read_need(&folder),
                &json!({ "key": "folder", "args": { "mode": "folder", "title": "Back up shop.orders: folder", "button": "Back up here" } }),
            );
            let closed = plan(&context, &answers(json!({ "listed": listed(), "format": "archive", "file": null })));
            assert!(plan_of(closed).steps.is_empty());
        }

        #[test]
        fn writes_an_archive_with_one_step_and_the_writer_backup_create_the_metadata_of_each_collection_given() {
            let written = planned(
                shop(),
                json!({
                    "listed": listed(),
                    "collections": ["orders", "recent"],
                    "format": "archive",
                    "file": "D:\\b\\shop.agz",
                    "details": details(),
                }),
            );
            let plan = plan_of(written);
            assert_eq!(plan.steps.len(), 1);
            assert_match(&plan.steps, &json!([{ "kind": "file", "action": "write", "path": "D:\\b\\shop.agz" }]));
            assert_match(
                &to_json(&plan.steps)[0]["content"],
                &json!({
                    "writer": "backup.create",
                    "args": {
                        "connection": "c-local",
                        "database": "shop",
                        "collection": null,
                        "format": "archive",
                        "plan": {
                            "serverVersion": "8.2.0",
                            "collections": [
                                { "database": "shop", "collection": "orders", "type": "collection", "total": 3 },
                                { "database": "shop", "collection": "recent", "type": "view", "total": 0 },
                            ],
                        },
                    },
                }),
            );
            assert_match(&plan, &json!({ "danger": { "kind": "none" }, "publishes": false }));
        }

        #[test]
        fn writes_a_compressed_folder_what_date_time_shop_orders_bson_gz_an_uncompressed_one_orders_bson() {
            let given =
                json!({ "listed": listed(), "format": "gzip", "folder": "D:\\b", "details": details(), "taken": [] });
            let steps = plan_of(planned(shop_orders(), given.clone())).steps;
            let root = format!("D:\\b\\{}", proposed_name("shop.orders", on(shop_orders()).now, &LocalZone::UTC));
            assert_eq!(steps.iter().map(Step::text).collect::<Vec<_>>(), [format!("write folder {root}")]);
            assert_match(
                &steps[0],
                &json!({ "path": root, "content": { "writer": "backup.create", "args": { "format": "gzip" } } }),
            );
            assert_eq!(
                collection_file_names("orders", BackupFormat::Gzip),
                CollectionFileNames { metadata: "orders.metadata.json.gz".into(), documents: "orders.bson.gz".into() }
            );
            let mut plain = given;
            plain["format"] = json!("plain");
            let steps = plan_of(planned(shop_orders(), plain)).steps;
            assert_match(&steps[0], &json!({ "content": { "args": { "format": "plain" } } }));
            assert_eq!(
                collection_file_names("orders", BackupFormat::Plain),
                CollectionFileNames { metadata: "orders.metadata.json".into(), documents: "orders.bson".into() }
            );
        }

        #[test]
        fn never_replaces_a_folder_2_when_the_name_is_taken() {
            let name = proposed_name("shop.orders", on(shop_orders()).now, &LocalZone::UTC);
            let given = json!({ "listed": listed(), "format": "plain", "folder": "D:\\b", "details": details(), "taken": [name] });
            let steps = plan_of(planned(shop_orders(), given)).steps;
            assert_eq!(steps.first().map(Step::text), Some(format!("write folder D:\\b\\{name}_2").as_str()));
        }

        #[test]
        fn gives_a_view_only_its_metadata_file_in_a_folder() {
            let given = json!({
                "listed": listed(), "collections": ["recent"], "format": "plain", "folder": "D:\\b", "details": details(), "taken": [],
            });
            let steps = plan_of(planned(shop(), given)).steps;
            assert_match(
                &steps[0],
                &json!({ "content": { "args": { "plan": { "collections": [{ "collection": "recent", "type": "view", "total": 0 }] } } } }),
            );
        }

        #[test]
        fn offers_copy_mongorestore_command_and_reveal_folder_which_copy_the_command_and_reveal_the_folder() {
            let args = MessageArgs { connection: local().saved.id, format: BackupFormat::Gzip };
            let ended = BackupEnded::Done {
                totals: BackupTotals { collections: 1.0, documents: 3.0, bytes: 2048.0 },
                path: "D:\\b\\shop_1".into(),
                milliseconds: 1200.0,
            };
            let message = to_json(&backup_message("shop", &args, &ended));
            assert_eq!(
                message["text"],
                "Backed up shop (1 collection, 3 documents, 2.0 KB) to D:\\b\\shop_1 in 1.2 s."
            );
            let labels: Vec<&Json> =
                message["actions"].as_array().into_iter().flatten().map(|action| &action["label"]).collect();
            assert_eq!(labels, [&json!("Copy mongorestore command"), &json!("Reveal folder")]);
            let copy = message["actions"][0]["args"].clone();
            let reveal = message["actions"][1]["args"].clone();
            let copied = plan_of(planned(on_local(), json!({ "args": copy })));
            assert_json(
                &copied.after,
                &json!([{ "kind": "copy", "text": "mongorestore --gzip --dir \"D:\\b\\shop_1\"" }]),
            );
            let revealed = plan_of(planned(on_local(), json!({ "args": reveal })));
            assert_match(
                &revealed.steps,
                &json!([{ "kind": "app", "action": "transfer.reveal-path", "args": { "path": "D:\\b\\shop_1" } }]),
            );
            let archive = MessageArgs { connection: local().saved.id, format: BackupFormat::Archive };
            assert_eq!(
                to_json(&backup_message("shop", &archive, &BackupEnded::Cancelled))["text"],
                "Backup of shop cancelled: the incomplete backup was deleted."
            );
        }

        #[test]
        fn leaves_out_a_time_series_collection_with_a_warning_naming_it() {
            let given = json!({
                "listed": listed(), "collections": ["events", "orders"], "format": "archive", "file": "D:\\b\\s.agz", "details": details(),
            });
            assert_json(
                &plan_of(planned(shop(), given)).after,
                &json!([{
                    "kind": "notify",
                    "level": "warning",
                    "text": "Time series collections aren't supported and were left out (use mongodump): shop.events.",
                }]),
            );
            let only = outcome(shop(), json!({ "listed": listed(), "collections": ["events"] }));
            assert_eq!(next(&only), "refuse:backup.create/unsupported");
        }

        #[test]
        fn refuses_a_connection_that_is_not_connected_with_its_error() {
            let context = context_on(on_local(), "backup.create", state_with(&[local()], &["c-local"]));
            assert_json(
                &plan(&context, &answers(json!({}))).unwrap(),
                &json!({ "kind": "refuse", "code": "backup.create/not-connected", "message": "Could not connect to Local: not connected" }),
            );
        }

        #[test]
        fn works_on_a_read_only_connection_it_writes_files_only() {
            let target = Target::Collection {
                connection: production().saved.id,
                database: "shop".into(),
                collection: "orders".into(),
            };
            let given =
                json!({ "listed": listed(), "format": "archive", "file": "D:\\b\\o.agz", "details": details() });
            let steps = plan_of(planned(target, given)).steps;
            assert!(steps.iter().all(|step| matches!(step, Step::File(_))));
        }

        #[test]
        fn reads_buildinfo_and_the_collections_of_each_database_then_the_indexes_and_counts() {
            let args = json!({ "connection": "c-local", "databases": ["shop"] });
            let request = list_request(&on(shop()), &args);
            let ReadRequest::Engine { requests, .. } = &request else { panic!("an engine read") };
            let sent: Vec<Json> = requests.iter().map(|each| to_json(&each.request)).collect();
            assert_match(
                &sent,
                &json!([{ "database": "admin", "method": "runCommand" }, { "database": "shop", "method": "listCollections" }]),
            );
            let parsed = list_parse(
                &replies(vec![
                    json!({ "version": "8.2.0" }),
                    json!([
                        {
                            "name": "orders",
                            "type": "collection",
                            "info": { "uuid": { "$binary": { "base64": "AAECAwQFBgcICQoLDA0ODw==", "subType": "04" } } },
                        },
                        { "name": "system.views" },
                    ]),
                ]),
                &args,
            )
            .unwrap();
            assert_json(
                &parsed,
                &json!({
                    "serverVersion": "8.2.0",
                    "databases": [{
                        "database": "shop",
                        "collections": [{ "name": "orders", "type": "collection", "uuid": "000102030405060708090a0b0c0d0e0f" }],
                    }],
                }),
            );
            let args = json!({
                "connection": "c-local",
                "collections": [{ "database": "shop", "collection": "orders", "type": "collection" }],
            });
            let parsed =
                details_parse(&replies(vec![json!([{ "name": "_id_" }]), json!({ "$numberLong": "3" })]), &args)
                    .unwrap();
            assert_json(
                &parsed,
                &json!({ "indexes": { "shop.orders": [{ "name": "_id_" }] }, "counts": { "shop.orders": 3 } }),
            );
        }

        #[test]
        fn says_why_a_backup_fails_before_writing() {
            let args = json!({ "connection": "c-local", "databases": ["shop"] });
            let failed = list_parse(
                &replies(vec![json!({ "version": "8.2.0" }), json!({ "kind": "error", "message": "not authorized" })]),
                &args,
            );
            assert!(failed.unwrap_err().message.starts_with("Backup failed: "));
        }
    }
}
