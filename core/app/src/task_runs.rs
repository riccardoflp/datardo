//! Ported from `src/main/task-runs.ts`
//!
//! How the core starts a run of a task (`task.run`, `task.missed`), from the scheduler or from **Run now**: the task's
//! connection connected first, asking nothing (`connection.connect`), what is on disk looked up for the plan
//! (`args.disk`), the feature started as a task, then how the run ended recorded in its run log when its own steps did
//! not, and told by `task.notify`: in the window, or by the system while the window is hidden in the tray.

use crate::task_host::{TaskHost, change_task_state, task_now, task_state_now};
use datardo_features::task::due::{Due, due_run};
use datardo_features::task::notify::{NotifyButton, NotifyState, view as notification};
use datardo_features::task::run::{RunEnd, finished_run, refused_run_status, started_run};
use datardo_features::task::text::plan_text;
use datardo_features::task::types::{DiskFacts, FolderFact, PathKind};
use datardo_runner::StartOptions;
use datardo_runner::log::{LogEntry, write_log};
use datardo_runner::notify::{Notice, notify};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{NotificationAction, StartedBy};
use datardo_shared::ids::RefusalCode;
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::tasks::{
    PageMessage, RunInProgress, RunStatus, RunTrigger, ScheduledTask, TaskRun, TaskState, TasksEvent, task_id,
};
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

async fn kind_at(path: &Path) -> PathKind {
    match tokio::fs::metadata(path).await {
        Err(_) => PathKind::Missing,
        Ok(found) if found.is_dir() => PathKind::Folder,
        Ok(_) => PathKind::File,
    }
}

/// What is on disk for a run of the task: its folder, the names in it, and what is at each output's path.
pub async fn disk_facts(task: &ScheduledTask, state: &TaskState) -> DiskFacts {
    let folder = Path::new(&task.folder);
    if kind_at(folder).await != PathKind::Folder {
        return DiskFacts { folder: Some(FolderFact::Missing), taken: None, at: None };
    }
    let mut taken = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(folder).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            taken.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    let mut at = BTreeMap::new();
    for output in &state.outputs {
        at.insert(output.path.clone(), kind_at(Path::new(&output.path)).await);
    }
    DiskFacts { folder: Some(FolderFact::Present), taken: Some(taken), at: Some(at) }
}

fn slot_of(host: &TaskHost, task: &ScheduledTask, state: &TaskState, trigger: RunTrigger, now: f64) -> Option<f64> {
    if trigger == RunTrigger::Manual {
        return None;
    }
    match due_run(task, state, now, &host.zone) {
        Due::None => None,
        Due::Run { slot } | Due::Missed { slot } => Some(slot),
    }
}

/// Records how a run ended when its own steps did not: refused, failed, cancelled, or skipped before it started.
fn record_end(host: &TaskHost, task: &ScheduledTask, trigger: RunTrigger, ended: &RunEnd) {
    let id = task.id.as_str();
    change_task_state(host, id, |state| {
        let now = host.now();
        if host.book.is_started(id) && state.running.is_some() {
            return finished_run(task, state, ended, now, &host.zone);
        }
        let slot = slot_of(host, task, state, trigger, now);
        let begun = started_run(state, RunInProgress { start: now, trigger, slot });
        finished_run(task, &begun, ended, now, &host.zone)
    });
}

fn actions_of(task: &ScheduledTask, run: &TaskRun) -> Vec<NotificationAction> {
    let shown = notification(&NotifyState { task, run, hidden: false });
    shown
        .map(|shown| shown.buttons)
        .unwrap_or_default()
        .into_iter()
        .map(|button| match button {
            NotifyButton::Show { label, element } => NotificationAction {
                label,
                element: Some(element.to_owned()),
                feature: "task.show".into(),
                target: Target::App,
                args: None,
            },
            NotifyButton::Reveal { label, path } => NotificationAction {
                label,
                element: None,
                feature: "task.show".into(),
                target: Target::App,
                args: Some(json!({ "reveal": path })),
            },
        })
        .collect()
}

/// `task.notify`: the notification of the newest run of the task, when it has one.
pub fn notify_run(host: &TaskHost, id: &str) {
    let Some(task) = task_now(host, id) else { return };
    let state = task_state_now(host, id);
    let Some(run) = state.runs.first() else { return };
    let hidden = host.system.is_hidden();
    let Some(shown) = notification(&NotifyState { task: &task, run, hidden }) else { return };
    if shown.system {
        // The window is hidden in the tray: the system shows it, and the Log keeps it.
        host.system.notify_system(&shown.text);
        write_log(
            host.state.as_ref(),
            host.clock.as_ref(),
            vec![LogEntry::new("task.notify", LogKind::Notification, shown.text)],
        );
        return;
    }
    let mut notice = Notice::new("task.notify", shown.level, shown.text);
    notice.actions = Some(actions_of(&task, run));
    notify(host.state.as_ref(), host.clock.as_ref(), notice);
}

/// How a started run ended, when its steps did not record it.
fn end_of(host: &TaskHost, id: &str, result: &IntentResult) -> Option<RunEnd> {
    if host.book.is_recorded(id) {
        return None;
    }
    let cancelled =
        host.book.signal(id).is_some_and(|signal| signal.is_cancelled()) || matches!(result, IntentResult::Cancelled);
    if cancelled && host.book.is_started(id) {
        return Some(RunEnd::Cancelled);
    }
    match result {
        IntentResult::Refused { code, message } => match refused_run_status(code.as_str())? {
            RunStatus::Skipped => Some(RunEnd::Skipped { error: message.clone() }),
            _ => Some(RunEnd::Failed { error: message.clone() }),
        },
        IntentResult::Failed { message, .. } => {
            Some(RunEnd::Failed { error: host.book.error(id).unwrap_or_else(|| message.clone()) })
        }
        IntentResult::Done | IntentResult::Read { .. } | IntentResult::Cancelled => None,
    }
}

/// Connects the task's connection when it is saved and not connected; the error when it cannot be reached.
async fn reach(host: &TaskHost, task: &ScheduledTask) -> Option<String> {
    let saved = host.state.get().connections.saved.iter().any(|each| each.saved.id == task.connection);
    if !saved || host.system.is_connected(&task.connection) {
        return None;
    }
    host.system.connect(task.connection.clone()).await
}

/// A run that could not start because its connection cannot be reached: logged and notified as skipped.
fn unreachable(host: &TaskHost, task: &ScheduledTask, trigger: RunTrigger, error: &str) -> IntentResult {
    let message = plan_text::connection_unavailable(error);
    record_end(host, task, trigger, &RunEnd::Skipped { error: message.clone() });
    notify_run(host, task.id.as_str());
    IntentResult::Refused { code: RefusalCode::from("task.run/not-connected"), message }
}

fn trigger_name(trigger: RunTrigger) -> &'static str {
    match trigger {
        RunTrigger::Schedule => "schedule",
        RunTrigger::Manual => "manual",
        RunTrigger::Missed => "missed",
    }
}

async fn started(host: &TaskHost, task: &ScheduledTask, trigger: RunTrigger) -> IntentResult {
    let id = task.id.as_str();
    let runs = trigger != RunTrigger::Missed || task.run_missed;
    if runs && let Some(error) = reach(host, task).await {
        return unreachable(host, task, trigger, &error);
    }
    let disk = if runs { disk_facts(task, &task_state_now(host, id)).await } else { DiskFacts::default() };
    let feature = if trigger == RunTrigger::Missed { "task.missed" } else { "task.run" };
    host.book.begin(id);
    let intent = Intent {
        feature: feature.into(),
        target: Target::App,
        place: None,
        args: Some(json!({ "task": id, "trigger": trigger_name(trigger), "disk": disk })),
    };
    let result = match host.system.runner() {
        Some(runner) => runner.start(intent, StartOptions::by(StartedBy::Task)).await,
        None => IntentResult::Failed { message: "Datardo is not ready yet.".to_owned(), details: None },
    };
    let ended = end_of(host, id, &result);
    if let Some(ended) = &ended {
        record_end(host, task, trigger, ended);
    }
    if ended.is_some() || host.book.is_recorded(id) {
        notify_run(host, id);
    }
    result
}

/// The page's message when **Run now** did nothing: *"<name>" is already running.*
fn already_running(host: &TaskHost, task: &ScheduledTask) -> IntentResult {
    let message = plan_text::already_running(&task.name);
    host.state.dispatch(AppEvent::Tasks(TasksEvent::Message {
        message: Some(PageMessage { text: message.clone(), failed: true }),
    }));
    IntentResult::Refused { code: RefusalCode::from("task.run/running"), message }
}

/// Starts a run of the task, as the scheduler does for a run due (`schedule`) or missed (`missed`), and **Run now**
/// (`manual`); a task that is gone does nothing, one that is already running or starting says so on the page.
pub async fn run_task(host: &TaskHost, id: &str, trigger: RunTrigger) -> IntentResult {
    let Some(task) = task_now(host, id) else {
        return IntentResult::Done;
    };
    if host.state.get().tasks.running.contains_key(id) || !host.book.begin_starting(id) {
        return already_running(host, &task);
    }
    let result = started(host, &task, trigger).await;
    host.book.end(id);
    host.book.end_starting(id);
    if host.state.get().tasks.running.contains_key(id) {
        host.state.dispatch(AppEvent::Tasks(TasksEvent::RunChanged { task: task_id(id), run: None }));
    }
    result
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::state::tasks::TaskOutput;

    fn task_in(folder: &Path) -> ScheduledTask {
        serde_json::from_value(json!({
            "id": "t-1", "name": "Back up shop", "engine": "mongodb", "kind": "backup", "enabled": true,
            "connection": "c-local", "database": "shop", "format": "archive",
            "folder": folder.to_string_lossy(), "pattern": "{name}", "schedule": { "kind": "daily", "time": "02:00" },
            "keep": 7, "runMissed": false, "notifySuccess": false, "since": 0
        }))
        .unwrap()
    }

    mod disk_facts {
        use super::*;

        #[tokio::test]
        async fn says_the_folder_is_missing_and_nothing_else() {
            let folder = tempfile::tempdir().unwrap();
            let task = task_in(&folder.path().join("nowhere"));
            let facts = disk_facts(&task, &TaskState::default()).await;
            assert_eq!(serde_json::to_value(facts).unwrap(), json!({ "folder": "missing" }));
        }

        #[tokio::test]
        async fn gives_the_names_in_the_folder_and_what_is_at_each_output() {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(folder.path().join("one.archive"), "x").unwrap();
            std::fs::create_dir(folder.path().join("two")).unwrap();
            let output = |name: &str| TaskOutput {
                path: folder.path().join(name).to_string_lossy().into_owned(),
                at: 0.0,
                size: 0.0,
                folder: false,
            };
            let state = TaskState {
                outputs: vec![output("one.archive"), output("two"), output("gone")],
                ..TaskState::default()
            };
            let facts = disk_facts(&task_in(folder.path()), &state).await;
            let mut taken = facts.taken.clone().unwrap();
            taken.sort();
            assert_eq!(taken, ["one.archive", "two"]);
            let at = facts.at.unwrap();
            assert_eq!(at.get(&output("one.archive").path), Some(&PathKind::File));
            assert_eq!(at.get(&output("two").path), Some(&PathKind::Folder));
            assert_eq!(at.get(&output("gone").path), Some(&PathKind::Missing));
        }
    }
}
