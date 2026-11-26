//! Ported from `src/features/task/missed.ts`
//! Feature: task.missed — a run whose time came while Datardo was closed, or the computer was asleep: recorded as
//! missed, or run once late when the task says so.

use super::due::{Due, add_run, due_run, js_max};
use super::local_time::zone_of;
use super::run::run_plan;
use super::text::plan_text;
use super::types::{app_step, argument_task, disk_of, nothing_to_do, state_of, tasks_of};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};
use datardo_shared::json::js_number;
use datardo_shared::state::tasks::{RunStatus, RunTrigger, TaskRun, TaskState};
use serde_json::json;

/// The state once the missed run of `slot` is recorded: the time handled, and the run `missed` in the log.
#[must_use]
pub fn record_missed(state: &TaskState, slot: f64) -> TaskState {
    let handled = TaskState { last_slot: Some(js_max(slot, state.last_slot.unwrap_or(slot))), ..state.clone() };
    add_run(
        &handled,
        TaskRun {
            start: slot,
            end: slot,
            trigger: RunTrigger::Schedule,
            status: RunStatus::Missed,
            output: None,
            size: None,
            documents: None,
            collections: None,
            error: Some(plan_text::MISSED.to_owned()),
            note: None,
            deleted: None,
        },
    )
}

/// Feature: task.missed — `args.task` is the task. When its run is still missed: `record the missed run of "<name>"`,
/// or, with **Run a missed run when Datardo starts**, the plan of `task.run` logged as `missed, run late`. Nothing is
/// notified for a run recorded as missed. `answers.zone` (or `args.zone`) is the local time zone ([`zone_of`]).
///
/// # Errors
/// None: every case is a plan or a refusal.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(task) = argument_task(&context.state, answers) else {
        return Ok(nothing_to_do(plan_text::missed_title(""), plan_text::CANNOT_UNDO_MISSED));
    };
    let zone = zone_of(answers);
    let Due::Missed { slot } = due_run(task, state_of(tasks_of(&context.state), &task.id), context.now, &zone) else {
        return Ok(nothing_to_do(plan_text::missed_title(&task.name), plan_text::CANNOT_UNDO_MISSED));
    };
    if task.run_missed {
        return Ok(run_plan(context, task, RunTrigger::Missed, &disk_of(answers), &zone));
    }
    Ok(run(Plan {
        title: plan_text::missed_title(&task.name),
        steps: vec![app_step(
            "task.record-missed",
            json!({ "task": task.id, "slot": js_number(slot) }),
            plan_text::record_missed(&task.name),
        )],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_MISSED.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.missed.
pub const MISSED: OperationFeature = OperationFeature { id: "task.missed", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::due::{DueFeature, DueTask, due_tasks};
    use crate::task::notify::{NotifyState, view};
    use crate::task::show::tests::page_without_connections;
    use crate::task::testing::{
        ROME, answers, app_state_with, at, context_of, step_texts, steps_json, task, tasks_with,
    };
    use datardo_shared::json::Json;
    use datardo_shared::state::tasks::{RunStatus, RunTrigger, TaskRun, TasksState};
    use datardo_shared::state::tasks::{Schedule, ScheduledTask, task_id};

    fn daily() -> ScheduledTask {
        task(|task| task.schedule = Schedule::Daily { time: "02:30".to_owned() })
    }

    /// Closed since Sunday 8 November 2026 after its run.
    fn sunday() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 11, 8, 2, 30])), ..TaskState::default() }
    }

    fn wednesday() -> f64 {
        at(&[2026, 11, 11, 9])
    }

    fn missed_plan(scheduled: &ScheduledTask, state: TaskState, now: f64) -> Outcome {
        let tasks = tasks_with(vec![scheduled.clone()], vec![(scheduled.id.as_str(), state)], vec![]);
        plan(
            &context_of("task.missed", app_state_with(tasks), now),
            &answers(json!({ "args": { "task": scheduled.id } })),
        )
        .unwrap()
    }

    fn due(feature: DueFeature, slot: f64) -> DueTask {
        DueTask { task: task_id("t-1"), feature, slot }
    }

    mod task_missed {
        use super::*;

        #[test]
        fn records_one_missed_run_for_wednesday_02_30_and_notifies_nothing() {
            let outcome = missed_plan(&daily(), sunday(), wednesday());
            assert_eq!(step_texts(&outcome), ["record the missed run of \"Back up shop\""]);
            let step = &steps_json(&outcome)[0];
            assert_eq!(step["action"], "task.record-missed");
            assert_eq!(step["args"]["slot"], js_number(at(&[2026, 11, 11, 2, 30])));
            let recorded = record_missed(&sunday(), at(&[2026, 11, 11, 2, 30]));
            assert_eq!(
                serde_json::to_value(&recorded.runs).unwrap(),
                json!([{
                    "start": at(&[2026, 11, 11, 2, 30]) as i64,
                    "end": at(&[2026, 11, 11, 2, 30]) as i64,
                    "trigger": "schedule",
                    "status": "missed",
                    "error": "Datardo wasn't running (or the computer was asleep) at that time",
                }])
            );
            assert_eq!(recorded.last_slot, Some(at(&[2026, 11, 11, 2, 30])));
            let notification = view(&NotifyState { task: &daily(), run: &recorded.runs[0], hidden: false });
            let again = missed_plan(&daily(), recorded, wednesday() + 15_000.0);
            assert!(matches!(&again, Outcome::Run { .. }));
            assert_eq!(steps_json(&again), Vec::<Json>::new());
            assert_eq!(notification, None);
        }

        #[test]
        fn runs_once_instead_with_run_a_missed_run_when_datardo_starts_logged_as_missed_run_late() {
            let late = ScheduledTask { run_missed: true, ..daily() };
            let outcome = missed_plan(&late, sunday(), wednesday());
            let step = &steps_json(&outcome)[0];
            assert_eq!(step["action"], "task.start-run");
            assert_eq!(
                (&step["args"]["trigger"], &step["args"]["slot"]),
                (&json!("missed"), &js_number(at(&[2026, 11, 11, 2, 30])))
            );
            assert_eq!(step_texts(&outcome)[1], "write D:\\backups\\shop_2026-11-11_09-00-00.agz");
            let ran = TaskRun {
                start: wednesday(),
                end: wednesday() + 5000.0,
                trigger: RunTrigger::Missed,
                status: RunStatus::Done,
                output: None,
                size: Some(1.0),
                documents: Some(1.0),
                collections: None,
                error: None,
                note: None,
                deleted: None,
            };
            let state = TaskState { runs: vec![ran], ..sunday() };
            let tasks =
                TasksState { open: vec![late.id.clone()], ..tasks_with(vec![late], vec![("t-1", state)], vec![]) };
            let shown = page_without_connections(&tasks, wednesday());
            assert_eq!(shown.items[0].details.as_ref().unwrap().runs[0].how, "missed, run late");
        }

        #[test]
        fn runs_a_run_found_less_than_5_minutes_late_as_a_scheduled_run() {
            let tasks = tasks_with(vec![daily()], vec![("t-1", sunday())], vec![]);
            assert_eq!(
                due_tasks(&tasks, at(&[2026, 11, 11, 2, 34]), &ROME),
                [due(DueFeature::Run, at(&[2026, 11, 11, 2, 30]))]
            );
            assert_eq!(steps_json(&missed_plan(&daily(), sunday(), at(&[2026, 11, 11, 2, 34]))), Vec::<Json>::new());
        }

        #[test]
        fn has_no_missed_run_for_a_task_created_enabled_or_rescheduled_after_its_time() {
            let recent = ScheduledTask { since: at(&[2026, 11, 11, 3]), ..daily() };
            assert_eq!(steps_json(&missed_plan(&recent, sunday(), wednesday())), Vec::<Json>::new());
            assert_eq!(due_tasks(&tasks_with(vec![recent], vec![("t-1", sunday())], vec![]), wednesday(), &ROME), []);
        }

        #[test]
        fn records_the_run_of_a_computer_that_slept_from_01_00_to_08_00_as_missed_at_the_first_check() {
            let before = TaskState { last_slot: Some(at(&[2026, 11, 10, 2, 30])), ..TaskState::default() };
            assert_eq!(
                due_tasks(
                    &tasks_with(vec![daily()], vec![("t-1", before)], vec![]),
                    at(&[2026, 11, 11, 8, 0, 15]),
                    &ROME
                ),
                [due(DueFeature::Missed, at(&[2026, 11, 11, 2, 30]))]
            );
        }
    }
}
