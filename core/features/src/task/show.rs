//! Ported from `src/features/task/show.ts`
//! Feature: task.show — the Scheduled tasks page: the tasks with when they run, the next run and the last result,
//! and, for a task, its last 20 runs with what they wrote.

use super::text::page_text;
use super::types::arguments_of;
use crate::transfer::ask::choose_path::{PathAction, path_step};
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::js::{math_round, to_fixed};
use datardo_shared::json::Json;
use datardo_shared::state::tasks::TasksState;
use datardo_shared::text_units::js_number_text;

/// A size as the cards write it: `512 B`, `1.5 KB`, `12 MB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let shown = if value < 10.0 && unit > 0 { to_fixed(value, 1) } else { js_number_text(math_round(value)) };
    format!("{shown} {}", UNITS.get(unit).copied().unwrap_or("B"))
}

/// `1 task running`, `2 tasks running`, for the status line; empty when none runs.
#[must_use]
pub fn running_text(tasks: &TasksState) -> String {
    let count = tasks.running.len();
    // A count of tasks is far below 2⁵³, which `f64` holds exactly.
    if count == 0 { String::new() } else { page_text::tasks_running(count as f64) }
}

/// Feature: task.show — opening the page: no step; what follows shows the one **Scheduled tasks** tab of the app. With
/// `args.reveal`, the output of a run (a link of the page, **Reveal** of a notification) is shown in the system's file
/// manager instead (`transfer.reveal-path`).
///
/// # Errors
///
/// None: it always decides.
pub fn open_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let reveal = args.get("reveal").and_then(Json::as_str).filter(|reveal| !reveal.is_empty());
    Ok(run(Plan {
        title: page_text::TITLE.to_owned(),
        steps: reveal.map(|reveal| Step::App(path_step(PathAction::Reveal, reveal))).into_iter().collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: page_text::OPENS_NOTHING.to_owned() },
        publishes: false,
        after: if reveal.is_some() { Vec::new() } else { vec![After::Open { page: "tasks".to_owned(), at: None }] },
    }))
}

/// Feature: task.show, as the runner starts it.
pub const OPEN: OperationFeature = OperationFeature { id: "task.show", plan: open_plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::task::due::next_task_run;
    use crate::task::next_runs::when_text;
    use crate::task::testing::{ROME, app_state_with, at, context_of, task, tasks_with};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;
    use datardo_shared::state::tasks::{
        RunProgress, RunTrigger, Schedule, ScheduledTask, TaskState, TasksEvent, reduce_tasks, task_id,
    };
    use serde_json::{Value, json};

    fn handled() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 11, 10, 2])), ..TaskState::default() }
    }

    mod task_show {
        use super::*;

        #[test]
        fn says_the_next_run_today_tomorrow_or_with_its_date_and_none_for_a_disabled_task() {
            let wednesday = at(&[2026, 11, 11, 1]);
            let next = |scheduled: &ScheduledTask, state: &TaskState, now: f64| {
                next_task_run(scheduled, state, &ROME).map(|next| when_text(next, now, &ROME))
            };
            assert_eq!(next(&task(|_| {}), &handled(), wednesday).as_deref(), Some("today 02:00"));
            let today = TaskState { last_slot: Some(at(&[2026, 11, 11, 2])), ..handled() };
            assert_eq!(next(&task(|_| {}), &today, at(&[2026, 11, 11, 3])).as_deref(), Some("tomorrow 02:00"));
            let friday = task(|task| task.schedule = Schedule::Weekly { days: vec![5], time: "02:00".to_owned() });
            let last_friday = TaskState { last_slot: Some(at(&[2026, 11, 6, 2])), ..handled() };
            assert_eq!(next(&friday, &last_friday, wednesday).as_deref(), Some("Fri 13 Nov 02:00"));
            assert_eq!(next(&task(|task| task.enabled = false), &handled(), wednesday), None);
        }

        #[test]
        fn keeps_the_details_open_in_the_state_of_the_session_and_closes_them_on_a_second_toggle() {
            let toggled = TasksEvent::DetailsToggled { task: task_id("t-1") };
            let opened = reduce_tasks(tasks_with(vec![task(|_| {})], vec![], vec![]), &toggled);
            assert_eq!(opened.open, [task_id("t-1")]);
            let closed = reduce_tasks(opened, &toggled);
            assert!(closed.open.is_empty());
        }

        #[test]
        fn counts_the_tasks_running_for_the_status_line() {
            let progress = || RunProgress { start: 1.0, trigger: RunTrigger::Manual, progress: None };
            let mut one = tasks_with(vec![task(|_| {})], vec![], vec![("t-1", progress())]);
            assert_eq!(running_text(&one), "1 task running");
            one.running.insert("t-2", progress());
            assert_eq!(running_text(&one), "2 tasks running");
            assert_eq!(running_text(&tasks_with(vec![task(|_| {})], vec![], vec![])), "");
        }

        #[test]
        fn writes_sizes_as_the_cards_do() {
            assert_eq!(
                [size_text(512.0), size_text(1536.0), size_text(12.0 * 1024.0 * 1024.0)],
                ["512 B", "1.5 KB", "12 MB"]
            );
        }

        #[test]
        fn opens_the_one_scheduled_tasks_tab_and_reveals_the_output_of_a_run_in_the_file_manager() {
            let context =
                context_of("task.show", app_state_with(tasks_with(vec![], vec![], vec![])), at(&[2026, 11, 1]));
            let opened = to_json(&open_plan(&context, &first_answers(Value::Null)).unwrap());
            assert_match(
                &opened,
                &json!({ "kind": "run", "plan": { "steps": [], "after": [{ "kind": "open", "page": "tasks" }] } }),
            );
            let revealed =
                to_json(&open_plan(&context, &first_answers(json!({ "reveal": "D:\\backups\\shop.agz" }))).unwrap());
            assert_match(
                &revealed,
                &json!({
                    "kind": "run",
                    "plan": {
                        "steps": [{
                            "kind": "app", "action": "transfer.reveal-path", "args": { "path": "D:\\backups\\shop.agz" },
                        }],
                    },
                }),
            );
        }
    }
}
