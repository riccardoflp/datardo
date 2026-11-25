//! Ported from `src/features/window/remember.ts`
//! Feature: window.remember — Datardo opens where it was closed, as large as it was, maximized if it was. Runs by
//! itself after the window moved or changed size, when it is maximized or restored, and when it closes.

use super::placement::Placement;
use super::types::{app_step, started_with, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::{Json, to_json};

/// How long after the window was last moved or resized its place is saved (Datardo's choice).
pub const REMEMBER_DELAY_MS: u64 = 500;

/// A placement from what the feature was started with, when it is one.
#[must_use]
pub fn placement_of(value: &Json) -> Option<Placement> {
    let record = value.as_object()?;
    let number = |name: &str| record.get(name).and_then(Json::as_f64).filter(|number| number.is_finite());
    let (left, top, width, height) = (number("left")?, number("top")?, number("width")?, number("height")?);
    let maximized = record.get("maximized").and_then(Json::as_bool)?;
    Some(Placement { left, top, width, height, maximized })
}

/// Feature: window.remember — one app step, `save the size and place of the window`: the left, top, width and height
/// the window has when it is not maximized, and whether it is maximized. Started with nothing usable, it saves nothing.
///
/// # Errors
/// None: it always plans.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let steps = placement_of(started_with(answers)).map_or_else(Vec::new, |placement| {
        vec![app_step("save the size and place of the window", "window.save-placement", to_json(&placement))]
    });
    Ok(run(window_plan("Remember the window", steps)))
}

/// Feature: window.remember.
pub const REMEMBER: OperationFeature = OperationFeature { id: "window.remember", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_remember {
        use super::super::*;
        use crate::window::placement::{Rectangle, placement};
        use crate::window::testing::{context_for, nothing, plan_of, started_with};
        use datardo_shared::feature::Danger;
        use serde_json::json;

        const DISPLAY: Rectangle = Rectangle { left: 0.0, top: 0.0, width: 1920.0, height: 1040.0 };

        /// The placement the plan saves, read back as the application reads `window.json`.
        fn save_and_reopen(saved: Json) -> Option<Placement> {
            let made = plan_of(plan(&context_for("window.remember", nothing), &started_with(saved)).unwrap());
            let step = to_json(made.steps.first()?);
            serde_json::from_value(step["args"].clone()).ok()
        }

        #[test]
        fn saves_the_size_and_place_of_the_window_in_one_app_step() {
            let outcome = plan(
                &context_for("window.remember", nothing),
                &started_with(json!({ "left": 200, "top": 100, "width": 1000, "height": 700, "maximized": false })),
            )
            .unwrap();
            let made = plan_of(outcome);
            assert_eq!(
                to_json(&made.steps),
                json!([{
                    "kind": "app",
                    "text": "save the size and place of the window",
                    "action": "window.save-placement",
                    "args": { "left": 200, "top": 100, "width": 1000, "height": 700, "maximized": false },
                }])
            );
            assert_eq!(made.danger, Danger::None);
            assert_eq!(REMEMBER_DELAY_MS, 500);
        }

        #[test]
        fn a_window_of_1_000_700_at_200_100_opens_again_1_000_700_at_200_100() {
            let again =
                save_and_reopen(json!({ "left": 200, "top": 100, "width": 1000, "height": 700, "maximized": false }));
            assert_eq!(
                placement(again.as_ref(), &[DISPLAY]),
                Placement { left: 200.0, top: 100.0, width: 1000.0, height: 700.0, maximized: false }
            );
        }

        #[test]
        fn a_maximized_window_opens_maximized_with_the_size_it_had_before_it_was_maximized() {
            let again =
                save_and_reopen(json!({ "left": 150, "top": 90, "width": 1100, "height": 720, "maximized": true }));
            assert_eq!(
                placement(again.as_ref(), &[DISPLAY]),
                Placement { left: 150.0, top: 90.0, width: 1100.0, height: 720.0, maximized: true }
            );
        }

        #[test]
        fn started_with_nothing_usable_saves_nothing() {
            let made =
                plan_of(plan(&context_for("window.remember", nothing), &started_with(json!({ "left": "x" }))).unwrap());
            assert!(made.steps.is_empty());
        }
    }
}
