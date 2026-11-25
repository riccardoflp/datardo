//! Ported from `src/features/task/retention.ts`
//! Feature: task.retention — after each successful run, deletes the older files or folders that this task wrote
//! beyond the number kept, and never anything else.
//!
//! An output is recognized by its recorded path and kind only: names, patterns and the content of the folder are
//! never looked at.

use super::text::plan_text;
use super::types::{DiskFacts, PathKind, app_step, argument_task, disk_of, nothing_to_do, state_of, tasks_of};
use datardo_shared::feature::{
    Answers, Context, Decided, FileAction, FileContent, FileStep, NO_DANGER, OnFailure, OperationFeature, Outcome,
    Plan, Step, Undo, run,
};
use datardo_shared::state::tasks::{ScheduledTask, TaskOutput, TaskState};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::HashSet;

/// The outputs retention deletes: all but the `keep` newest by the time of their run, of two at the same time the one
/// recorded later being newer; none when `keep` is 0.
#[must_use]
pub fn outputs_to_delete(outputs: &[TaskOutput], keep: u64) -> Vec<TaskOutput> {
    if keep == 0 {
        return Vec::new();
    }
    let mut newest_first: Vec<(usize, &TaskOutput)> = outputs.iter().enumerate().collect();
    newest_first.sort_by(|(first_order, first), (second_order, second)| {
        second.at.partial_cmp(&first.at).unwrap_or(Ordering::Equal).then(second_order.cmp(first_order))
    });
    let kept = usize::try_from(keep).unwrap_or(usize::MAX);
    newest_first.into_iter().skip(kept).map(|(_, output)| output.clone()).collect()
}

/// The writer of the main process that carries out a `delete` of retention (`FileStep.content`).
pub const RETENTION_WRITER: &str = "task.retention";

/// What retention does with the outputs it chose: those it deletes, and those it only drops from the list.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RetentionChoice {
    /// Deleted.
    pub deletes: Vec<TaskOutput>,
    /// No longer there, or now a folder where a file was recorded (or a file where a folder was): left alone.
    pub drops: Vec<TaskOutput>,
}

/// The outputs chosen by [`outputs_to_delete`], split by what the disk holds at their paths.
#[must_use]
pub fn retention_choice(outputs: &[TaskOutput], keep: u64, disk: &DiskFacts) -> RetentionChoice {
    let is_as_recorded = |output: &TaskOutput| {
        let kind = disk.at.as_ref().and_then(|at| at.get(&output.path));
        kind.is_none_or(|kind| *kind == if output.folder { PathKind::Folder } else { PathKind::File })
    };
    let (deletes, drops) = outputs_to_delete(outputs, keep).into_iter().partition(|output| is_as_recorded(output));
    RetentionChoice { deletes, drops }
}

/// The steps of retention: `delete <path>` for each output deleted, each going on when it fails (the path stays in the
/// list and is tried again after the next run), then the list of outputs saved without them. The main process drops
/// from the list each path of `deleted` that is no longer there, and every path of `dropped`.
#[must_use]
pub fn retention_steps(task: &ScheduledTask, choice: &RetentionChoice) -> Vec<Step> {
    if choice.deletes.is_empty() && choice.drops.is_empty() {
        return Vec::new();
    }
    let mut steps: Vec<Step> = choice
        .deletes
        .iter()
        .map(|output| {
            Step::File(FileStep {
                text: plan_text::delete(&output.path),
                on_failure: Some(OnFailure::GoOn),
                group: None,
                action: FileAction::Delete,
                path: output.path.clone(),
                // The main process deletes a recorded output only while it is still of the kind recorded: a folder
                // with everything in it, or a file.
                content: Some(FileContent {
                    writer: RETENTION_WRITER.to_owned(),
                    args: json!({ "task": task.id, "folder": output.folder }),
                }),
            })
        })
        .collect();
    let paths = |outputs: &[TaskOutput]| outputs.iter().map(|output| output.path.clone()).collect::<Vec<_>>();
    steps.push(app_step(
        "task.forget-outputs",
        json!({ "task": task.id, "deleted": paths(&choice.deletes), "dropped": paths(&choice.drops) }),
        plan_text::forget_outputs(&task.name),
    ));
    steps
}

/// A path that retention could not delete, and why.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeleteError {
    /// The path.
    pub path: String,
    /// Why.
    pub error: String,
}

/// What retention did, as the main process saw it once its steps ran.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RetentionResult {
    /// The paths it deleted.
    pub deleted: Vec<String>,
    /// The paths it dropped from the list without deleting them.
    pub dropped: Vec<String>,
    /// The paths it could not delete.
    pub errors: Vec<DeleteError>,
}

/// The state once retention ran: the outputs deleted or dropped are no longer in the list (one that could not be
/// deleted stays), and the newest run says `<n> old outputs deleted` and *Could not delete <path>: <error>*.
#[must_use]
pub fn after_retention(state: &TaskState, result: &RetentionResult) -> TaskState {
    let gone: HashSet<&str> = result.deleted.iter().chain(&result.dropped).map(String::as_str).collect();
    let outputs = state.outputs.iter().filter(|output| !gone.contains(output.path.as_str())).cloned().collect();
    let Some((newest, older)) = state.runs.split_first() else {
        return TaskState { outputs, ..state.clone() };
    };
    let notes: Vec<String> = newest
        .note
        .iter()
        .cloned()
        .chain(result.errors.iter().map(|each| plan_text::could_not_delete(&each.path, &each.error)))
        .collect();
    let mut run = newest.clone();
    if !result.deleted.is_empty() {
        #[allow(clippy::cast_precision_loss)]
        let deleted = result.deleted.len() as f64;
        run.deleted = Some(deleted);
    }
    if !notes.is_empty() {
        run.note = Some(notes.join(". "));
    }
    let runs = std::iter::once(run).chain(older.iter().cloned()).collect();
    TaskState { outputs, runs, ..state.clone() }
}

/// Feature: task.retention — `args.task` is the task; `answers.disk` what is at each output's path. The plan deletes
/// the outputs beyond **Keep** and saves the list without them; nothing to do with **Keep** at 0.
///
/// # Errors
/// None: every case is a plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(task) = argument_task(&context.state, answers) else {
        return Ok(nothing_to_do(plan_text::retention_title(""), plan_text::CANNOT_UNDO_RETENTION));
    };
    let state = state_of(tasks_of(&context.state), &task.id);
    let steps = retention_steps(task, &retention_choice(&state.outputs, task.keep, &disk_of(answers)));
    Ok(run(Plan {
        title: plan_text::retention_title(&task.name),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_RETENTION.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.retention.
pub const RETENTION: OperationFeature = OperationFeature { id: "task.retention", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::run::{RunEnd, finished_run, plan as run_plan, started_run};
    use crate::task::testing::{
        ROME, answers, app_state_with, at, context_of, step_texts, steps_json, task, tasks_with,
    };
    use datardo_shared::state::tasks::{RunInProgress, RunStatus, RunTrigger, TaskRun};
    use std::collections::BTreeMap;

    fn output(path: &str, time: f64, folder: bool) -> TaskOutput {
        TaskOutput { path: path.to_owned(), at: time, size: 1.0, folder }
    }

    fn outputs() -> Vec<TaskOutput> {
        [3, 1, 5, 2, 4].into_iter().map(|time| output(&format!("D:\\b\\{time}.agz"), f64::from(time), false)).collect()
    }

    fn paths(list: &[TaskOutput]) -> Vec<String> {
        let mut paths: Vec<String> = list.iter().map(|each| each.path.clone()).collect();
        paths.sort();
        paths
    }

    fn disk_at(entries: &[(&str, PathKind)]) -> DiskFacts {
        let at: BTreeMap<String, PathKind> = entries.iter().map(|(path, kind)| ((*path).to_owned(), *kind)).collect();
        DiskFacts { at: Some(at), ..DiskFacts::default() }
    }

    fn done(start: f64, end: f64, output: Option<&str>) -> TaskRun {
        TaskRun {
            start,
            end,
            trigger: RunTrigger::Schedule,
            status: RunStatus::Done,
            output: output.map(str::to_owned),
            size: None,
            documents: None,
            collections: None,
            error: None,
            note: None,
            deleted: None,
        }
    }

    mod task_retention {
        use super::*;

        #[test]
        fn deletes_all_but_the_newest_keep_by_the_time_of_their_run() {
            assert_eq!(paths(&outputs_to_delete(&outputs(), 3)), ["D:\\b\\1.agz", "D:\\b\\2.agz"]);
            assert_eq!(paths(&outputs_to_delete(&outputs(), 4)), ["D:\\b\\1.agz"]);
            assert_eq!(outputs_to_delete(&outputs(), 5), []);
            assert_eq!(outputs_to_delete(&outputs(), 0), []);
        }

        #[test]
        fn takes_of_two_outputs_of_the_same_time_the_one_recorded_later_as_newer() {
            let same = [output("first", 7.0, false), output("second", 7.0, false)];
            assert_eq!(outputs_to_delete(&same, 1), [same[0].clone()]);
        }

        #[test]
        fn deletes_the_first_archive_of_three_daily_runs_and_never_a_file_the_task_did_not_write() {
            let nightly = task(|task| task.keep = 2);
            let recorded: Vec<TaskOutput> = [1, 2]
                .into_iter()
                .map(|day| {
                    output(&format!("D:\\backups\\shop_2026-11-0{day}_02-00-00.agz"), at(&[2026, 11, day, 2]), false)
                })
                .collect();
            let state = TaskState { last_slot: Some(at(&[2026, 11, 2, 2])), outputs: recorded, ..TaskState::default() };
            let context = context_of(
                "task.run",
                app_state_with(tasks_with(vec![nightly], vec![("t-1", state)], vec![])),
                at(&[2026, 11, 3, 2]),
            );
            let outcome = run_plan(
                &context,
                &answers(json!({
                    "args": { "task": "t-1", "trigger": "schedule" },
                    "disk": { "taken": ["shop_2020-01-01_02-00-00.agz"] },
                })),
            )
            .unwrap();
            let deletes: Vec<String> = steps_json(&outcome)
                .into_iter()
                .filter(|step| step["kind"] == "file" && step["action"] == "delete")
                .map(|step| step["text"].as_str().unwrap_or_default().to_owned())
                .collect();
            assert_eq!(deletes, ["delete D:\\backups\\shop_2026-11-01_02-00-00.agz"]);
        }

        #[test]
        fn deletes_a_folder_backup_with_everything_in_it_and_keeps_the_newer_one_of_the_same_name() {
            let folders = [output("D:\\b\\shop-20261101", 1.0, true), output("D:\\b\\shop-20261101_2", 2.0, true)];
            let choice = retention_choice(&folders, 1, &disk_at(&[("D:\\b\\shop-20261101", PathKind::Folder)]));
            assert_eq!(choice, RetentionChoice { deletes: vec![folders[0].clone()], drops: vec![] });
        }

        #[test]
        fn leaves_alone_an_archive_replaced_by_a_folder_of_the_same_name_and_drops_it_from_the_list() {
            let recorded = [output("D:\\b\\old.agz", 1.0, false), output("D:\\b\\new.agz", 2.0, false)];
            let choice = retention_choice(&recorded, 1, &disk_at(&[("D:\\b\\old.agz", PathKind::Folder)]));
            assert_eq!(choice, RetentionChoice { deletes: vec![], drops: vec![recorded[0].clone()] });
            let steps = retention_steps(&task(|_| {}), &choice);
            assert_eq!(
                serde_json::to_value(&steps).unwrap(),
                json!([{
                    "kind": "app",
                    "action": "task.forget-outputs",
                    "args": { "task": "t-1", "deleted": [], "dropped": ["D:\\b\\old.agz"] },
                    "text": "save the outputs of \"Back up shop\" without those deleted",
                }])
            );
            let state = TaskState { outputs: recorded.to_vec(), ..TaskState::default() };
            let result = RetentionResult { dropped: vec!["D:\\b\\old.agz".to_owned()], ..RetentionResult::default() };
            assert_eq!(after_retention(&state, &result).outputs, [recorded[1].clone()]);
            let missing = retention_choice(&recorded, 1, &disk_at(&[("D:\\b\\old.agz", PathKind::Missing)]));
            assert_eq!(missing.drops, [recorded[0].clone()]);
        }

        #[test]
        fn reports_an_output_it_cannot_delete_and_deletes_it_after_a_later_run() {
            let held = output("D:\\b\\held.agz", 1.0, false);
            let newer = output("D:\\b\\newer.agz", 2.0, false);
            let state = TaskState {
                runs: vec![done(2.0, 3.0, Some(&newer.path))],
                outputs: vec![held.clone(), newer.clone()],
                ..TaskState::default()
            };
            let errors = vec![DeleteError { path: held.path.clone(), error: "EBUSY".to_owned() }];
            let after = after_retention(&state, &RetentionResult { errors, ..RetentionResult::default() });
            assert_eq!(after.outputs, [held.clone(), newer.clone()]);
            assert_eq!(after.runs[0].note.as_deref(), Some("Could not delete D:\\b\\held.agz: EBUSY"));
            let latest = output("D:\\b\\latest.agz", 3.0, false);
            let mut all = after.outputs.clone();
            all.push(latest);
            assert_eq!(outputs_to_delete(&all, 2), std::slice::from_ref(&held));
            let mut runs = vec![done(3.0, 4.0, None)];
            runs.extend(after.runs.iter().cloned());
            let deleted = after_retention(
                &TaskState { runs, ..after.clone() },
                &RetentionResult { deleted: vec![held.path.clone()], ..RetentionResult::default() },
            );
            assert_eq!(deleted.runs[0].deleted, Some(1.0));
            assert_eq!(deleted.outputs, [newer]);
        }

        #[test]
        fn deletes_nothing_after_a_failed_a_cancelled_or_a_skipped_run() {
            let nightly = task(|task| task.keep = 1);
            let state = TaskState {
                outputs: vec![output("D:\\b\\a.agz", 1.0, false), output("D:\\b\\b.agz", 2.0, false)],
                ..TaskState::default()
            };
            for ended in [
                RunEnd::Failed { error: "disk full".to_owned() },
                RunEnd::Cancelled,
                RunEnd::Skipped { error: "The connection was removed".to_owned() },
            ] {
                let started =
                    started_run(&state, RunInProgress { start: 5.0, trigger: RunTrigger::Manual, slot: None });
                let after = finished_run(&nightly, &started, &ended, 6.0, &ROME);
                assert_eq!(after.outputs, state.outputs);
            }
        }

        #[test]
        fn deletes_the_outputs_beyond_keep_when_started_on_a_task() {
            let nightly = task(|task| task.keep = 2);
            let state = TaskState { outputs: outputs(), ..TaskState::default() };
            let context = context_of(
                "task.retention",
                app_state_with(tasks_with(vec![nightly], vec![("t-1", state)], vec![])),
                at(&[2026, 11, 11]),
            );
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1" } }))).unwrap();
            assert_eq!(
                step_texts(&outcome),
                [
                    "delete D:\\b\\3.agz",
                    "delete D:\\b\\2.agz",
                    "delete D:\\b\\1.agz",
                    "save the outputs of \"Back up shop\" without those deleted",
                ]
            );
            let Outcome::Run { plan } = outcome else { panic!("not a plan") };
            assert_eq!(plan.danger, NO_DANGER);
        }
    }
}
