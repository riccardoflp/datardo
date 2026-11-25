//! Ported from `src/features/window/single-instance.ts`
//! Feature: window.single-instance — starting Datardo while it already runs on the same data folder brings its window
//! to the front instead of opening a second Datardo. The second start quits before it creates a window or touches the
//! data folder.

use super::types::{app_step, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// Feature: window.single-instance — in the instance already running: `show the window`, then `bring the window to
/// the front`.
///
/// # Errors
/// None: it always plans.
pub fn plan(_context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(run(window_plan(
        "Show Datardo",
        vec![
            app_step("show the window", "window.show", Json::Null),
            app_step("bring the window to the front", "window.focus", Json::Null),
        ],
    )))
}

/// Feature: window.single-instance.
pub const SINGLE_INSTANCE: OperationFeature = OperationFeature { id: "window.single-instance", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_single_instance {
        use super::super::*;
        use crate::window::testing::{context_for, nothing, plan_of, started_with, step_texts};
        use datardo_shared::feature::Danger;

        #[test]
        fn shows_the_window_then_brings_it_to_the_front() {
            assert_eq!(
                step_texts(plan(&context_for("window.single-instance", nothing), &started_with(Json::Null)).unwrap()),
                vec!["show the window", "bring the window to the front"]
            );
        }

        #[test]
        fn asks_nothing_and_runs_at_once_so_that_an_open_confirmation_stays_open_and_unanswered() {
            let result =
                plan_of(plan(&context_for("window.single-instance", nothing), &started_with(Json::Null)).unwrap());
            assert_eq!(result.danger, Danger::None);
        }
    }
}
