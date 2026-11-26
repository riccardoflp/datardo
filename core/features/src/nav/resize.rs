//! Ported from `src/features/nav/resize.ts`
//! Feature: nav.resize. The gap between two islands is a handle: dragging it, double-clicking it or moving it with the
//! keyboard changes the width of the explorer or of the inspector island. The widths are remembered for the window;
//! what a narrow window shows of them is `nav.layout`'s, which never changes them.

use super::layout::{EXPLORER_MINIMUM, GAP_WIDTH, INSPECTOR_MINIMUM, MAIN_MINIMUM, RAIL_WIDTH, RIGHT_MARGIN};
use super::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Step, run};
use datardo_shared::js::{js_number_text, math_max as js_max, math_min as js_min, math_round};
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::nav::DEFAULT_ISLAND_WIDTHS;
use serde_json::json;

/// The two islands that can be resized.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResizedIsland {
    /// The explorer.
    Explorer,
    /// The inspector island.
    Inspector,
}

/// The widest the explorer can be, in px (Datardo's choice).
pub const EXPLORER_MAXIMUM: f64 = 480.0;
/// The widest the inspector island can be, in px (Datardo's choice).
pub const INSPECTOR_MAXIMUM: f64 = 640.0;
/// How far beyond its minimum an island is dragged before it hides, in px (Datardo's choice).
pub const HIDE_BEYOND_MINIMUM: f64 = 60.0;
/// How far `Left` and `Right` move a gap that has the focus, in px (Datardo's choice).
pub const KEY_STEP: f64 = 16.0;

/// The widths an island can take in a window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WidthLimits {
    /// The narrowest.
    pub minimum: f64,
    /// The widest.
    pub maximum: f64,
    /// Before the user changes it.
    pub default: f64,
}

/// What a drag leaves: the island hidden, or at a width within its limits.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DragResult {
    /// Hidden.
    Hidden,
    /// At this width.
    Width(f64),
}

/// The limits of an island in a window `window_width` px wide, where the other island takes `other_width` px when it
/// is shown, so that the main island is never left less than 480 px.
#[must_use]
pub fn width_limits(island: ResizedIsland, window_width: f64, other_width: Option<f64>) -> WidthLimits {
    let (minimum, maximum) = match island {
        ResizedIsland::Explorer => (EXPLORER_MINIMUM, EXPLORER_MAXIMUM),
        ResizedIsland::Inspector => (INSPECTOR_MINIMUM, INSPECTOR_MAXIMUM),
    };
    let other = other_width.map_or(0.0, |width| width + GAP_WIDTH);
    let room = window_width - RAIL_WIDTH - RIGHT_MARGIN - GAP_WIDTH - other - MAIN_MINIMUM;
    WidthLimits { minimum, maximum: js_max(minimum, js_min(maximum, room)), default: default_width(island) }
}

/// The width an island takes before the user changes it.
#[must_use]
pub fn default_width(island: ResizedIsland) -> f64 {
    match island {
        ResizedIsland::Explorer => DEFAULT_ISLAND_WIDTHS.explorer,
        ResizedIsland::Inspector => DEFAULT_ISLAND_WIDTHS.inspector,
    }
}

/// Where a drag to `width` leaves the island: hidden beyond 60 px under its minimum, else stopped at its limits.
#[must_use]
pub fn dragged(width: f64, limits: WidthLimits) -> DragResult {
    if width < limits.minimum - HIDE_BEYOND_MINIMUM {
        return DragResult::Hidden;
    }
    DragResult::Width(math_round(js_min(limits.maximum, js_max(limits.minimum, width))))
}

/// The width a key gives a gap that has the focus, or `None` for a key that does not move it; `direction` is `1` or
/// `-1`.
#[must_use]
pub fn key_width(key: &str, width: f64, limits: WidthLimits, direction: f64) -> Option<f64> {
    match key {
        "ArrowRight" => Some(js_min(limits.maximum, js_max(limits.minimum, width + KEY_STEP * direction))),
        "ArrowLeft" => Some(js_min(limits.maximum, js_max(limits.minimum, width - KEY_STEP * direction))),
        "Home" => Some(limits.minimum),
        "End" => Some(limits.maximum),
        "Enter" => Some(limits.default),
        _ => None,
    }
}

fn island_words(island: ResizedIsland) -> &'static str {
    match island {
        ResizedIsland::Explorer => "the explorer",
        ResizedIsland::Inspector => "the inspector island",
    }
}

fn width_step(island: ResizedIsland, width: f64) -> Step {
    let args = match island {
        ResizedIsland::Explorer => json!({ "explorer": js_number(width) }),
        ResizedIsland::Inspector => json!({ "inspector": js_number(width) }),
    };
    let words = format!("set the width of {} to {} px", island_words(island), js_number_text(width));
    app_step(&words, "nav.set-widths", args)
}

/// Sets the width of an island: `args` is `{ island, width, windowWidth?, otherWidth? }` for a drag or a key, the width
/// as dragged; or `{ reset: true }` for **Reset island widths**.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if args.get("reset") == Some(&Json::Bool(true)) {
        return Ok(run(app_plan(
            "Reset island widths",
            vec![
                width_step(ResizedIsland::Explorer, DEFAULT_ISLAND_WIDTHS.explorer),
                width_step(ResizedIsland::Inspector, DEFAULT_ISLAND_WIDTHS.inspector),
            ],
            Vec::new(),
        )));
    }
    let island = if args.get("island").and_then(Json::as_str) == Some("inspector") {
        ResizedIsland::Inspector
    } else {
        ResizedIsland::Explorer
    };
    let number = |name: &str| args.get(name).and_then(Json::as_f64);
    let width = number("width").unwrap_or_else(|| default_width(island));
    let limits = width_limits(island, number("windowWidth").unwrap_or(f64::INFINITY), number("otherWidth"));
    let title = match island {
        ResizedIsland::Explorer => "Resize the explorer",
        ResizedIsland::Inspector => "Resize the inspector island",
    };
    Ok(match dragged(width, limits) {
        DragResult::Hidden => {
            let action = match island {
                ResizedIsland::Explorer => "nav.set-explorer",
                ResizedIsland::Inspector => "nav.set-inspector",
            };
            let hide = app_step(&format!("hide {}", island_words(island)), action, json!({ "hidden": true }));
            run(app_plan(title, vec![width_step(island, limits.minimum), hide], Vec::new()))
        }
        DragResult::Width(width) => run(app_plan(title, vec![width_step(island, width)], Vec::new())),
    })
}

/// The feature, as the runner starts it.
pub const RESIZE: OperationFeature = OperationFeature { id: "nav.resize", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_resize {
        use super::super::*;
        use crate::nav::testing::{context, nav_with, outcome_json};
        use datardo_shared::feature::first_answers;

        fn explorer() -> WidthLimits {
            width_limits(ResizedIsland::Explorer, 1440.0, Some(360.0))
        }

        fn planned(args: Json) -> Json {
            outcome_json(&plan(&context(nav_with(), "nav.resize"), &first_answers(args)).unwrap())
        }

        #[test]
        fn dragging_the_explorer_s_gap_40_px_to_the_right_makes_it_320_px_wide() {
            assert_eq!(dragged(280.0 + 40.0, explorer()), DragResult::Width(320.0));
            let outcome = planned(json!({ "island": "explorer", "width": 320, "windowWidth": 1440 }));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(
                outcome["plan"]["steps"],
                json!([{
                    "kind": "app",
                    "text": "set the width of the explorer to 320 px",
                    "action": "nav.set-widths",
                    "args": { "explorer": 320 }
                }])
            );
        }

        #[test]
        fn cannot_drag_the_explorer_wider_than_480_px_nor_the_inspector_island_wider_than_640_px() {
            assert_eq!(dragged(900.0, width_limits(ResizedIsland::Explorer, 3000.0, None)), DragResult::Width(480.0));
            assert_eq!(dragged(900.0, width_limits(ResizedIsland::Inspector, 3000.0, None)), DragResult::Width(640.0));
        }

        #[test]
        fn in_a_window_1_280_px_wide_with_the_explorer_at_280_px_the_inspector_cannot_be_wider_than_448_px() {
            assert_eq!(width_limits(ResizedIsland::Inspector, 1280.0, Some(280.0)).maximum, 448.0);
            assert_eq!(
                dragged(600.0, width_limits(ResizedIsland::Inspector, 1280.0, Some(280.0))),
                DragResult::Width(448.0)
            );
        }

        #[test]
        fn dragging_the_explorer_s_gap_to_130_px_from_the_rail_hides_it_and_it_comes_back_200_px_wide() {
            assert_eq!(dragged(130.0, explorer()), DragResult::Hidden);
            assert_eq!(dragged(150.0, explorer()), DragResult::Width(200.0));
            let outcome = planned(json!({ "island": "explorer", "width": 130 }));
            assert_eq!(
                outcome["plan"]["steps"],
                json!([
                    {
                        "kind": "app",
                        "text": "set the width of the explorer to 200 px",
                        "action": "nav.set-widths",
                        "args": { "explorer": 200 }
                    },
                    { "kind": "app", "text": "hide the explorer", "action": "nav.set-explorer", "args": { "hidden": true } }
                ])
            );
        }

        #[test]
        fn a_double_click_on_the_inspector_s_gap_gives_it_360_px() {
            assert_eq!(
                key_width("Enter", 500.0, width_limits(ResizedIsland::Inspector, 1440.0, None), 1.0),
                Some(360.0)
            );
        }

        #[test]
        fn with_the_focus_on_the_explorer_s_gap_right_twice_widens_the_explorer_by_32_px() {
            let once = key_width("ArrowRight", 280.0, explorer(), 1.0).unwrap_or(0.0);
            assert_eq!(key_width("ArrowRight", once, explorer(), 1.0), Some(312.0));
            assert_eq!(key_width("Home", 300.0, explorer(), 1.0), Some(200.0));
            assert_eq!(key_width("End", 300.0, explorer(), 1.0), Some(explorer().maximum));
        }

        #[test]
        fn reset_island_widths_gives_280_px_and_360_px() {
            let outcome = planned(json!({ "reset": true }));
            assert_eq!(outcome["plan"]["title"], "Reset island widths");
            assert_eq!(outcome["plan"]["steps"][0]["text"], "set the width of the explorer to 280 px");
            assert_eq!(outcome["plan"]["steps"][0]["args"], json!({ "explorer": 280 }));
            assert_eq!(outcome["plan"]["steps"][1]["text"], "set the width of the inspector island to 360 px");
            assert_eq!(outcome["plan"]["steps"][1]["args"], json!({ "inspector": 360 }));
        }
    }
}
