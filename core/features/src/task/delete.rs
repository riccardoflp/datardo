//! Ported from `src/features/task/delete.ts`
//! Feature: task.delete — deletes the task and its run log, and leaves the files it wrote.

use super::cancel::cancel_step;
use super::text::plan_text;
use super::types::{app_step, argument_task, is_running, nothing_to_do, tasks_of};
use datardo_shared::feature::{Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, run};
use serde_json::json;

/// Feature: task.delete — `args.task` is the task. The confirmation **Delete the scheduled task "<name>"?**, then
/// `cancel the run of "<name>"` when it runs, and `delete the scheduled task "<name>" and its run log`. Its list of
/// outputs goes with it: no later task deletes the files it wrote.
///
/// # Errors
/// None: every case is a plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(task) = argument_task(&context.state, answers) else {
        return Ok(nothing_to_do(plan_text::delete_question(""), plan_text::CANNOT_UNDO_DELETE));
    };
    let running = is_running(tasks_of(&context.state), &task.id);
    let mut steps = if running { vec![cancel_step(task)] } else { Vec::new() };
    steps.push(app_step("task.delete", json!({ "task": task.id }), plan_text::delete_task(&task.name)));
    Ok(run(Plan {
        title: plan_text::delete_question(&task.name),
        steps,
        danger: Danger::Confirm {
            text: plan_text::DELETE_TEXT.to_owned(),
            button: plan_text::DELETE_BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_DELETE.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.delete.
pub const DELETE: OperationFeature = OperationFeature { id: "task.delete", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::run::plan as run_plan;
    use crate::task::testing::{answers, app_state_with, at, context_of, step_texts, steps_json, task, tasks_with};
    use datardo_shared::json::Json;
    use datardo_shared::state::tasks::{RunProgress, RunTrigger, ScheduledTask, TaskOutput, TaskState, task_id};

    fn nightly() -> ScheduledTask {
        task(|task| task.keep = 1)
    }

    fn now() -> f64 {
        at(&[2026, 11, 11, 9])
    }

    mod task_delete {
        use super::*;

        #[test]
        fn confirms_then_deletes_the_task_and_its_run_log_and_no_file_it_wrote() {
            let output = TaskOutput { path: "D:\\backups\\shop.agz".to_owned(), at: 1.0, size: 1.0, folder: false };
            let state = TaskState { outputs: vec![output], ..TaskState::default() };
            let context = context_of(
                "task.delete",
                app_state_with(tasks_with(vec![nightly()], vec![("t-1", state)], vec![])),
                now(),
            );
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1" } }))).unwrap();
            let Outcome::Run { plan: made } = &outcome else { panic!("not a plan") };
            assert_eq!(made.title, "Delete the scheduled task \"Back up shop\"?");
            assert_eq!(
                serde_json::to_value(&made.danger).unwrap(),
                json!({
                    "kind": "confirm",
                    "text": "Its run log is deleted too. The backups and exports it wrote stay where they are.",
                    "button": "Delete",
                })
            );
            assert_eq!(step_texts(&outcome), ["delete the scheduled task \"Back up shop\" and its run log"]);
            assert!(!steps_json(&outcome).iter().any(|step| step["kind"] == "file"));
        }

        #[test]
        fn stops_the_run_of_a_task_that_runs_before_deleting_it() {
            let running = RunProgress { start: now(), trigger: RunTrigger::Manual, progress: None };
            let tasks = tasks_with(vec![nightly()], vec![], vec![("t-1", running)]);
            let outcome = plan(
                &context_of("task.delete", app_state_with(tasks), now()),
                &answers(json!({ "args": { "task": "t-1" } })),
            )
            .unwrap();
            assert_eq!(
                step_texts(&outcome),
                ["cancel the run of \"Back up shop\"", "delete the scheduled task \"Back up shop\" and its run log"]
            );
        }

        #[test]
        fn gives_a_new_task_with_the_same_name_folder_and_pattern_none_of_the_old_files_to_delete() {
            let again = ScheduledTask { id: task_id("t-2"), ..nightly() };
            let context = context_of("task.run", app_state_with(tasks_with(vec![again], vec![], vec![])), now());
            let outcome = run_plan(
                &context,
                &answers(json!({
                    "args": { "task": "t-2" },
                    "disk": { "taken": ["shop_2026-11-10_02-00-00.agz", "shop_2026-11-09_02-00-00.agz"] },
                })),
            )
            .unwrap();
            let deletes: Vec<Json> = steps_json(&outcome)
                .into_iter()
                .filter(|step| step["kind"] == "file" && step["action"] == "delete")
                .collect();
            assert_eq!(deletes, Vec::<Json>::new());
        }
    }
}
