//! Ported from `src/features/window/size.ts`
//! Feature: window.size — minimize, maximize and restore the window, for whoever uses the keyboard or Datardo's own
//! buttons on Linux.

use super::types::{app_step, variant_of, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::window::WindowState;
use serde::{Deserialize, Serialize};

/// The three variants of the command.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SizeVariant {
    Minimize,
    Maximize,
    Restore,
}

impl SizeVariant {
    fn of(text: &str) -> Option<Self> {
        match text {
            "minimize" => Some(Self::Minimize),
            "maximize" => Some(Self::Maximize),
            "restore" => Some(Self::Restore),
            _ => None,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Minimize => "Minimize window",
            Self::Maximize => "Maximize window",
            Self::Restore => "Restore window",
        }
    }
}

/// **Maximize window** while neither maximized nor in full screen, **Restore window** while maximized, **Minimize**
/// always.
#[must_use]
pub fn is_size_offered(window: &WindowState, variant: SizeVariant) -> bool {
    match variant {
        SizeVariant::Minimize => true,
        SizeVariant::Maximize => !window.maximized && !window.full_screen,
        SizeVariant::Restore => window.maximized,
    }
}

/// What a double click on the empty part of the top bar does: restore a maximized window, maximize another.
#[must_use]
pub fn toggled_size(window: &WindowState) -> SizeVariant {
    if window.maximized { SizeVariant::Restore } else { SizeVariant::Maximize }
}

/// Feature: window.size — one app step: `minimize the window`, `maximize the window` or `restore the window`.
///
/// # Errors
/// None: it always plans.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(variant) = variant_of(answers, &["minimize", "maximize", "restore"]).and_then(SizeVariant::of) else {
        return Ok(run(window_plan("Window size", vec![])));
    };
    let step = match variant {
        SizeVariant::Minimize => app_step("minimize the window", "window.minimize", Json::Null),
        SizeVariant::Maximize => app_step("maximize the window", "window.maximize", Json::Null),
        SizeVariant::Restore => app_step("restore the window", "window.restore", Json::Null),
    };
    Ok(run(window_plan(variant.title(), vec![step])))
}

/// Feature: window.size.
pub const SIZE: OperationFeature = OperationFeature { id: "window.size", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_size {
        use super::super::*;
        use crate::window::testing::{context_for, nothing, plan_of, started_with, state_with, step_texts};
        use datardo_shared::feature::{Danger, Platform};
        use datardo_shared::json::to_json;
        use serde_json::json;

        #[test]
        fn plans_one_app_step_for_each_variant() {
            let context = context_for("window.size", nothing);
            assert_eq!(
                step_texts(plan(&context, &started_with(json!("minimize"))).unwrap()),
                vec!["minimize the window"]
            );
            assert_eq!(
                step_texts(plan(&context, &started_with(json!("maximize"))).unwrap()),
                vec!["maximize the window"]
            );
            assert_eq!(
                step_texts(plan(&context, &started_with(json!("restore"))).unwrap()),
                vec!["restore the window"]
            );
        }

        #[test]
        fn runs_at_once_and_records_nothing() {
            let result = plan_of(plan(&context_for("window.size", nothing), &started_with(json!("minimize"))).unwrap());
            assert_eq!(result.danger, Danger::None);
            let step = to_json(&result.steps[0]);
            assert_eq!((step["kind"].clone(), step["action"].clone()), (json!("app"), json!("window.minimize")));
        }

        #[test]
        fn while_the_window_is_maximized_go_to_lists_restore_window_and_not_maximize_window() {
            let maximized = state_with(Platform::Windows, |state| state.window.maximized = true).window;
            assert!(is_size_offered(&maximized, SizeVariant::Restore));
            assert!(!is_size_offered(&maximized, SizeVariant::Maximize));
            assert!(is_size_offered(&maximized, SizeVariant::Minimize));
        }

        #[test]
        fn does_not_offer_maximize_window_in_full_screen() {
            let full = state_with(Platform::Windows, |state| state.window.full_screen = true).window;
            assert!(!is_size_offered(&full, SizeVariant::Maximize));
        }

        #[test]
        fn a_double_click_on_the_top_bar_maximizes_and_restores_a_maximized_window() {
            assert_eq!(toggled_size(&state_with(Platform::Windows, nothing).window), SizeVariant::Maximize);
            let maximized = state_with(Platform::Windows, |state| state.window.maximized = true).window;
            assert_eq!(toggled_size(&maximized), SizeVariant::Restore);
        }
    }
}
