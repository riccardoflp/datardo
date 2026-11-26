//! Ported from `src/main/task-actions.ts`
//!
//! The app steps of the scheduled tasks, as the core carries them out: the tasks saved, deleted, enabled or disabled
//! (`task.edit`, `task.delete`, `task.enable`), and the state of a task changed as its run goes (`task.run`,
//! `task.retention`, `task.missed`, `task.cancel`), each change in the app's state then in the task's file.

use crate::task_host::{TaskHost, change_task_state, task_now};
use datardo_features::task::missed::record_missed;
use datardo_features::task::retention::{DeleteError, RetentionResult, after_retention};
use datardo_features::task::run::{RunEnd, finished_run, started_run};
use datardo_features::task::text::plan_text;
use datardo_runner::Thrown;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::tasks::{
    PageMessage, RunInProgress, RunProgress, RunTrigger, ScheduledTask, TaskOutput, TasksEvent, task_id,
};
use datardo_storage::tasks::task_of;

/// A run or a save that fails for a reason of its card, with its code (`task.edit/save-failed`) and its message
/// (`TaskFailure` of `src/main/task-backup.ts`).
#[must_use]
pub fn task_failure(code: &str, message: impl Into<String>) -> Thrown {
    Thrown::with_code(message, code)
}

fn fields(args: &Json) -> &JsonObject {
    datardo_features::connection::types::json_fields(Some(args))
}

fn text_of(args: &Json, name: &str) -> String {
    fields(args).get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn number_of(args: &Json, name: &str) -> Option<f64> {
    fields(args).get(name).and_then(Json::as_f64).filter(|number| number.is_finite())
}

fn texts_of(args: &Json, name: &str) -> Vec<String> {
    fields(args)
        .get(name)
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn run_of(args: &Json) -> RunInProgress {
    let trigger = match text_of(args, "trigger").as_str() {
        "schedule" => RunTrigger::Schedule,
        "missed" => RunTrigger::Missed,
        _ => RunTrigger::Manual,
    };
    RunInProgress { start: number_of(args, "start").unwrap_or(0.0), trigger, slot: number_of(args, "slot") }
}

fn dispatch(host: &TaskHost, event: TasksEvent) {
    host.state.dispatch(AppEvent::Tasks(event));
}

/// Saves the list of tasks; a list that cannot be saved fails with *Could not save the task: <error>*.
fn save_list(host: &TaskHost, tasks: &[ScheduledTask]) -> Result<(), Thrown> {
    if !host.files.is_writable() || !host.files.save_tasks(tasks) {
        return Err(task_failure("task.edit/save-failed", plan_text::save_failed(plan_text::NEWER_FILE)));
    }
    Ok(())
}

/// The task of the window's arguments, read as the tasks file reads one.
fn task_of_args(args: &Json) -> Result<ScheduledTask, Thrown> {
    let object = fields(args).get("task").and_then(Json::as_object).cloned().unwrap_or_default();
    let stored =
        task_of(&object).map_err(|error| task_failure("task.edit/save-failed", plan_text::save_failed(&error.0)))?;
    serde_json::to_value(&stored)
        .ok()
        .and_then(|json| serde_json::from_value(json).ok())
        .ok_or_else(|| task_failure("task.edit/save-failed", plan_text::save_failed("the task cannot be read")))
}

/// `task.save` `{ task, message }`: the task added or replaced, and the page's message.
///
/// # Errors
/// *Could not save the task: <error>*, also said on the page.
pub fn save(host: &TaskHost, args: &Json) -> Result<Json, Thrown> {
    let task = task_of_args(args)?;
    let tasks = host.state.get().tasks.tasks.clone();
    let saved: Vec<ScheduledTask> = if tasks.iter().any(|each| each.id == task.id) {
        tasks.into_iter().map(|each| if each.id == task.id { task.clone() } else { each }).collect()
    } else {
        tasks.into_iter().chain(std::iter::once(task.clone())).collect()
    };
    if let Err(error) = save_list(host, &saved) {
        dispatch(host, TasksEvent::Message { message: Some(PageMessage { text: error.text(), failed: true }) });
        return Err(error);
    }
    dispatch(host, TasksEvent::TaskSaved { task });
    dispatch(
        host,
        TasksEvent::Message { message: Some(PageMessage { text: text_of(args, "message"), failed: false }) },
    );
    Ok(Json::Null)
}

/// `task.delete` `{ task }`: the task and its state; a run in progress is stopped. The files it wrote stay.
///
/// # Errors
/// When the list of tasks cannot be saved.
pub fn delete(host: &TaskHost, args: &Json) -> Result<Json, Thrown> {
    let id = text_of(args, "task");
    host.book.cancel(&id);
    let kept: Vec<ScheduledTask> =
        host.state.get().tasks.tasks.iter().filter(|each| each.id.as_str() != id).cloned().collect();
    save_list(host, &kept)?;
    dispatch(host, TasksEvent::TaskDeleted { task: task_id(&id) });
    let _ = host.files.delete_state(&id);
    Ok(Json::Null)
}

/// `task.set-enabled` `{ task, enabled, since }`.
///
/// # Errors
/// When the list of tasks cannot be saved.
pub fn set_enabled(host: &TaskHost, args: &Json) -> Result<Json, Thrown> {
    if let Some(task) = task_now(host, &text_of(args, "task")) {
        let changed = ScheduledTask {
            enabled: fields(args).get("enabled") == Some(&Json::Bool(true)),
            since: number_of(args, "since").unwrap_or(task.since),
            ..task
        };
        let tasks: Vec<ScheduledTask> = host
            .state
            .get()
            .tasks
            .tasks
            .iter()
            .map(|each| if each.id == changed.id { changed.clone() } else { each.clone() })
            .collect();
        save_list(host, &tasks)?;
        dispatch(host, TasksEvent::TaskSaved { task: changed });
    }
    Ok(Json::Null)
}

/// `task.start-run` `{ task, trigger, slot, start }`: the run in progress, in the state and on the page.
pub fn start_run(host: &TaskHost, args: &Json) -> Json {
    let id = text_of(args, "task");
    let running = run_of(args);
    if !host.book.has(&id) {
        host.book.begin(&id);
    }
    host.book.mark_started(&id);
    let progress = RunProgress { start: running.start, trigger: running.trigger, progress: None };
    change_task_state(host, &id, |state| started_run(state, running));
    dispatch(host, TasksEvent::RunChanged { task: task_id(&id), run: Some(progress) });
    Json::Null
}

/// `task.record-run` `{ task, output, folder }`: the run in the log as done, its output in the list.
pub fn record_run(host: &TaskHost, args: &Json) -> Json {
    let id = text_of(args, "task");
    if let (Some(task), Some(written)) = (task_now(host, &id), host.book.written(&id)) {
        let output = TaskOutput {
            path: text_of(args, "output"),
            at: number_of(args, "start").unwrap_or_else(|| host.now()),
            size: written.size,
            folder: fields(args).get("folder") == Some(&Json::Bool(true)),
        };
        let ended =
            RunEnd::Done { output, documents: written.documents, collections: written.collections, note: written.note };
        let now = host.now();
        change_task_state(host, &id, |state| finished_run(&task, state, &ended, now, &host.zone));
        host.book.recorded(&id);
    }
    dispatch(host, TasksEvent::RunChanged { task: task_id(&id), run: None });
    Json::Null
}

/// `task.forget-outputs` `{ task, deleted, dropped }`: the outputs gone from the list, those not deleted kept.
pub fn forget_outputs(host: &TaskHost, args: &Json) -> Json {
    let id = text_of(args, "task");
    let errors = host.book.delete_errors(&id);
    let result = RetentionResult {
        deleted: texts_of(args, "deleted")
            .into_iter()
            .filter(|path| !errors.iter().any(|(failed, _)| failed == path))
            .collect(),
        dropped: texts_of(args, "dropped"),
        errors: errors.into_iter().map(|(path, error)| DeleteError { path, error }).collect(),
    };
    change_task_state(host, &id, |state| after_retention(state, &result));
    Json::Null
}

/// `task.record-missed` `{ task, slot }`: the missed run in the log.
pub fn record_missed_run(host: &TaskHost, args: &Json) -> Json {
    if let Some(slot) = number_of(args, "slot") {
        change_task_state(host, &text_of(args, "task"), |state| record_missed(state, slot));
    }
    Json::Null
}

/// `task.cancel-run` `{ task }`: the run of the task stopped.
pub fn cancel_run(host: &TaskHost, args: &Json) -> Json {
    host.book.cancel(&text_of(args, "task"));
    Json::Null
}

/// `task.default-folder`: the folder of a new task.
pub fn default_folder(host: &TaskHost) -> Json {
    Json::from(host.system.default_folder())
}
