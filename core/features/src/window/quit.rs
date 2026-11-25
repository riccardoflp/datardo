//! Ported from `src/features/window/quit.ts`
//! Feature: window.quit — quits, after asking about what would be lost: changes not saved, and work still in progress.

use super::text::window_text;
use super::types::{app_step, window_plan};
use datardo_shared::feature::{
    Answers, AppStep, Context, Danger, Decided, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::state::runner::Work;
use serde_json::json;
use std::cmp::Ordering;

/// How long Datardo waits for the cancelled work to stop before it ends (Datardo's choice).
pub const QUIT_WAIT_MS: u64 = 5000;

/// Whether an item of work is still in progress and is not the close or the quit itself.
#[must_use]
pub fn is_other_work_in_progress(item: &Work) -> bool {
    item.feature != "window.quit" && item.feature != "window.close" && item.error.is_none()
}

/// The work in progress a quit cancels, in the order it started; the quit itself and closing are not counted.
#[must_use]
pub fn work_to_cancel(work: &[Work]) -> Vec<&Work> {
    let mut found: Vec<&Work> = work.iter().filter(|item| is_other_work_in_progress(item)).collect();
    // A stable sort, as JavaScript's; a time that is not a number compares equal, as `NaN` does in the comparator.
    found.sort_by(|one, other| one.started.partial_cmp(&other.started).unwrap_or(Ordering::Equal));
    found
}

/// The plan of a quit, which `window.close` also returns when the window does not go to the tray. The questions about
/// unsaved changes of tabs (`tab.close`) come with the tabs, in M4.
#[must_use]
pub fn quit_plan(context: &Context) -> Plan {
    let cancels: Vec<AppStep> = work_to_cancel(&context.state.runner.work)
        .into_iter()
        .map(|work| app_step(&format!("cancel {}", work.title), "runner.cancel-work", json!({ "work": work.id })))
        .collect();
    let quit = app_step("quit Datardo", "window.quit", json!({ "waitMs": QUIT_WAIT_MS }));
    if cancels.is_empty() {
        return window_plan(window_text::QUIT_TITLE, vec![quit]);
    }
    Plan {
        title: window_text::QUIT_QUESTION.to_owned(),
        steps: cancels.into_iter().chain([quit]).map(Step::App).collect(),
        danger: Danger::Confirm {
            text: window_text::QUIT_CONFIRM_TEXT.to_owned(),
            button: window_text::QUIT_BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: "Quitting cannot be undone.".to_owned() },
        publishes: false,
        after: vec![],
    }
}

/// Feature: window.quit — one step `cancel <title of the work>` for each work in progress, in the order they started,
/// then `quit Datardo`; confirmed with **Quit Datardo?** and **Quit** when there is work to cancel, at once otherwise.
///
/// # Errors
/// None: it always plans.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(run(quit_plan(context)))
}

/// Feature: window.quit.
pub const QUIT: OperationFeature = OperationFeature { id: "window.quit", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_quit {
        use super::super::*;
        use crate::window::testing::{context_for, nothing, plan_of, started_with, step_texts, work};
        use datardo_shared::json::{Json, to_json};

        #[test]
        fn with_nothing_in_progress_quits_at_once_with_no_question() {
            let result = plan_of(plan(&context_for("window.quit", nothing), &started_with(Json::Null)).unwrap());
            assert_eq!(result.steps.iter().map(Step::text).collect::<Vec<_>>(), vec!["quit Datardo"]);
            assert_eq!(result.danger, Danger::None);
        }

        #[test]
        fn with_an_export_of_shop_orders_in_progress_confirms_quit_datardo_with_its_steps_and_the_button_quit() {
            let context = context_for("window.quit", |state| {
                state.runner.work = vec![work("w1", "transfer.export", "Export shop.orders", 10.0)];
            });
            let result = plan_of(plan(&context, &started_with(Json::Null)).unwrap());
            assert_eq!(result.title, "Quit Datardo?");
            assert_eq!(
                result.steps.iter().map(Step::text).collect::<Vec<_>>(),
                vec!["cancel Export shop.orders", "quit Datardo"]
            );
            assert_eq!(
                to_json(&result.danger),
                json!({
                    "kind": "confirm",
                    "text": "Work that is cancelled stops where it is: what it has already written stays.",
                    "button": "Quit",
                })
            );
            assert!(matches!(result.undo, Undo::Cannot { .. }));
        }

        #[test]
        fn cancels_the_work_in_the_order_it_started_and_waits_for_it_up_to_5_seconds() {
            let context = context_for("window.quit", |state| {
                state.runner.work = vec![
                    work("late", "transfer.export", "Backup shop", 30.0),
                    work("early", "transfer.export", "Export shop.orders", 10.0),
                ];
            });
            let result = plan_of(plan(&context, &started_with(Json::Null)).unwrap());
            assert_eq!(
                result.steps.iter().map(Step::text).collect::<Vec<_>>(),
                vec!["cancel Export shop.orders", "cancel Backup shop", "quit Datardo"]
            );
            let steps = to_json(&result.steps);
            assert_eq!(steps[0]["action"], "runner.cancel-work");
            assert_eq!(steps[0]["args"], json!({ "work": "early" }));
            assert_eq!(steps[2]["action"], "window.quit");
            assert_eq!(steps[2]["args"], json!({ "waitMs": QUIT_WAIT_MS }));
            assert_eq!(QUIT_WAIT_MS, 5000);
        }

        #[test]
        fn does_not_count_the_quit_itself_as_work_to_cancel() {
            let context = context_for("window.quit", |state| {
                state.runner.work = vec![work("q", "window.quit", "Quit Datardo", 1.0)];
            });
            assert_eq!(step_texts(plan(&context, &started_with(Json::Null)).unwrap()), vec!["quit Datardo"]);
        }
    }
}
