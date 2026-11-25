//! Ported from `src/features/window/close.ts`
//! Feature: window.close — closing the window quits Datardo, unless scheduled tasks keep it running in the tray.
//! Closing quits on macOS too: Datardo has one window and its tabs live in it.

use super::quit::quit_plan;
use super::types::{app_step, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// Feature: window.close — when `task.tray` keeps Datardo running: `hide the window` and `show the tray icon`, asking
/// nothing. Otherwise the plan of `window.quit`, with its questions.
///
/// # Errors
/// None: it always plans.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    if context.state.window.close_keeps_running {
        return Ok(run(window_plan(
            "Close window",
            vec![
                app_step("hide the window", "window.hide", Json::Null),
                app_step("show the tray icon", "window.show-tray", Json::Null),
            ],
        )));
    }
    Ok(run(quit_plan(context)))
}

/// Feature: window.close.
pub const CLOSE: OperationFeature = OperationFeature { id: "window.close", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_close {
        use super::super::*;
        use crate::window::quit;
        use crate::window::testing::{context_for, context_on, nothing, plan_of, started_with, step_texts, work};
        use datardo_shared::feature::{Danger, Platform, Step};

        #[test]
        fn with_task_tray_keeping_datardo_running_hides_the_window_and_shows_the_tray_icon_asking_nothing() {
            let context = context_for("window.close", |state| state.window.close_keeps_running = true);
            let result = plan_of(plan(&context, &started_with(Json::Null)).unwrap());
            assert_eq!(
                result.steps.iter().map(Step::text).collect::<Vec<_>>(),
                vec!["hide the window", "show the tray icon"]
            );
            assert_eq!(result.danger, Danger::None);
        }

        #[test]
        fn without_it_does_exactly_what_quit_datardo_does() {
            assert_eq!(
                step_texts(plan(&context_for("window.close", nothing), &started_with(Json::Null)).unwrap()),
                vec!["quit Datardo"]
            );
            let busy = |state: &mut datardo_shared::state::AppState| {
                state.runner.work = vec![work("w", "transfer.export", "Export shop.orders", 1.0)];
            };
            assert_eq!(
                plan(&context_for("window.close", busy), &started_with(Json::Null)).unwrap(),
                quit::plan(&context_for("window.quit", busy), &started_with(Json::Null)).unwrap()
            );
        }

        #[test]
        fn quits_on_macos_too_when_no_scheduled_task_keeps_datardo_running() {
            let context = context_on("window.close", Platform::Macos, nothing);
            assert_eq!(step_texts(plan(&context, &started_with(Json::Null)).unwrap()), vec!["quit Datardo"]);
        }
    }
}
