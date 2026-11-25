//! Ported from `src/features/task/types.ts`
//! What the cards of the scheduled tasks area share: the part of the app's state the page and the plans decide from
//! (the types themselves are those of `datardo_shared::state::tasks`), what the main process found on disk, and the
//! helpers of the plans.

use datardo_shared::feature::{Answers, AppStep, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::tasks::{ScheduledTask, TaskId, TaskState, TasksState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The tasks part of the app's state.
#[must_use]
pub fn tasks_of(state: &AppState) -> &TasksState {
    &state.tasks
}

/// A task by its id, in the app's state.
#[must_use]
pub fn task_by_id<'a>(state: &'a AppState, id: &TaskId) -> Option<&'a ScheduledTask> {
    tasks_of(state).tasks.iter().find(|each| &each.id == id)
}

/// The state of a task that has none yet.
static EMPTY_TASK_STATE: TaskState =
    TaskState { last_slot: None, runs: Vec::new(), outputs: Vec::new(), running: None };

/// The state of a task, empty when it has none yet.
#[must_use]
pub fn state_of<'a>(tasks: &'a TasksState, id: &TaskId) -> &'a TaskState {
    tasks.states.get(id.as_str()).unwrap_or(&EMPTY_TASK_STATE)
}

/// Whether a task has a run in progress.
#[must_use]
pub fn is_running(tasks: &TasksState, id: &TaskId) -> bool {
    tasks.running.contains_key(id.as_str())
}

/// What is at a path on disk.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum PathKind {
    File,
    Folder,
    Missing,
}

/// Whether the folder of a task is there.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FolderFact {
    Present,
    Missing,
}

/// What the main process looked up on disk just before a plan of a run or of retention is made, given as
/// `answers.disk` or, as the scheduler of the main process starts a run, in its arguments (`args.disk`): whether the
/// task's folder exists, the names already in it, and what is at each output's path. A fact left out is taken as the
/// task's state records it: the folder there, no name taken, each output as it was written.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct DiskFacts {
    /// Whether the folder is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderFact>,
    /// The names already in the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<Vec<String>>,
    /// What is at each output's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<BTreeMap<String, PathKind>>,
}

/// The fields of a value that is an object; none for anything else.
fn fields_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// The facts on disk from what the main process gave; none when it gave nothing.
#[must_use]
pub fn disk_facts_of(value: Option<&Json>) -> DiskFacts {
    let fields = fields_of(value);
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    let folder = match field("folder").and_then(Json::as_str) {
        Some("missing") => Some(FolderFact::Missing),
        Some("present") => Some(FolderFact::Present),
        _ => None,
    };
    let taken = field("taken")
        .and_then(Json::as_array)
        .map(|taken| taken.iter().filter_map(Json::as_str).map(str::to_owned).collect());
    let at = fields_of(field("at"))
        .into_iter()
        .flatten()
        .filter_map(|(path, kind)| {
            let kind = match kind.as_str()? {
                "file" => PathKind::File,
                "folder" => PathKind::Folder,
                "missing" => PathKind::Missing,
                _ => return None,
            };
            Some((path.clone(), kind))
        })
        .collect();
    DiskFacts { folder, taken, at: Some(at) }
}

/// A value of the answers, `undefined` and `null` being none (as `??` reads them).
fn given<'a>(fields: Option<&'a JsonObject>, name: &str) -> Option<&'a Json> {
    fields.and_then(|fields| fields.get(name)).filter(|value| !value.is_null())
}

/// The facts on disk a plan was given: `answers.disk`, else `args.disk`.
#[must_use]
pub fn disk_of(answers: &Answers) -> DiskFacts {
    disk_facts_of(given(Some(answers), "disk").or_else(|| argument(answers, "disk")))
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn arguments_of(answers: &Answers) -> JsonObject {
    fields_of(answers.get("args")).cloned().unwrap_or_default()
}

/// One of the arguments a feature was started with.
#[must_use]
pub fn argument<'a>(answers: &'a Answers, name: &str) -> Option<&'a Json> {
    fields_of(answers.get("args")).and_then(|args| args.get(name))
}

/// An app step: the action the main process carries out, its arguments, and its text as the Log writes it.
#[must_use]
pub fn app_step(action: &str, args: Json, text: String) -> Step {
    Step::App(AppStep { text, on_failure: None, group: None, action: action.to_owned(), args })
}

/// A plan with nothing to do: the task is already as the feature would leave it, or is gone.
#[must_use]
pub fn nothing_to_do(title: String, cannot: &str) -> Outcome {
    run(Plan {
        title,
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// The task a feature was started on: `args.task`, when it names a task that exists.
#[must_use]
pub fn argument_task<'a>(state: &'a AppState, answers: &Answers) -> Option<&'a ScheduledTask> {
    let id = argument(answers, "task")?.as_str()?;
    tasks_of(state).tasks.iter().find(|each| each.id.as_str() == id)
}
