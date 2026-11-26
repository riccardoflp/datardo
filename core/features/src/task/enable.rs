//! Ported from `src/features/task/enable.ts`
//! Feature: task.enable — the switch of a task stops or starts its runs without deleting it.

use super::text::plan_text;
use super::types::{app_step, argument, argument_task, nothing_to_do};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::tasks::ScheduledTask;
use serde_json::json;

/// The task enabled or disabled at `now`. Enabling counts its runs from now, so the times that came while it was
/// disabled are neither run nor recorded as missed; disabling keeps when they counted from.
#[must_use]
pub fn with_enabled(task: &ScheduledTask, enabled: bool, now: f64) -> ScheduledTask {
    if task.enabled == enabled {
        return task.clone();
    }
    ScheduledTask { enabled, since: if enabled { now } else { task.since }, ..task.clone() }
}

/// Feature: task.enable — `args` is `{ task, enabled }`; without `enabled`, the switch turns the task the other way.
/// The plan: `enable the scheduled task "<name>"` or `disable the scheduled task "<name>"`. A run in progress goes on.
///
/// # Errors
/// None: every case is a plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(task) = argument_task(&context.state, answers) else {
        return Ok(nothing_to_do(plan_text::enable_title(""), plan_text::CANNOT_UNDO_ENABLE));
    };
    let enabled = argument(answers, "enabled").and_then(Json::as_bool).unwrap_or(!task.enabled);
    let title = if enabled { plan_text::enable_title(&task.name) } else { plan_text::disable_title(&task.name) };
    if enabled == task.enabled {
        return Ok(nothing_to_do(title, plan_text::CANNOT_UNDO_ENABLE));
    }
    let changed = with_enabled(task, enabled, context.now);
    Ok(run(Plan {
        title,
        steps: vec![app_step(
            "task.set-enabled",
            json!({ "task": task.id, "enabled": enabled, "since": js_number(changed.since) }),
            if enabled { plan_text::enable(&task.name) } else { plan_text::disable(&task.name) },
        )],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_ENABLE.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.enable.
pub const ENABLE: OperationFeature = OperationFeature { id: "task.enable", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::task::due::{Due, due_run, due_tasks};
    use crate::task::run::plan as run_plan;
    use crate::task::show::tests::page_without_connections;
    use crate::task::testing::{
        ROME, answers, app_state_with, at, context_of, step_texts, steps_json, task, tasks_with,
    };
    use crate::task::tray::keeps_running;
    use datardo_shared::state::settings::initial_settings_state;
    use datardo_shared::state::tasks::{RunProgress, RunTrigger, TaskState};

    fn nightly() -> ScheduledTask {
        task(|_| {})
    }

    fn disabled() -> ScheduledTask {
        ScheduledTask { enabled: false, ..nightly() }
    }

    fn thursday() -> f64 {
        at(&[2026, 11, 12, 10])
    }

    fn a_week_ago() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 11, 5, 2])), ..TaskState::default() }
    }

    mod task_enable {
        use super::*;

        #[test]
        fn greys_a_disabled_task_shows_no_next_run_and_does_not_run_it_at_its_time() {
            let page = page_without_connections(
                &tasks_with(vec![disabled()], vec![("t-1", a_week_ago())], vec![]),
                thursday(),
            );
            assert_match(
                &page.items[0],
                &json!({
                    "greyed": true,
                    "next": "—",
                    "enabled": { "on": false, "tooltip": "Disabled: click to enable", "element": "task.enable@list" },
                }),
            );
            assert_eq!(due_run(&disabled(), &a_week_ago(), at(&[2026, 11, 12, 2, 1]), &ROME), Due::None);
        }

        #[test]
        fn logs_no_missed_run_when_enabled_again_on_thursday_after_a_week_disabled() {
            let context =
                context_of("task.enable", app_state_with(tasks_with(vec![disabled()], vec![], vec![])), thursday());
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1", "enabled": true } }))).unwrap();
            assert_eq!(step_texts(&outcome), ["enable the scheduled task \"Back up shop\""]);
            let step = &steps_json(&outcome)[0];
            assert_eq!(step["action"], "task.set-enabled");
            assert_eq!(step["args"]["enabled"], true);
            assert_eq!(step["args"]["since"], js_number(thursday()));
            let enabled = with_enabled(&disabled(), true, thursday());
            let tasks = tasks_with(vec![enabled], vec![("t-1", a_week_ago())], vec![]);
            assert_eq!(due_tasks(&tasks, thursday() + 15_000.0, &ROME), []);
        }

        #[test]
        fn still_runs_a_disabled_task_with_run_now() {
            let context =
                context_of("task.run", app_state_with(tasks_with(vec![disabled()], vec![], vec![])), thursday());
            let outcome =
                run_plan(&context, &answers(json!({ "args": { "task": "t-1", "trigger": "manual" } }))).unwrap();
            assert_eq!(step_texts(&outcome)[1], "write D:\\backups\\shop_2026-11-12_10-00-00.agz");
        }

        #[test]
        fn lets_a_run_in_progress_finish_when_the_task_is_disabled() {
            let running = RunProgress { start: thursday(), trigger: RunTrigger::Schedule, progress: None };
            let tasks = tasks_with(vec![nightly()], vec![], vec![("t-1", running)]);
            let context = context_of("task.enable", app_state_with(tasks), thursday());
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1", "enabled": false } }))).unwrap();
            assert_eq!(step_texts(&outcome), ["disable the scheduled task \"Back up shop\""]);
            assert_eq!(steps_json(&outcome)[0]["args"]["since"], js_number(nightly().since));
        }

        #[test]
        fn turns_the_switch_the_other_way_without_an_answer_and_does_nothing_when_already_so() {
            let context =
                context_of("task.enable", app_state_with(tasks_with(vec![disabled()], vec![], vec![])), thursday());
            let outcome = plan(&context, &answers(json!({ "args": { "task": "t-1" } }))).unwrap();
            assert_eq!(step_texts(&outcome), ["enable the scheduled task \"Back up shop\""]);
            let context =
                context_of("task.enable", app_state_with(tasks_with(vec![nightly()], vec![], vec![])), thursday());
            let same = plan(&context, &answers(json!({ "args": { "task": "t-1", "enabled": true } }))).unwrap();
            assert_eq!(steps_json(&same), Vec::<Json>::new());
        }

        #[test]
        fn quits_on_closing_once_the_only_enabled_task_is_disabled_with_the_tray_setting_on() {
            let mut on = initial_settings_state();
            on.stored.insert("datardo.task.keepRunningInTray", json!(true));
            assert!(keeps_running(&on, &[nightly()]));
            assert!(!keeps_running(&on, &[with_enabled(&nightly(), false, thursday())]));
        }
    }
}
