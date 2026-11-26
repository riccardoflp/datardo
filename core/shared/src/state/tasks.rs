//! The part of the app's state about scheduled tasks (task.md): the tasks as `tasks/tasks.json` keeps them, the state
//! of each task as `tasks/<id>.json` keeps it (its last scheduled time handled, its run log, its outputs), the runs in
//! progress from the scheduler of the main process, and the last message of the Scheduled tasks page. The main process
//! changes it from the app steps of the cards of the area; the window draws the page from it.
//!
//! The stored shapes are mirrored by the storage of tasks, which keeps them apart from the app's state. Ported from
//! `src/shared/state/tasks.ts`.

use crate::js::serialize_opt_js_number;
use super::record::Record;
use crate::engine_request::EngineName;
use crate::ids::ConnectionId;
use crate::json::serialize_js_number;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The identifier of a scheduled task.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub String);

impl TaskId {
    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

/// A task's identifier, from the text stored for it.
#[must_use]
pub fn task_id(identifier: &str) -> TaskId {
    TaskId(identifier.to_owned())
}

/// What a task writes: a backup in mongodump's formats, or an export of one collection.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum TaskKind {
    Backup,
    Export,
}

/// The formats of a backup, as **Back up…** offers them (`backup.create`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum BackupFormat {
    Archive,
    Gzip,
    Plain,
}

/// The formats of an export, as **Export collection…** offers them (`transfer.export`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ExportFormat {
    Json,
    Jsonl,
    Csv,
}

/// The format of what a run writes: a [`BackupFormat`] or an [`ExportFormat`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum TaskFormat {
    Archive,
    Gzip,
    Plain,
    Json,
    Jsonl,
    Csv,
}

impl From<BackupFormat> for TaskFormat {
    fn from(format: BackupFormat) -> Self {
        match format {
            BackupFormat::Archive => Self::Archive,
            BackupFormat::Gzip => Self::Gzip,
            BackupFormat::Plain => Self::Plain,
        }
    }
}

impl From<ExportFormat> for TaskFormat {
    fn from(format: ExportFormat) -> Self {
        match format {
            ExportFormat::Json => Self::Json,
            ExportFormat::Jsonl => Self::Jsonl,
            ExportFormat::Csv => Self::Csv,
        }
    }
}

/// The days of a weekly schedule: 0 is Sunday, 6 is Saturday.
pub type Weekday = u8;

/// When a task runs, in local time (`task.next-runs`). `time` is `HH:MM` (also `H:MM`); `every` is 1, 2, 3, 4, 6, 8
/// or 12; a weekly schedule runs on its `days`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Schedule {
    /// Every few hours, from a time.
    Hours {
        /// Every how many hours.
        every: u32,
        /// From when.
        time: String,
    },
    /// Every day.
    Daily {
        /// At what time.
        time: String,
    },
    /// On some days of the week.
    Weekly {
        /// The days.
        days: Vec<Weekday>,
        /// At what time.
        time: String,
    },
}

/// A scheduled task (glossary, "scheduled task"), as `tasks/tasks.json` keeps it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTask {
    /// Its identifier.
    pub id: TaskId,
    /// Its name.
    pub name: String,
    /// The engine of its connection: `mongodb` for every task of the first release (`task.edit`).
    pub engine: EngineName,
    /// What it writes.
    pub kind: TaskKind,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Its connection.
    pub connection: ConnectionId,
    /// None: every database of the connection except `admin`, `local` and `config`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// None: every collection of the database (an export needs one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The format of what it writes.
    pub format: TaskFormat,
    /// An export's filter, in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// An export's projection, in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    /// Where the outputs go.
    pub folder: String,
    /// The name of what each run writes, with placeholders (`task.file-names`); the extension is added.
    pub pattern: String,
    /// When it runs.
    pub schedule: Schedule,
    /// How many outputs are kept, the newest; 0 keeps them all (`task.retention`).
    pub keep: u64,
    /// A run missed while Datardo was closed runs once when it is open again (`task.missed`).
    pub run_missed: bool,
    /// Successful runs notify too; failed and skipped ones always do (`task.notify`).
    pub notify_success: bool,
    /// When its runs count from, in milliseconds since 1970: creation, enabling, a change of schedule (`task.due`).
    #[serde(serialize_with = "serialize_js_number")]
    pub since: f64,
}

/// How a run was started: by its schedule, by **Run now**, or late for a run that was missed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum RunTrigger {
    Schedule,
    Manual,
    Missed,
}

/// How a run ended, as the page shows it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum RunStatus {
    Done,
    Failed,
    Skipped,
    Cancelled,
    Missed,
}

/// One run of a task (glossary, "run"), in its run log.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TaskRun {
    /// When it started, in milliseconds since 1970; for a missed run, the scheduled time.
    #[serde(serialize_with = "serialize_js_number")]
    pub start: f64,
    /// When it ended.
    #[serde(serialize_with = "serialize_js_number")]
    pub end: f64,
    /// How it was started.
    pub trigger: RunTrigger,
    /// How it ended.
    pub status: RunStatus,
    /// The path of the file or folder it wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The bytes it wrote.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// The documents it wrote.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub documents: Option<f64>,
    /// The collections it wrote.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub collections: Option<f64>,
    /// Why it failed or was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What else to know: collections left out, outputs that could not be deleted, a run skipped meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// How many older outputs retention deleted after it.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub deleted: Option<f64>,
}

/// A file or folder a successful run of the task wrote: retention deletes only these (`task.retention`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TaskOutput {
    /// Its path.
    pub path: String,
    /// The time of the run that wrote it.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
    /// Its size in bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    /// Whether it is a folder (a folder backup) rather than a file.
    pub folder: bool,
}

/// A run in progress, as the state of its task records it, so that one cut short by a quit is known at the next.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RunInProgress {
    /// When it started.
    #[serde(serialize_with = "serialize_js_number")]
    pub start: f64,
    /// How it was started.
    pub trigger: RunTrigger,
    /// The scheduled time it runs for, when the schedule started it.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub slot: Option<f64>,
}

/// The state of one task, as `tasks/<id>.json` keeps it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskState {
    /// The last scheduled time handled (run, skipped or missed): it does not run again for it.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub last_slot: Option<f64>,
    /// The run log, newest first, at most 20 (`task.due`).
    pub runs: Vec<TaskRun>,
    /// The outputs, oldest first.
    pub outputs: Vec<TaskOutput>,
    /// The run in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<RunInProgress>,
}

/// A task that has never run.
#[must_use]
pub fn empty_task_state() -> TaskState {
    TaskState::default()
}

/// What a run in progress is doing, as the scheduler says it: `shop.orders: 12,000 documents`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RunProgress {
    /// When it started.
    #[serde(serialize_with = "serialize_js_number")]
    pub start: f64,
    /// How it was started.
    pub trigger: RunTrigger,
    /// What it is doing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
}

/// The last message of the page: what `task.edit` saved, or why **Run now** did nothing.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PageMessage {
    /// Its text.
    pub text: String,
    /// Whether it says a failure.
    pub failed: bool,
}

/// The part of the app's state about scheduled tasks.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TasksState {
    /// In the order they were created.
    pub tasks: Vec<ScheduledTask>,
    /// The state of each task, by its identifier.
    pub states: Record<TaskState>,
    /// The runs in progress, by task, from the scheduler.
    pub running: Record<RunProgress>,
    /// False when `tasks/tasks.json` was written by a newer Datardo: changes are not saved (data.md, "Versions").
    pub writable: bool,
    /// The tasks whose details are open, kept for the session (`task.show`).
    pub open: Vec<TaskId>,
    /// The last message of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<PageMessage>,
}

/// No task.
#[must_use]
pub fn initial_tasks_state() -> TasksState {
    TasksState {
        tasks: Vec::new(),
        states: Record::new(),
        running: Record::new(),
        writable: true,
        open: Vec::new(),
        message: None,
    }
}

impl Default for TasksState {
    fn default() -> Self {
        initial_tasks_state()
    }
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TasksEvent {
    /// The tasks and their states were read.
    Loaded {
        /// The tasks.
        tasks: Vec<ScheduledTask>,
        /// Their states.
        states: Record<TaskState>,
        /// Whether changes are saved.
        writable: bool,
    },
    /// A task was saved.
    TaskSaved {
        /// The task.
        task: ScheduledTask,
    },
    /// A task was deleted.
    TaskDeleted {
        /// The task.
        task: TaskId,
    },
    /// The state of a task changed.
    StateChanged {
        /// The task.
        task: TaskId,
        /// Its state.
        state: TaskState,
    },
    /// A run of a task started, went on or ended (none).
    RunChanged {
        /// The task.
        task: TaskId,
        /// The run in progress.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunProgress>,
    },
    /// The details of a task were opened or closed.
    DetailsToggled {
        /// The task.
        task: TaskId,
    },
    /// The message of the page changed, or was cleared (none).
    Message {
        /// The message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<PageMessage>,
    },
}

fn saved_task(tasks: Vec<ScheduledTask>, task: &ScheduledTask) -> Vec<ScheduledTask> {
    if tasks.iter().any(|each| each.id == task.id) {
        tasks.into_iter().map(|each| if each.id == task.id { task.clone() } else { each }).collect()
    } else {
        let mut tasks = tasks;
        tasks.push(task.clone());
        tasks
    }
}

fn deleted(state: TasksState, task: &TaskId) -> TasksState {
    TasksState {
        tasks: state.tasks.into_iter().filter(|each| &each.id != task).collect(),
        states: state.states.without(task.as_str()),
        running: state.running.without(task.as_str()),
        open: state.open.into_iter().filter(|each| each != task).collect(),
        ..state
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_tasks(state: TasksState, event: &TasksEvent) -> TasksState {
    match event {
        TasksEvent::Loaded { tasks, states, writable } => {
            TasksState { tasks: tasks.clone(), states: states.clone(), writable: *writable, ..state }
        }
        TasksEvent::TaskSaved { task } => TasksState { tasks: saved_task(state.tasks, task), ..state },
        TasksEvent::TaskDeleted { task } => deleted(state, task),
        TasksEvent::StateChanged { task, state: changed } => {
            TasksState { states: state.states.with(task.as_str(), changed.clone()), ..state }
        }
        TasksEvent::RunChanged { task, run } => TasksState {
            running: match run {
                None => state.running.without(task.as_str()),
                Some(run) => state.running.with(task.as_str(), run.clone()),
            },
            ..state
        },
        TasksEvent::DetailsToggled { task } => {
            let mut open = state.open;
            if open.contains(task) {
                open.retain(|each| each != task);
            } else {
                open.push(task.clone());
            }
            TasksState { open, ..state }
        }
        TasksEvent::Message { message } => TasksState { message: message.clone(), ..state },
    }
}
