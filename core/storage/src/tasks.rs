//! `tasks/tasks.json`, the scheduled tasks, and `tasks/<id>.json`, the state of one task: the last scheduled time
//! handled, its last 20 runs and the outputs it wrote (data.md). Both at version 1.
//!
//! The shapes mirror those of the features' tasks (`src/features/task/types.ts`), which storage may not import (R1.3).
//! A field Datardo does not know is kept and written back, on each task and at the top of each file. A task this
//! version cannot read is kept as it is, written back and never run: a damaged task loses no other (RS4).
//!
//! Ported from `src/storage/tasks.ts`.

use crate::js;
use crate::store::{StoredFile, Unreadable, path_in};
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

/// Serializes an optional `f64` as [`js_number`] writes it.
#[allow(clippy::ref_option)]
fn serialize_optional_js_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    number.map(js_number).serialize(serializer)
}

fn serialize_js_numbers<S: Serializer>(numbers: &[f64], serializer: S) -> Result<S::Ok, S::Error> {
    numbers.iter().copied().map(js_number).collect::<Vec<_>>().serialize(serializer)
}

/// When a task runs, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum StoredSchedule {
    /// Every so many hours from a time.
    Hours {
        /// How many hours.
        #[serde(serialize_with = "serialize_js_number")]
        every: f64,
        /// `HH:MM`, in local time.
        time: String,
    },
    /// Every day at a time.
    Daily {
        /// `HH:MM`, in local time.
        time: String,
    },
    /// On some days of the week at a time.
    Weekly {
        /// The days, from 0, Sunday.
        #[serde(serialize_with = "serialize_js_numbers")]
        days: Vec<f64>,
        /// `HH:MM`, in local time.
        time: String,
    },
}

/// What a task does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StoredTaskKind {
    Backup,
    Export,
}

/// The format of a task's output.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StoredFormat {
    Archive,
    Gzip,
    Plain,
    Json,
    Jsonl,
    Csv,
}

/// What started a run.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StoredTrigger {
    Schedule,
    Manual,
    Missed,
}

/// How a run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StoredStatus {
    Done,
    Failed,
    Skipped,
    Cancelled,
    Missed,
}

/// A scheduled task, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct StoredTask {
    pub id: String,
    pub name: String,
    pub engine: EngineName,
    pub kind: StoredTaskKind,
    pub enabled: bool,
    pub connection: ConnectionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    pub format: StoredFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    pub folder: String,
    pub pattern: String,
    pub schedule: StoredSchedule,
    #[serde(serialize_with = "serialize_js_number")]
    pub keep: f64,
    pub run_missed: bool,
    pub notify_success: bool,
    /// In milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub since: f64,
}

/// One run of a task, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct StoredRun {
    #[serde(serialize_with = "serialize_js_number")]
    pub start: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub end: f64,
    pub trigger: StoredTrigger,
    pub status: StoredStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub documents: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub collections: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub deleted: Option<f64>,
}

/// An output of a task, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct StoredOutput {
    pub path: String,
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    pub folder: bool,
}

/// A run in progress, as stored, so that a run cut short by a quit is known at the next start.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct StoredRunning {
    #[serde(serialize_with = "serialize_js_number")]
    pub start: f64,
    pub trigger: StoredTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub slot: Option<f64>,
}

/// The state of a task, as stored. Its default is the state of a task that has never run.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct StoredTaskState {
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub last_slot: Option<f64>,
    pub runs: Vec<StoredRun>,
    pub outputs: Vec<StoredOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<StoredRunning>,
}

/// What `tasks/tasks.json` holds.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct TasksFile {
    /// The tasks, in the order of the page.
    pub tasks: Vec<StoredTask>,
    /// The fields of each task that this version does not know, by id.
    pub unknown: BTreeMap<String, JsonObject>,
    /// The tasks this version cannot read, kept as they are.
    pub unreadable: Vec<JsonObject>,
    /// The fields at the top of the file that this version does not know.
    pub rest: JsonObject,
}

const TASK_FIELDS: [&str; 18] = [
    "id",
    "name",
    "engine",
    "kind",
    "enabled",
    "connection",
    "database",
    "collection",
    "format",
    "filter",
    "projection",
    "folder",
    "pattern",
    "schedule",
    "keep",
    "runMissed",
    "notifySuccess",
    "since",
];

fn missing(what: &str) -> Unreadable {
    Unreadable(format!("A scheduled task has no valid {what}."))
}

/// A value of a string enum, read from its name.
fn one_of<T: for<'de> Deserialize<'de>>(object: &JsonObject, field: &str) -> Option<T> {
    serde_json::from_value(Json::from(js::text(object, field)?)).ok()
}

/// A schedule.
///
/// # Errors
/// When it is not one.
pub fn schedule_of(value: Option<&Json>) -> Result<StoredSchedule, Unreadable> {
    let object = js::as_object(value).ok_or_else(|| Unreadable::new("A scheduled task has no schedule."))?;
    let time = js::text(object, "time").ok_or_else(|| missing("time"))?.to_owned();
    match js::text(object, "kind") {
        Some("hours") => {
            Ok(StoredSchedule::Hours { every: js::number(object, "every").ok_or_else(|| missing("every"))?, time })
        }
        Some("daily") => Ok(StoredSchedule::Daily { time }),
        Some("weekly") => {
            let days =
                object.get("days").and_then(Json::as_array).map(|days| days.iter().filter_map(Json::as_f64).collect());
            Ok(StoredSchedule::Weekly { days: days.unwrap_or_default(), time })
        }
        _ => Err(Unreadable::new("A scheduled task has a schedule of no known kind.")),
    }
}

/// One task of the file.
///
/// # Errors
/// When a field it needs is missing or wrong.
pub fn task_of(object: &JsonObject) -> Result<StoredTask, Unreadable> {
    let text = |field: &str| js::text(object, field).ok_or_else(|| missing(field)).map(str::to_owned);
    let optional = |field: &str| js::text(object, field).map(str::to_owned);
    Ok(StoredTask {
        id: text("id")?,
        name: text("name")?,
        engine: one_of(object, "engine").ok_or_else(|| missing("engine"))?,
        kind: one_of(object, "kind").ok_or_else(|| missing("kind"))?,
        enabled: js::flag(object, "enabled").unwrap_or(true),
        connection: ConnectionId::from(text("connection")?),
        database: optional("database"),
        collection: optional("collection"),
        format: one_of(object, "format").ok_or_else(|| missing("format"))?,
        filter: optional("filter"),
        projection: optional("projection"),
        folder: text("folder")?,
        pattern: text("pattern")?,
        schedule: schedule_of(object.get("schedule"))?,
        keep: js::number(object, "keep").unwrap_or(0.0),
        run_missed: js::flag(object, "runMissed").unwrap_or(false),
        notify_success: js::flag(object, "notifySuccess").unwrap_or(false),
        since: js::number(object, "since").unwrap_or(0.0),
    })
}

fn read_tasks(object: &JsonObject) -> Result<TasksFile, Unreadable> {
    let list = match object.get("tasks") {
        None => &Vec::new(),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(Unreadable::new("tasks is not a list.")),
    };
    let mut file = TasksFile { rest: js::without(object, &["tasks", "version"]), ..TasksFile::default() };
    for each in list.iter().filter_map(Json::as_object) {
        // A task this version cannot read is kept in `unreadable` and written back: no other task is lost (RS4).
        match task_of(each) {
            Ok(task) => {
                file.unknown.insert(task.id.clone(), js::without(each, &TASK_FIELDS));
                file.tasks.push(task);
            }
            Err(_) => file.unreadable.push(each.clone()),
        }
    }
    Ok(file)
}

/// The kind of file `tasks/tasks.json` is.
#[derive(Clone, Copy, Debug, Default)]
pub struct TasksFileKind;

impl StoredFile for TasksFileKind {
    type Value = TasksFile;

    fn path(&self) -> String {
        "tasks/tasks.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The scheduled tasks"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> TasksFile {
        TasksFile::default()
    }

    fn read(&self, object: &JsonObject) -> Result<TasksFile, Unreadable> {
        read_tasks(object)
    }

    fn write(&self, value: &TasksFile) -> JsonObject {
        let mut tasks: Vec<Json> = value
            .tasks
            .iter()
            .map(|task| {
                let unknown = value.unknown.get(&task.id).cloned().unwrap_or_default();
                Json::Object(js::spread(&unknown, &js::object_of(task)))
            })
            .collect();
        tasks.extend(value.unreadable.iter().cloned().map(Json::Object));
        let mut object = value.rest.clone();
        object.insert("tasks".to_owned(), Json::Array(tasks));
        object
    }
}

/// The file with the tasks changed, keeping what this version does not know of those that stay.
#[must_use]
pub fn with_tasks(file: &TasksFile, tasks: Vec<StoredTask>) -> TasksFile {
    let ids: BTreeSet<&str> = tasks.iter().map(|each| each.id.as_str()).collect();
    let unknown =
        file.unknown.iter().filter(|(id, _)| ids.contains(id.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    TasksFile { tasks, unknown, unreadable: file.unreadable.clone(), rest: file.rest.clone() }
}

fn run_of(object: &JsonObject) -> Option<StoredRun> {
    let start = js::number(object, "start")?;
    Some(StoredRun {
        start,
        end: js::number(object, "end").unwrap_or(start),
        trigger: one_of(object, "trigger")?,
        status: one_of(object, "status")?,
        output: js::text(object, "output").map(str::to_owned),
        size: js::number(object, "size"),
        documents: js::number(object, "documents"),
        collections: js::number(object, "collections"),
        error: js::text(object, "error").map(str::to_owned),
        note: js::text(object, "note").map(str::to_owned),
        deleted: js::number(object, "deleted"),
    })
}

fn output_of(object: &JsonObject) -> Option<StoredOutput> {
    Some(StoredOutput {
        path: js::text(object, "path")?.to_owned(),
        at: js::number(object, "at")?,
        size: js::number(object, "size").unwrap_or(0.0),
        folder: object.get("folder") == Some(&Json::Bool(true)),
    })
}

fn list_of<T>(value: Option<&Json>, read: fn(&JsonObject) -> Option<T>) -> Result<Vec<T>, Unreadable> {
    match value {
        None => Ok(Vec::new()),
        Some(Json::Array(list)) => Ok(list.iter().filter_map(Json::as_object).filter_map(read).collect()),
        Some(_) => Err(Unreadable::new("A list of the state of a task is not a list.")),
    }
}

fn running_of(value: Option<&Json>) -> Option<StoredRunning> {
    let object = js::as_object(value)?;
    Some(StoredRunning {
        start: js::number(object, "start")?,
        trigger: one_of(object, "trigger")?,
        slot: js::number(object, "slot"),
    })
}

/// The kind of file the state of a task is, `tasks/<id>.json`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TaskStateKind {
    id: String,
}

/// The kind of file the state of the task `id` is, `tasks/<id>.json`.
///
/// # Errors
/// For an id that is not a file name.
pub fn task_state_file(id: &str) -> io::Result<TaskStateKind> {
    if !js::is_safe_id(id) || id == "tasks" {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("The task id {id} cannot name a file.")));
    }
    Ok(TaskStateKind { id: id.to_owned() })
}

impl StoredFile for TaskStateKind {
    type Value = StoredTaskState;

    fn path(&self) -> String {
        format!("tasks/{}.json", self.id)
    }

    fn holds(&self) -> &'static str {
        "The run log of a scheduled task"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> StoredTaskState {
        StoredTaskState::default()
    }

    fn read(&self, object: &JsonObject) -> Result<StoredTaskState, Unreadable> {
        Ok(StoredTaskState {
            last_slot: js::number(object, "lastSlot"),
            runs: list_of(object.get("runs"), run_of)?,
            outputs: list_of(object.get("outputs"), output_of)?,
            running: running_of(object.get("running")),
        })
    }

    fn write(&self, value: &StoredTaskState) -> JsonObject {
        js::object_of(value)
    }
}

/// Deletes the state of the task `id`, `tasks/<id>.json`, with the task (`task.delete`): its run log and its list of
/// outputs go with it, so that no later task deletes the files it wrote. A file already gone is no error.
///
/// # Errors
/// For an id that is not a file name, or the system's.
pub fn delete_task_state(folder: &Path, id: &str) -> io::Result<()> {
    let file = task_state_file(id)?;
    match std::fs::remove_file(path_in(folder, &file.path())) {
        Err(error) if !crate::store::is_missing(&error) => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use serde_json::json;

    fn nightly() -> StoredTask {
        StoredTask {
            id: "t-1".to_owned(),
            name: "Back up shop".to_owned(),
            engine: EngineName::Mongodb,
            kind: StoredTaskKind::Backup,
            enabled: true,
            connection: ConnectionId::from("c-local"),
            database: Some("shop".to_owned()),
            collection: None,
            format: StoredFormat::Archive,
            filter: None,
            projection: None,
            folder: "D:\\backups".to_owned(),
            pattern: "{name}_{date}_{time}".to_owned(),
            schedule: StoredSchedule::Weekly { days: vec![1.0, 4.0], time: "02:00".to_owned() },
            keep: 7.0,
            run_missed: false,
            notify_success: true,
            since: 1_762_000_000_000.0,
        }
    }

    fn state() -> StoredTaskState {
        StoredTaskState {
            last_slot: Some(1_762_900_000_000.0),
            runs: vec![
                StoredRun {
                    start: 1_762_900_000_000.0,
                    end: 1_762_900_012_400.0,
                    trigger: StoredTrigger::Schedule,
                    status: StoredStatus::Done,
                    output: Some("D:\\backups\\shop.agz".to_owned()),
                    size: Some(10.0),
                    documents: Some(3.0),
                    collections: Some(1.0),
                    error: None,
                    note: None,
                    deleted: Some(1.0),
                },
                StoredRun {
                    start: 1_762_800_000_000.0,
                    end: 1_762_800_000_000.0,
                    trigger: StoredTrigger::Schedule,
                    status: StoredStatus::Missed,
                    output: None,
                    size: None,
                    documents: None,
                    collections: None,
                    error: Some("asleep".to_owned()),
                    note: None,
                    deleted: None,
                },
            ],
            outputs: vec![StoredOutput {
                path: "D:\\backups\\shop.agz".to_owned(),
                at: 1_762_900_000_000.0,
                size: 10.0,
                folder: false,
            }],
            running: None,
        }
    }

    fn stored(folder: &Path, name: &str, content: &str) {
        put(&folder.join("tasks").join(name), content);
    }

    fn tasks_json(folder: &Path) -> Json {
        json(&folder.join("tasks").join("tasks.json"))
    }

    mod the_scheduled_tasks_file {
        use super::*;

        #[test]
        fn has_the_shapes_of_the_features_which_src_storage_may_not_import_r1_3() {
            // The features' shapes are written as JSON: a task and a state of the features are these JSON, and back.
            let task = serde_json::to_value(nightly()).unwrap();
            assert_eq!(task["schedule"], json!({ "kind": "weekly", "days": [1, 4], "time": "02:00" }));
            assert_eq!(task["runMissed"], json!(false));
            let back: StoredTaskState = serde_json::from_value(serde_json::to_value(state()).unwrap()).unwrap();
            assert_eq!(back, state());
        }

        #[test]
        fn writes_the_tasks_at_version_1_in_tasks_tasks_json_and_reads_them_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), TasksFileKind);
            assert_eq!(store.load().unwrap(), Found::Missing);
            store.set(with_tasks(store.get(), vec![nightly()]));
            store.flush().unwrap();
            let object = tasks_json(folder.path());
            assert_eq!(object.as_object().unwrap().keys().next().map(String::as_str), Some("version"));
            assert_eq!(object["version"], json!(1));
            let mut again = Store::new(folder.path(), TasksFileKind);
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(again.get().tasks, [nightly()]);
        }

        #[test]
        fn keeps_the_fields_it_does_not_know_on_a_task_and_at_the_top() {
            let folder = folder();
            let mut task = serde_json::to_value(nightly()).unwrap();
            task["colour"] = json!("red");
            stored(folder.path(), "tasks.json", &json!({ "version": 1, "later": 1, "tasks": [task] }).to_string());
            let mut store = Store::new(folder.path(), TasksFileKind);
            store.load().unwrap();
            store.set(with_tasks(store.get(), vec![StoredTask { name: "Nightly".to_owned(), ..nightly() }]));
            store.flush().unwrap();
            let object = tasks_json(folder.path());
            assert_eq!(object["later"], json!(1));
            assert_eq!(object["tasks"][0]["name"], json!("Nightly"));
            assert_eq!(object["tasks"][0]["colour"], json!("red"));
            assert_eq!(object["tasks"][0]["engine"], json!("mongodb"));
        }

        #[test]
        fn keeps_a_task_it_cannot_read_as_it_is_and_loses_no_other_task() {
            let folder = folder();
            let broken = json!({ "id": "t-2", "name": "Broken", "schedule": "often" });
            stored(folder.path(), "tasks.json", &json!({ "version": 1, "tasks": [broken, nightly()] }).to_string());
            let mut store = Store::new(folder.path(), TasksFileKind);
            store.load().unwrap();
            assert_eq!(store.get().tasks, [nightly()]);
            store.set(with_tasks(store.get(), vec![nightly()]));
            store.flush().unwrap();
            assert_eq!(tasks_json(folder.path())["tasks"], json!([nightly(), broken]));
        }

        #[test]
        fn sets_a_damaged_file_aside_and_starts_empty() {
            let folder = folder();
            stored(folder.path(), "tasks.json", "{ not json");
            let mut store = Store::new(folder.path(), TasksFileKind);
            assert!(matches!(store.load().unwrap(), Found::Damaged { .. }));
            assert!(store.get().tasks.is_empty());
            assert!(names(&folder.path().join("tasks")).iter().any(|name| name.starts_with("tasks.damaged-")));
        }

        #[test]
        fn never_writes_a_file_of_a_newer_version() {
            let folder = folder();
            stored(folder.path(), "tasks.json", &json!({ "version": 2, "tasks": [nightly()] }).to_string());
            let mut store = Store::new(folder.path(), TasksFileKind);
            assert_eq!(store.load().unwrap(), Found::Newer { version: 2 });
            assert!(!store.set(with_tasks(store.get(), vec![])));
        }
    }

    mod the_state_file_of_a_task {
        use super::*;

        fn running() -> StoredTaskState {
            StoredTaskState {
                running: Some(StoredRunning { start: 1.0, trigger: StoredTrigger::Manual, slot: None }),
                ..state()
            }
        }

        #[test]
        fn writes_the_state_at_version_1_in_tasks_id_json_and_reads_it_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), task_state_file("t-1").unwrap());
            store.load().unwrap();
            assert_eq!(store.get(), &StoredTaskState::default());
            store.set(running());
            store.flush().unwrap();
            let object = json(&folder.path().join("tasks").join("t-1.json"));
            assert_eq!(object.as_object().unwrap().keys().next().map(String::as_str), Some("version"));
            let mut again = Store::new(folder.path(), task_state_file("t-1").unwrap());
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(again.get(), &running());
        }

        #[test]
        fn leaves_out_runs_and_outputs_it_cannot_read() {
            let folder = folder();
            let mut runs = vec![json!({ "start": "yesterday" })];
            runs.extend(state().runs.iter().map(|run| serde_json::to_value(run).unwrap()));
            let mut outputs = vec![json!({ "path": 5 })];
            outputs.extend(state().outputs.iter().map(|output| serde_json::to_value(output).unwrap()));
            stored(folder.path(), "t-1.json", &json!({ "version": 1, "runs": runs, "outputs": outputs }).to_string());
            let mut store = Store::new(folder.path(), task_state_file("t-1").unwrap());
            store.load().unwrap();
            assert_eq!(store.get().runs, state().runs);
            assert_eq!(store.get().outputs, state().outputs);
        }

        #[test]
        fn refuses_an_id_that_is_not_a_file_name() {
            assert!(task_state_file("../secrets").is_err());
            assert!(task_state_file("tasks").is_err());
        }
    }

    mod the_recorded_files {
        use super::*;

        #[test]
        fn reads_the_tasks_and_the_state_recorded_at_version_1_and_writes_them_back_as_they_were() {
            let recorded = fixture("stored/tasks/v1");
            let folder = folder();
            for name in ["tasks.json", "t-nightly.json"] {
                put(&folder.path().join("tasks").join(name), read(&recorded.join("tasks").join(name)));
            }
            let mut tasks = Store::new(folder.path(), TasksFileKind);
            assert_eq!(tasks.load().unwrap(), Found::Current);
            assert_eq!(tasks.get().tasks.len(), 2);
            assert!(tasks.get().unreadable.is_empty());
            assert_eq!(
                tasks.get().tasks[1].schedule,
                StoredSchedule::Weekly { days: vec![1.0, 4.0], time: "06:30".to_owned() }
            );
            let mut state = Store::new(folder.path(), task_state_file("t-nightly").unwrap());
            assert_eq!(state.load().unwrap(), Found::Current);
            assert_eq!(state.get().runs.len(), 2);
            assert_eq!(state.get().outputs[0].size, 1_048_576.0);
            tasks.set(tasks.get().clone());
            tasks.flush().unwrap();
            state.set(state.get().clone());
            state.flush().unwrap();
            for name in ["tasks.json", "t-nightly.json"] {
                assert_eq!(
                    json(&folder.path().join("tasks").join(name)),
                    json(&recorded.join("tasks").join(name)),
                    "{name}"
                );
            }
        }

        #[test]
        fn deletes_the_state_of_a_task_with_it_and_a_state_already_gone_is_no_error() {
            let folder = folder();
            stored(folder.path(), "t-1.json", "{}");
            delete_task_state(folder.path(), "t-1").unwrap();
            assert!(names(&folder.path().join("tasks")).is_empty());
            delete_task_state(folder.path(), "t-1").unwrap();
        }
    }
}
