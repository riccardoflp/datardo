//! Ported from `src/features/window/theme.ts`
//! Feature: window.theme. The colors of the window: dark, light, or as the system.

use super::frame::ThemeInUse;
use super::types::{setting_step, variant_of, window_plan};
use crate::settings::read::setting;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::state::settings::SettingsState;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The three choices of the setting `datardo.window.theme`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ThemeChoice {
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    /// The choice as the setting writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// The choice a text names, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "system" => Some(Self::System),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

/// The name of each choice, as the menus and the steps write it.
#[must_use]
pub fn theme_name(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::System => "Follow the system",
        ThemeChoice::Dark => "Dark",
        ThemeChoice::Light => "Light",
    }
}

/// The choice in use: the setting, read as `system` when it is none of the three.
#[must_use]
pub fn theme_choice(settings: &SettingsState) -> ThemeChoice {
    setting(settings, "datardo.window.theme")
        .ok()
        .and_then(|value| value.as_text().and_then(ThemeChoice::from_name))
        .unwrap_or(ThemeChoice::System)
}

/// The theme the window shows: the choice, or the system's colors when the choice is `system`.
#[must_use]
pub fn theme_in_use(choice: ThemeChoice, system_is_dark: bool) -> ThemeInUse {
    match choice {
        ThemeChoice::System if system_is_dark => ThemeInUse::Dark,
        ThemeChoice::System => ThemeInUse::Light,
        ThemeChoice::Dark => ThemeInUse::Dark,
        ThemeChoice::Light => ThemeInUse::Light,
    }
}

/// Feature: window.theme. One app step, `set the theme to Dark`, which writes `datardo.window.theme`; the window
/// follows the setting at once.
///
/// # Errors
/// Never.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(choice) = variant_of(answers, &["system", "dark", "light"]).and_then(ThemeChoice::from_name) else {
        return Ok(run(window_plan("Theme", vec![])));
    };
    let name = theme_name(choice);
    Ok(run(window_plan(
        &format!("Theme: {}", name.to_lowercase()),
        vec![setting_step(&format!("set the theme to {name}"), "datardo.window.theme", json!(choice.as_str()))],
    )))
}

/// Feature: window.theme, as the runner starts it.
pub const THEME: OperationFeature = OperationFeature { id: "window.theme", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::window::testing::{context_for, nothing, plan_of, started_with, step_texts};
    use datardo_shared::feature::{Danger, Step};

    fn plan_for(variant: &str) -> Outcome {
        plan(&context_for("window.theme", nothing), &started_with(json!(variant))).unwrap()
    }

    mod window_theme {
        use super::*;

        #[test]
        fn with_no_setting_follows_the_system_dark_on_a_dark_system_light_on_a_light_one() {
            let choice = theme_choice(&context_for("window.theme", nothing).state.settings);
            assert_eq!(choice, ThemeChoice::System);
            assert_eq!(theme_in_use(choice, true), ThemeInUse::Dark);
            assert_eq!(theme_in_use(choice, false), ThemeInUse::Light);
        }

        #[test]
        fn theme_light_writes_datardo_window_theme_as_light() {
            let result = plan_of(plan_for("light"));
            assert_eq!(result.steps.iter().map(Step::text).collect::<Vec<_>>(), ["set the theme to Light"]);
            let Some(Step::App(step)) = result.steps.first() else { panic!("Expected an app step") };
            assert_eq!(step.action, "settings.write");
            assert_eq!(step.args, json!({ "name": "datardo.window.theme", "value": "light" }));
            assert_eq!(result.danger, Danger::None);
        }

        #[test]
        fn names_the_steps_after_the_choices() {
            assert_eq!(step_texts(plan_for("system")), ["set the theme to Follow the system"]);
            assert_eq!(step_texts(plan_for("dark")), ["set the theme to Dark"]);
        }

        #[test]
        fn with_dark_a_light_system_changes_nothing() {
            assert_eq!(theme_in_use(ThemeChoice::Dark, false), ThemeInUse::Dark);
        }

        #[test]
        fn reads_a_value_that_is_none_of_the_three_blue_as_system() {
            let context = context_for("window.theme", |state| {
                state.settings.stored.insert("datardo.window.theme", json!("blue"));
            });
            assert_eq!(theme_choice(&context.state.settings), ThemeChoice::System);
        }
    }
}
