//! Ported from `src/features/task/cancel.ts`
//! Feature: task.cancel — stops the run of a task and deletes what it wrote so far.

use super::text::plan_text;
use super::types::{app_step, argument_task, is_running, nothing_to_do, tasks_of};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};
use datardo_shared::state::tasks::ScheduledTask;
use serde_json::json;

/// The step that stops a run: the run then deletes its incomplete output and is logged as `cancelled`.
#[must_use]
pub fn cancel_step(task: &ScheduledTask) -> Step {
    app_step("task.cancel-run", json!({ "task": task.id }), plan_text::cancel_run(&task.name))
}

/// Feature: task.cancel — `args.task` is the task: `cancel the run of "<name>"`, when it is running. A run that ended
/// meanwhile has nothing to cancel, and is logged as it ended. Retention does not run after a cancelled run, and no
/// notification is shown.
///
/// # Errors
/// None: every case is a plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let task = argument_task(&context.state, answers);
    let Some(task) = task.filter(|task| is_running(tasks_of(&context.state), &task.id)) else {
        let name = task.map(|task| task.name.as_str()).unwrap_or_default();
        return Ok(nothing_to_do(plan_text::cancel_title(name), plan_text::CANNOT_UNDO_CANCEL));
    };
    Ok(run(Plan {
        title: plan_text::cancel_title(&task.name),
        steps: vec![cancel_step(task)],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_CANCEL.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.cancel.
pub const CANCEL: OperationFeature = OperationFeature { id: "task.cancel", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::task::due::next_task_run;
    use crate::task::notify::{NotifyState, view};
    use crate::task::run::{RunEnd, finished_run, started_run};
    use crate::task::show::tests::page_without_connections;
    use crate::task::testing::{
        ROME, answers, app_state_with, at, context_of, step_texts, steps_json, task, tasks_with,
    };
    use datardo_shared::json::Json;
    use datardo_shared::state::tasks::{RunInProgress, RunProgress, RunTrigger, TaskOutput, TaskState};

    fn nightly() -> ScheduledTask {
        task(|task| task.notify_success = true)
    }

    fn start() -> f64 {
        at(&[2026, 11, 11, 2])
    }

    fn earlier() -> TaskOutput {
        TaskOutput {
            path: "D:\\backups\\shop_2026-11-10_02-00-00.agz".to_owned(),
            at: at(&[2026, 11, 10, 2]),
            size: 5.0,
            folder: false,
        }
    }

    fn before() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 11, 10, 2])), outputs: vec![earlier()], ..TaskState::default() }
    }

    fn running_state() -> TaskState {
        started_run(&before(), RunInProgress { start: start(), trigger: RunTrigger::Schedule, slot: Some(start()) })
    }

    mod task_cancel {
        use super::*;

        #[test]
        fn stops_the_run_of_a_running_task_with_one_step() {
            let running = RunProgress { start: start(), trigger: RunTrigger::Schedule, progress: None };
            let tasks = tasks_with(vec![nightly()], vec![], vec![("t-1", running)]);
            let context = context_of("task.cancel", app_state_with(tasks), start() + 1000.0);
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1" } }))).unwrap();
            assert_eq!(step_texts(&outcome), ["cancel the run of \"Back up shop\""]);
            let step = &steps_json(&outcome)[0];
            assert_eq!(
                (&step["kind"], &step["action"], &step["args"]),
                (&json!("app"), &json!("task.cancel-run"), &json!({ "task": "t-1" }))
            );
            let Outcome::Run { plan } = outcome else { panic!("not a plan") };
            assert_eq!(plan.danger, NO_DANGER);
        }

        #[test]
        fn logs_the_run_as_cancelled_notifies_nothing_and_keeps_the_outputs_of_earlier_runs() {
            let ended = finished_run(&nightly(), &running_state(), &RunEnd::Cancelled, start() + 2000.0, &ROME);
            assert_eq!(
                serde_json::to_value(&ended.runs[0]).unwrap(),
                json!({
                    "start": start() as i64,
                    "end": (start() + 2000.0) as i64,
                    "trigger": "schedule",
                    "status": "cancelled",
                    "error": "Cancelled: the incomplete output was deleted",
                })
            );
            assert_eq!(ended.outputs, [earlier()]);
            let notification = view(&NotifyState { task: &nightly(), run: &ended.runs[0], hidden: false });
            assert_eq!(notification, None);
        }

        #[test]
        fn leaves_the_next_run_as_it_was_and_offers_run_now_again() {
            let ended = finished_run(&nightly(), &running_state(), &RunEnd::Cancelled, start() + 2000.0, &ROME);
            assert_eq!(next_task_run(&nightly(), &ended, &ROME), Some(at(&[2026, 11, 12, 2])));
            let page =
                page_without_connections(&tasks_with(vec![nightly()], vec![("t-1", ended)], vec![]), start() + 3000.0);
            assert_match(
                &page.items[0].button,
                &json!({ "kind": "run", "label": "Run now", "element": "task.run@list" }),
            );
        }

        #[test]
        fn has_nothing_to_cancel_once_the_run_ended_which_stays_logged_as_done() {
            let context =
                context_of("task.cancel", app_state_with(tasks_with(vec![nightly()], vec![], vec![])), start());
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1" } }))).unwrap();
            assert_eq!(steps_json(&outcome), Vec::<Json>::new());
        }
    }
}
