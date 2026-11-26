//! Ported from `src/features/window/zoom.ts`
//! Feature: window.zoom. Makes everything in the window larger or smaller: zoom in, zoom out, reset the zoom.

use super::types::{setting_step, variant_of, window_plan};
use crate::settings::read::setting;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::js_number;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::text_units::js_number_text;

/// The three variants of the command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(missing_docs)]
pub enum ZoomVariant {
    In,
    Out,
    Reset,
}

impl ZoomVariant {
    /// The variant a text names, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "in" => Some(Self::In),
            "out" => Some(Self::Out),
            "reset" => Some(Self::Reset),
            _ => None,
        }
    }
}

/// The steps of the zoom, in percent (Datardo's choice: Chromium's own steps).
pub const ZOOM_STEPS: [f64; 11] = [50.0, 67.0, 75.0, 80.0, 90.0, 100.0, 110.0, 125.0, 150.0, 175.0, 200.0];

/// The zoom that is neither in nor out.
pub const ZOOM_RESET: f64 = 100.0;

/// The zoom in use, in percent: the setting, brought within 50 and 200.
#[must_use]
pub fn zoom_in_use(settings: &SettingsState) -> f64 {
    // The setting is declared, so it always has a value.
    setting(settings, "datardo.window.zoom").ok().and_then(|value| value.as_number()).unwrap_or(ZOOM_RESET)
}

/// The zoom a variant gives from `value`, or the same value at a limit.
#[must_use]
pub fn next_zoom(value: f64, variant: ZoomVariant) -> f64 {
    match variant {
        ZoomVariant::In => ZOOM_STEPS.iter().copied().find(|step| *step > value).unwrap_or(value),
        ZoomVariant::Out => ZOOM_STEPS.iter().rev().copied().find(|step| *step < value).unwrap_or(value),
        ZoomVariant::Reset => ZOOM_RESET,
    }
}

/// Whether a variant is offered at this zoom: **Zoom in** under 200%, **Zoom out** over 50%, **Reset** off 100%.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn is_zoom_offered(value: f64, variant: ZoomVariant) -> bool {
    next_zoom(value, variant) != value
}

/// Feature: window.zoom. One app step, `set the zoom to 125%`, which writes `datardo.window.zoom`. At a limit the plan
/// has no step, so the key does nothing.
///
/// # Errors
/// Never.
#[allow(clippy::float_cmp)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let variant = variant_of(answers, &["in", "out", "reset"]).and_then(ZoomVariant::from_name);
    let value = zoom_in_use(&context.state.settings);
    let next = variant.map_or(value, |variant| next_zoom(value, variant));
    let title = match variant {
        Some(ZoomVariant::In) => "Zoom in",
        Some(ZoomVariant::Out) => "Zoom out",
        _ => "Reset zoom",
    };
    if next == value {
        return Ok(run(window_plan(title, vec![])));
    }
    Ok(run(window_plan(
        title,
        vec![setting_step(
            &format!("set the zoom to {}%", js_number_text(next)),
            "datardo.window.zoom",
            js_number(next),
        )],
    )))
}

/// Feature: window.zoom, as the runner starts it.
pub const ZOOM: OperationFeature = OperationFeature { id: "window.zoom", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::window::testing::{context_for, plan_of, started_with, step_texts};
    use datardo_shared::feature::{Danger, Step, Undo};
    use datardo_shared::json::Json;
    use serde_json::json;

    fn context_at(value: Option<f64>) -> Context {
        context_for("window.zoom", |state| {
            if let Some(value) = value {
                state.settings.stored.insert("datardo.window.zoom", js_number(value));
            }
        })
    }

    fn zoom_from(value: Option<f64>, variant: &str) -> Vec<String> {
        step_texts(plan(&context_at(value), &started_with(json!(variant))).unwrap())
    }

    /// Presses the same variant again and again from a value, as the setting follows each step.
    fn presses(from: f64, variant: &str, times: usize) -> Vec<f64> {
        let mut seen = vec![];
        let mut value = from;
        for _ in 0..times {
            let result = plan_of(plan(&context_at(Some(value)), &started_with(json!(variant))).unwrap());
            if let Some(Step::App(step)) = result.steps.first() {
                value = step.args.get("value").and_then(Json::as_f64).unwrap();
            }
            seen.push(value);
        }
        seen
    }

    /// Whether Go to offers a variant of the zoom in this state (`window.app-menu` asks `is_zoom_offered`).
    fn offered(value: Option<f64>, variant: ZoomVariant) -> bool {
        is_zoom_offered(zoom_in_use(&context_at(value).state.settings), variant)
    }

    mod window_zoom {
        use super::*;

        #[test]
        fn from_100_ctrl_equals_gives_110_again_125_again_150_ctrl_0_gives_100() {
            assert_eq!(presses(100.0, "in", 3), [110.0, 125.0, 150.0]);
            assert_eq!(zoom_from(Some(150.0), "reset"), ["set the zoom to 100%"]);
        }

        #[test]
        fn from_100_ctrl_minus_gives_90_80_75_67_50_a_sixth_press_changes_nothing() {
            assert_eq!(presses(100.0, "out", 6), [90.0, 80.0, 75.0, 67.0, 50.0, 50.0]);
            assert!(zoom_from(Some(50.0), "out").is_empty());
        }

        #[test]
        fn with_datardo_window_zoom_set_to_120_zoom_in_gives_125_and_zoom_out_gives_110() {
            assert_eq!(zoom_from(Some(120.0), "in"), ["set the zoom to 125%"]);
            assert_eq!(zoom_from(Some(120.0), "out"), ["set the zoom to 110%"]);
        }

        #[test]
        fn writes_the_setting_datardo_window_zoom_with_no_danger_and_nothing_recorded() {
            let result = plan_of(plan(&context_at(None), &started_with(json!("in"))).unwrap());
            let Some(Step::App(step)) = result.steps.first() else { panic!("Expected an app step") };
            assert_eq!(step.action, "settings.write");
            assert_eq!(step.args, json!({ "name": "datardo.window.zoom", "value": 110 }));
            assert_eq!(result.danger, Danger::None);
            assert!(matches!(result.undo, Undo::Cannot { .. }));
        }

        #[test]
        fn at_200_go_to_does_not_offer_zoom_in() {
            assert!(!offered(Some(200.0), ZoomVariant::In));
            assert!(offered(Some(200.0), ZoomVariant::Out));
        }

        #[test]
        fn offers_reset_zoom_at_any_value_but_100_and_zoom_out_over_50_only() {
            assert!(!offered(None, ZoomVariant::Reset));
            assert!(!offered(Some(50.0), ZoomVariant::Out));
        }

        #[test]
        fn reads_a_value_outside_50_to_200_at_the_nearest_limit() {
            assert!(zoom_from(Some(500.0), "in").is_empty());
            assert_eq!(zoom_from(Some(500.0), "out"), ["set the zoom to 175%"]);
        }
    }
}
