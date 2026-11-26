//! Ported from `src/features/task/run.ts`
//! Feature: task.run — runs a task at its time, or now with **Run now**, without asking anything: a backup or an
//! export written as a new file or folder in the task's folder, then retention.
//!
//! The plan is made just before the run, from the task and its state in the app's state and from what the main
//! process found on disk (`answers.disk`). The main process records the run in the task's state as the steps run, with
//! [`started_run`], [`finished_run`] and `after_retention`.

use super::due::{Due, add_run, due_run};
use datardo_shared::js::math_max;
use super::file_names::{OutputSource, free_name, output_extension, output_name, writes_folder};
use super::local_time::{LocalZone, zone_of};
use super::next_runs::{previous_run, time_text};
use super::retention::{retention_choice, retention_steps};
use super::text::plan_text;
use super::types::{
    DiskFacts, FolderFact, app_step, argument, argument_task, disk_of, is_running, nothing_to_do, state_of, tasks_of,
};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    Answers, Context, Decided, FileAction, FileContent, FileStep, NO_DANGER, OperationFeature, Outcome, Plan, Platform,
    Step, Undo, refuse, run,
};
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tasks::{
    RunInProgress, RunStatus, RunTrigger, ScheduledTask, TaskKind, TaskOutput, TaskRun, TaskState,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// A path in a folder, with the separator of the system.
#[must_use]
pub fn path_in(folder: &str, name: &str, platform: Platform) -> String {
    let separator = if platform == Platform::Windows { '\\' } else { '/' };
    if folder.ends_with(['\\', '/']) { format!("{folder}{name}") } else { format!("{folder}{separator}{name}") }
}

/// The connection a task runs on, when it is still saved with the task's engine.
fn connection_of<'a>(context: &'a Context, task: &ScheduledTask) -> Option<&'a ConnectionView> {
    saved_connection(&context.state.connections, &task.connection)
        .filter(|connection| connection.saved.engine == task.engine)
}

/// What the file step writes: the backup of `backup.create` or the export of `transfer.export`.
fn written(task: &ScheduledTask) -> FileContent {
    let source = json!({
        "task": task.id,
        "connection": task.connection,
        "database": task.database,
        "collection": task.collection,
        "format": task.format,
    });
    if task.kind == TaskKind::Backup {
        return FileContent { writer: "backup.create".to_owned(), args: source };
    }
    let mut args = source;
    if let Some(fields) = args.as_object_mut() {
        fields.insert("filter".to_owned(), Json::from(task.filter.clone().unwrap_or_default()));
        fields.insert("projection".to_owned(), Json::from(task.projection.clone().unwrap_or_default()));
        fields.insert("batchSize".to_owned(), Json::from(1000));
    }
    FileContent { writer: "transfer.export".to_owned(), args }
}

/// The scheduled time a run is for: `Some(None)` for **Run now**, none when a run of the schedule is no longer due.
fn slot_of(
    task: &ScheduledTask,
    state: &TaskState,
    trigger: RunTrigger,
    now: f64,
    zone: &LocalZone,
) -> Option<Option<f64>> {
    if trigger == RunTrigger::Manual {
        return Some(None);
    }
    match (trigger, due_run(task, state, now, zone)) {
        (RunTrigger::Schedule, Due::Run { slot }) | (RunTrigger::Missed, Due::Missed { slot }) => Some(Some(slot)),
        _ => None,
    }
}

/// Why a run of the task cannot start, or none when it can.
fn refusal(context: &Context, task: &ScheduledTask, disk: &DiskFacts) -> Option<Outcome> {
    if is_running(tasks_of(&context.state), &task.id) {
        return Some(refuse("task.run/running", plan_text::already_running(&task.name)));
    }
    if connection_of(context, task).is_none() {
        return Some(refuse("task.run/no-connection", plan_text::CONNECTION_REMOVED));
    }
    if task.kind == TaskKind::Export && (task.database.is_none() || task.collection.is_none()) {
        return Some(refuse("task.run/invalid", plan_text::EXPORT_NEEDS_COLLECTION));
    }
    if disk.folder == Some(FolderFact::Missing) {
        return Some(refuse("task.run/no-folder", plan_text::no_folder(&task.folder)));
    }
    None
}

/// The new output of a run that starts at `now`, named by `task.file-names`, with a number when the name exists.
#[must_use]
pub fn new_output(
    context: &Context,
    task: &ScheduledTask,
    connection_name: &str,
    disk: &DiskFacts,
    zone: &LocalZone,
) -> TaskOutput {
    let taken: HashSet<&str> = disk.taken.iter().flatten().map(String::as_str).collect();
    let name = free_name(
        &output_name(&OutputSource::of(task), context.now, connection_name, zone),
        output_extension(task.format),
        |candidate| taken.contains(candidate),
    );
    TaskOutput {
        path: path_in(&task.folder, &name, context.platform),
        at: context.now,
        size: 0.0,
        folder: writes_folder(task.kind, task.format),
    }
}

/// The plan of a run of the task, started by `trigger`: also the plan `task.missed` runs late. Nothing to do when a
/// run of the schedule is no longer due.
#[must_use]
pub fn run_plan(
    context: &Context,
    task: &ScheduledTask,
    trigger: RunTrigger,
    disk: &DiskFacts,
    zone: &LocalZone,
) -> Outcome {
    if let Some(refused) = refusal(context, task, disk) {
        return refused;
    }
    let state = state_of(tasks_of(&context.state), &task.id);
    let slot = slot_of(task, state, trigger, context.now, zone);
    let (Some(slot), Some(connection)) = (slot, connection_of(context, task)) else {
        return nothing_to_do(plan_text::run_title(&task.name), plan_text::CANNOT_UNDO_RUN);
    };
    let output = new_output(context, task, &connection.saved.name, disk, zone);
    let slot = slot.map_or(Json::Null, js_number);
    let start = js_number(context.now);
    let record = json!({
        "task": task.id,
        "trigger": trigger,
        "slot": slot,
        "start": start,
        "output": output.path,
        "folder": output.folder,
    });
    let write = Step::File(FileStep {
        text: plan_text::write(&output.path),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: output.path.clone(),
        content: Some(written(task)),
    });
    let mut outputs = state.outputs.clone();
    outputs.push(output);
    let mut steps = vec![
        app_step(
            "task.start-run",
            json!({ "task": task.id, "trigger": trigger, "slot": slot, "start": start }),
            plan_text::start_run(&task.name),
        ),
        write,
        app_step("task.record-run", record, plan_text::record_run(&task.name)),
    ];
    steps.extend(retention_steps(task, &retention_choice(&outputs, task.keep, disk)));
    run(Plan {
        title: plan_text::run_title(&task.name),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_RUN.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// Feature: task.run — `args` is `{ task, trigger }`: the task, and `schedule` (the scheduler's check), `missed` (a run
/// missed, run late) or `manual` (**Run now**, the default). `answers.disk` is what the main process found on disk;
/// `answers.zone` (or `args.zone`) the local time zone ([`zone_of`]).
/// The plan: `start the run of "<name>"`, `write <folder>\<name>`, `record the run of "<name>"`, then retention.
///
/// # Errors
/// None: every case is a plan or a refusal.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(task) = argument_task(&context.state, answers) else {
        return Ok(nothing_to_do(plan_text::run_title(""), plan_text::CANNOT_UNDO_RUN));
    };
    let trigger = match argument(answers, "trigger").and_then(Json::as_str) {
        Some("schedule") => RunTrigger::Schedule,
        Some("missed") => RunTrigger::Missed,
        _ => RunTrigger::Manual,
    };
    Ok(run_plan(context, task, trigger, &disk_of(answers), &zone_of(answers)))
}

/// Feature: task.run.
pub const RUN: OperationFeature = OperationFeature { id: "task.run", plan };

/// The state when a run starts: the run in progress, and the scheduled time handled. A run still recorded in progress
/// was cut short when Datardo was closed: it is logged as failed with *Interrupted: Datardo was closed during the run*.
/// A run refused when it starts ([`refused_run_status`]) is recorded the same way, then ended with [`finished_run`].
#[must_use]
pub fn started_run(state: &TaskState, started: RunInProgress) -> TaskState {
    let logged = match &state.running {
        None => state.clone(),
        Some(running) => add_run(
            state,
            TaskRun {
                start: running.start,
                end: started.start,
                trigger: running.trigger,
                status: RunStatus::Failed,
                output: None,
                size: None,
                documents: None,
                collections: None,
                error: Some(plan_text::INTERRUPTED.to_owned()),
                note: None,
                deleted: None,
            },
        ),
    };
    let last_slot = match started.slot {
        None => logged.last_slot,
        Some(slot) => Some(math_max(slot, logged.last_slot.unwrap_or(slot))),
    };
    TaskState { last_slot, running: Some(started), ..logged }
}

/// How a run ended, as the main process saw it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RunEnd {
    /// It wrote its output.
    Done {
        /// The output.
        output: TaskOutput,
        /// The documents it wrote.
        documents: f64,
        /// The collections it wrote.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collections: Option<f64>,
        /// What else to know.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// It failed.
    Failed {
        /// Why.
        error: String,
    },
    /// It was skipped.
    Skipped {
        /// Why.
        error: String,
    },
    /// It was cancelled.
    Cancelled,
}

fn run_of(running: &RunInProgress, ended: &RunEnd, end: f64) -> TaskRun {
    let base = TaskRun {
        start: running.start,
        end,
        trigger: running.trigger,
        status: RunStatus::Done,
        output: None,
        size: None,
        documents: None,
        collections: None,
        error: None,
        note: None,
        deleted: None,
    };
    match ended {
        RunEnd::Done { output, documents, collections, note } => TaskRun {
            output: Some(output.path.clone()),
            size: Some(output.size),
            documents: Some(*documents),
            collections: *collections,
            note: note.clone(),
            ..base
        },
        RunEnd::Failed { error } => TaskRun { status: RunStatus::Failed, error: Some(error.clone()), ..base },
        RunEnd::Skipped { error } => TaskRun { status: RunStatus::Skipped, error: Some(error.clone()), ..base },
        RunEnd::Cancelled => {
            TaskRun { status: RunStatus::Cancelled, error: Some(plan_text::CANCELLED.to_owned()), ..base }
        }
    }
}

/// The state when a run ends at `end`: the run in the log, the output of a successful one in the list of outputs
/// (before retention), and the scheduled times that came while it ran handled, the run saying *The run due at <time>
/// was skipped: this one was still going*.
#[must_use]
pub fn finished_run(task: &ScheduledTask, state: &TaskState, ended: &RunEnd, end: f64, zone: &LocalZone) -> TaskState {
    let running =
        state.running.clone().unwrap_or(RunInProgress { start: end, trigger: RunTrigger::Manual, slot: None });
    let latest = previous_run(&task.schedule, end, zone);
    let skipped =
        latest.filter(|latest| *latest > running.start && *latest > state.last_slot.unwrap_or(f64::NEG_INFINITY));
    let mut logged = run_of(&running, ended, end);
    let notes: Vec<String> = logged
        .note
        .iter()
        .cloned()
        .chain(skipped.map(|latest| plan_text::skipped_meanwhile(&time_text(latest, zone))))
        .collect();
    if !notes.is_empty() {
        logged.note = Some(notes.join(". "));
    }
    let mut outputs = state.outputs.clone();
    if let RunEnd::Done { output, .. } = ended {
        outputs.push(output.clone());
    }
    let rest = TaskState {
        last_slot: if skipped.is_some() { skipped } else { state.last_slot },
        runs: state.runs.clone(),
        outputs,
        running: None,
    };
    add_run(&rest, logged)
}

/// How a refusal of `task.run` is logged: as a skipped run when the connection was removed or cannot be reached, not
/// at all when the task is already running, and as a failed run otherwise.
#[must_use]
pub fn refused_run_status(code: &str) -> Option<RunStatus> {
    match code {
        "task.run/running" => None,
        "task.run/no-connection" | "task.run/not-connected" => Some(RunStatus::Skipped),
        _ => Some(RunStatus::Failed),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::due::{due_tasks, next_task_run};
    use crate::task::testing::{
        ROME, answers, app_state_with, at, cache_connection, connection, context_of, local, local_connection,
        step_texts, steps_json, task, tasks_with,
    };
    use datardo_shared::state::tasks::{RunProgress, Schedule, TaskFormat};

    fn nightly() -> ScheduledTask {
        task(|task| {
            task.schedule = Schedule::Daily { time: "02:00".to_owned() };
            task.keep = 0;
        })
    }

    fn first() -> f64 {
        at(&[2026, 11, 1, 2, 0, 0])
    }

    fn handled() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 10, 31, 2])), ..TaskState::default() }
    }

    fn run_at(scheduled: &ScheduledTask, now: f64, more: Json, state: TaskState) -> Outcome {
        let tasks = tasks_with(vec![scheduled.clone()], vec![(scheduled.id.as_str(), state)], vec![]);
        let mut given = json!({ "args": { "task": scheduled.id, "trigger": "schedule" } });
        if let (Some(fields), Some(more)) = (given.as_object_mut(), more.as_object()) {
            fields.extend(more.clone());
        }
        plan(&context_of("task.run", app_state_with(tasks), now), &answers(given)).unwrap()
    }

    fn written_step(outcome: &Outcome) -> Option<Json> {
        steps_json(outcome).into_iter().find(|step| step["kind"] == "file" && step["action"] == "write")
    }

    fn refusal_json(outcome: &Outcome) -> Json {
        serde_json::to_value(outcome).unwrap()
    }

    mod task_run {
        use super::*;

        #[test]
        fn writes_a_daily_backup_of_shop_named_by_the_default_pattern_with_a_number_when_the_name_exists() {
            let outcome = run_at(&nightly(), first(), json!({}), handled());
            assert_eq!(
                step_texts(&outcome),
                [
                    "start the run of \"Back up shop\"",
                    "write D:\\backups\\shop_2026-11-01_02-00-00.agz",
                    "record the run of \"Back up shop\"",
                ]
            );
            assert_eq!(
                written_step(&outcome).map(|step| step["content"].clone()),
                Some(json!({
                    "writer": "backup.create",
                    "args": { "task": "t-1", "connection": "c-local", "database": "shop", "collection": null, "format": "archive" },
                }))
            );
            let again = run_at(
                &nightly(),
                first(),
                json!({ "disk": { "taken": ["shop_2026-11-01_02-00-00.agz"] } }),
                handled(),
            );
            assert_eq!(
                written_step(&again).map(|step| step["path"].clone()),
                Some(json!("D:\\backups\\shop_2026-11-01_02-00-00_2.agz"))
            );
            let Outcome::Run { plan } = outcome else { panic!("not a plan") };
            assert_eq!((plan.danger, plan.publishes), (NO_DANGER, false));
        }

        #[test]
        fn exports_with_the_filter_and_the_projection_of_the_task() {
            let exported = task(|task| {
                task.kind = TaskKind::Export;
                task.collection = Some("orders".to_owned());
                task.format = TaskFormat::Jsonl;
                task.filter = Some("{ status: \"open\" }".to_owned());
                task.projection = Some("{ total: 1 }".to_owned());
            });
            assert_eq!(
                written_step(&run_at(&exported, at(&[2026, 11, 11, 2]), json!({}), handled()))
                    .map(|step| step["content"].clone()),
                Some(json!({
                    "writer": "transfer.export",
                    "args": {
                        "task": "t-1",
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "orders",
                        "format": "jsonl",
                        "filter": "{ status: \"open\" }",
                        "projection": "{ total: 1 }",
                        "batchSize": 1000,
                    },
                }))
            );
        }

        #[test]
        fn fails_without_writing_when_the_folder_does_not_exist() {
            assert_eq!(
                refusal_json(&run_at(&nightly(), first(), json!({ "disk": { "folder": "missing" } }), handled())),
                json!({
                    "kind": "refuse",
                    "code": "task.run/no-folder",
                    "message": "The folder D:\\backups doesn't exist (is the drive connected?)",
                })
            );
            assert_eq!(refused_run_status("task.run/no-folder"), Some(RunStatus::Failed));
        }

        #[test]
        fn refuses_an_export_without_a_collection() {
            let export = task(|task| {
                task.kind = TaskKind::Export;
                task.format = TaskFormat::Json;
            });
            assert_eq!(
                refusal_json(&run_at(&export, first(), json!({}), handled())),
                json!({
                    "kind": "refuse",
                    "code": "task.run/invalid",
                    "message": "An export needs a database and a collection.",
                })
            );
        }

        #[test]
        fn runs_a_disabled_task_once_with_run_now_logged_as_run_now_without_changing_its_next_run() {
            let disabled = ScheduledTask { enabled: false, ..nightly() };
            let now = at(&[2026, 11, 11, 15]);
            let tasks = tasks_with(vec![disabled], vec![("t-1", handled())], vec![]);
            let outcome = plan(
                &context_of("task.run", app_state_with(tasks), now),
                &answers(json!({ "args": { "task": "t-1" } })),
            )
            .unwrap();
            let step = &steps_json(&outcome)[0];
            assert_eq!(step["action"], "task.start-run");
            assert_eq!((&step["args"]["trigger"], &step["args"]["slot"]), (&json!("manual"), &Json::Null));
            let enabled = nightly();
            let before = next_task_run(&enabled, &handled(), &ROME);
            let started =
                started_run(&handled(), RunInProgress { start: now, trigger: RunTrigger::Manual, slot: None });
            let ended =
                finished_run(&enabled, &started, &RunEnd::Failed { error: "x".to_owned() }, now + 1000.0, &ROME);
            assert_eq!(next_task_run(&enabled, &ended, &ROME), before);
            assert_eq!((ended.runs[0].trigger, ended.runs[0].status), (RunTrigger::Manual, RunStatus::Failed));
        }

        #[test]
        fn says_a_task_is_already_running_and_starts_nothing() {
            let running = RunProgress { start: first(), trigger: RunTrigger::Schedule, progress: None };
            let tasks = tasks_with(vec![nightly()], vec![], vec![("t-1", running)]);
            let outcome = plan(
                &context_of("task.run", app_state_with(tasks), first()),
                &answers(json!({ "args": { "task": "t-1" } })),
            )
            .unwrap();
            assert_eq!(
                refusal_json(&outcome),
                json!({ "kind": "refuse", "code": "task.run/running", "message": "\"Back up shop\" is already running." })
            );
            assert_eq!(refused_run_status("task.run/running"), None);
        }

        #[test]
        fn skips_a_run_due_while_the_previous_one_is_still_going_and_says_so_on_the_running_one() {
            let hourly = task(|task| task.schedule = Schedule::Hours { every: 1, time: "00:00".to_owned() });
            let start = at(&[2026, 11, 11, 2]);
            let running = started_run(
                &TaskState { last_slot: Some(at(&[2026, 11, 11, 1])), ..TaskState::default() },
                RunInProgress { start, trigger: RunTrigger::Schedule, slot: Some(start) },
            );
            let progress = RunProgress { start, trigger: RunTrigger::Schedule, progress: None };
            let tasks = tasks_with(vec![hourly.clone()], vec![("t-1", running.clone())], vec![("t-1", progress)]);
            assert_eq!(due_tasks(&tasks, at(&[2026, 11, 11, 3, 1]), &ROME), []);
            let output = TaskOutput { path: "D:\\backups\\shop.agz".to_owned(), at: start, size: 10.0, folder: false };
            let done = RunEnd::Done { output: output.clone(), documents: 3.0, collections: None, note: None };
            let ended = finished_run(&hourly, &running, &done, at(&[2026, 11, 11, 3, 5]), &ROME);
            assert_eq!(
                ended.runs[0].note.as_deref(),
                Some("The run due at 03:00 was skipped: this one was still going")
            );
            assert_eq!(local(ended.last_slot), "2026-11-11 03:00");
            assert_eq!(ended.running, None);
            assert_eq!(ended.outputs, [output]);
        }

        #[test]
        fn logs_a_run_cut_short_by_a_quit_as_failed_at_the_next_run() {
            let cut = TaskState {
                running: Some(RunInProgress {
                    start: at(&[2026, 11, 10, 2]),
                    trigger: RunTrigger::Schedule,
                    slot: None,
                }),
                ..handled()
            };
            let started =
                started_run(&cut, RunInProgress { start: first(), trigger: RunTrigger::Schedule, slot: Some(first()) });
            assert_eq!(
                serde_json::to_value(&started.runs[0]).unwrap(),
                json!({
                    "start": at(&[2026, 11, 10, 2]) as i64,
                    "end": first() as i64,
                    "trigger": "schedule",
                    "status": "failed",
                    "error": "Interrupted: Datardo was closed during the run",
                })
            );
            assert_eq!(started.last_slot, Some(first()));
            assert_eq!(
                started.running,
                Some(RunInProgress { start: first(), trigger: RunTrigger::Schedule, slot: Some(first()) })
            );
        }

        #[test]
        fn skips_the_run_of_a_removed_connection_or_of_a_connection_that_cannot_be_reached() {
            let removed = ScheduledTask { connection: cache_connection().saved.id, ..nightly() };
            assert_eq!(
                refusal_json(&run_at(&removed, first(), json!({}), handled())),
                json!({ "kind": "refuse", "code": "task.run/no-connection", "message": "The connection was removed" })
            );
            assert_eq!(refused_run_status("task.run/no-connection"), Some(RunStatus::Skipped));
            assert_eq!(refused_run_status("task.run/not-connected"), Some(RunStatus::Skipped));
            let started = started_run(
                &handled(),
                RunInProgress { start: first(), trigger: RunTrigger::Schedule, slot: Some(first()) },
            );
            let skipped = RunEnd::Skipped { error: "Connection unavailable: connect ECONNREFUSED".to_owned() };
            let ended = finished_run(&nightly(), &started, &skipped, first() + 2000.0, &ROME);
            assert_eq!(ended.runs[0].status, RunStatus::Skipped);
            assert_eq!(ended.runs[0].error.as_deref(), Some("Connection unavailable: connect ECONNREFUSED"));
            assert_eq!(ended.last_slot, Some(first()));
        }

        #[test]
        fn runs_the_task_of_a_read_only_connection() {
            let read_only = connection("c-local", "Local", |connection| connection.saved.read_only = true);
            let tasks = tasks_with(vec![nightly()], vec![("t-1", handled())], vec![]);
            let mut state = app_state_with(tasks);
            state.connections.saved = vec![read_only];
            let outcome = plan(
                &context_of("task.run", state, first()),
                &answers(json!({ "args": { "task": "t-1", "trigger": "schedule" } })),
            )
            .unwrap();
            assert_eq!(
                written_step(&outcome).map(|step| step["path"].clone()),
                Some(json!("D:\\backups\\shop_2026-11-01_02-00-00.agz"))
            );
        }

        #[test]
        fn does_nothing_for_a_run_of_the_schedule_that_is_no_longer_due() {
            let state = TaskState { last_slot: Some(first()), ..handled() };
            assert_eq!(steps_json(&run_at(&nightly(), first(), json!({}), state)), Vec::<Json>::new());
            assert_eq!(
                steps_json(&run_at(&nightly(), at(&[2026, 11, 1, 1, 59]), json!({}), handled())),
                Vec::<Json>::new()
            );
        }

        #[test]
        fn deletes_the_outputs_beyond_keep_after_recording_the_new_one_and_goes_on_when_one_cannot_be_deleted() {
            let old = TaskOutput {
                path: "D:\\backups\\shop_old.agz".to_owned(),
                at: at(&[2026, 10, 31, 2]),
                size: 10.0,
                folder: false,
            };
            let keep_one = ScheduledTask { keep: 1, ..nightly() };
            let outcome = run_at(&keep_one, first(), json!({}), TaskState { outputs: vec![old], ..handled() });
            assert_eq!(
                step_texts(&outcome)[2..],
                [
                    "record the run of \"Back up shop\"",
                    "delete D:\\backups\\shop_old.agz",
                    "save the outputs of \"Back up shop\" without those deleted",
                ]
            );
            let steps = steps_json(&outcome);
            assert_eq!(
                (&steps[3]["kind"], &steps[3]["action"], &steps[3]["onFailure"]),
                (&json!("file"), &json!("delete"), &json!({ "kind": "go-on" }))
            );
            assert_eq!(steps[1].get("onFailure"), None);
        }

        #[test]
        fn writes_on_another_system_with_its_separator() {
            let elsewhere = ScheduledTask { folder: "/home/ada/backups/".to_owned(), ..nightly() };
            let tasks = tasks_with(vec![elsewhere], vec![("t-1", handled())], vec![]);
            let mut state = app_state_with(tasks);
            state.connections.saved = vec![local_connection()];
            let mut context = context_of("task.run", state, first());
            context.platform = Platform::Linux;
            let outcome =
                plan(&context, &answers(json!({ "args": { "task": "t-1", "trigger": "schedule" } }))).unwrap();
            assert_eq!(
                written_step(&outcome).map(|step| step["path"].clone()),
                Some(json!("/home/ada/backups/shop_2026-11-01_02-00-00.agz"))
            );
        }
    }
}
