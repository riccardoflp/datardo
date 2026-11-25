//! Ported from `src/features/window/full-screen.ts`
//! Feature: window.full-screen — gives the window the whole display, without the taskbar or the Dock, and gives back
//! what it had when it leaves.

use super::text::window_text;
use super::types::{app_step, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::state::window::WindowState;
use serde_json::json;

/// The title of the command now: **Enter full screen**, or **Exit full screen** while in it.
#[must_use]
pub fn full_screen_title(window: &WindowState) -> &'static str {
    if window.full_screen { window_text::EXIT_FULL_SCREEN } else { window_text::ENTER_FULL_SCREEN }
}

/// Feature: window.full-screen — one app step: `enter full screen`, or `exit full screen` while the window is in it.
///
/// # Errors
/// None: it always plans.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let leaving = context.state.window.full_screen;
    let step = if leaving {
        app_step("exit full screen", "window.set-full-screen", json!({ "on": false }))
    } else {
        app_step("enter full screen", "window.set-full-screen", json!({ "on": true }))
    };
    Ok(run(window_plan(full_screen_title(&context.state.window), vec![step])))
}

/// Feature: window.full-screen.
pub const FULL_SCREEN: OperationFeature = OperationFeature { id: "window.full-screen", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_full_screen {
        use super::super::*;
        use crate::window::testing::{context_for, nothing, started_with, state_with, step_texts};
        use datardo_shared::feature::Platform;
        use datardo_shared::json::Json;

        #[test]
        fn enters_full_screen_or_exits_it_while_in_it() {
            assert_eq!(
                step_texts(plan(&context_for("window.full-screen", nothing), &started_with(Json::Null)).unwrap()),
                vec!["enter full screen"]
            );
            let in_it = context_for("window.full-screen", |state| state.window.full_screen = true);
            assert_eq!(step_texts(plan(&in_it, &started_with(Json::Null)).unwrap()), vec!["exit full screen"]);
        }

        #[test]
        fn is_listed_as_enter_full_screen_or_exit_full_screen_while_in_it() {
            assert_eq!(full_screen_title(&state_with(Platform::Windows, nothing).window), "Enter full screen");
            let in_it = state_with(Platform::Windows, |state| state.window.full_screen = true);
            assert_eq!(full_screen_title(&in_it.window), "Exit full screen");
        }
    }
}
