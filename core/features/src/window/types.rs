//! Ported from `src/features/window/types.ts`
//! What the Operations of the window area share: the shape of their plans, which change only Datardo's own window and
//! data, and how they read what they were started with.

use super::text::window_text;
use datardo_shared::feature::{Answers, AppStep, NO_DANGER, Plan, Step, Undo, args_of};
use datardo_shared::json::Json;
use serde_json::json;

/// An app step: its text as the Log records it, the action the main process carries out, and its arguments (`null`
/// when it has none).
#[must_use]
pub fn app_step(text: &str, action: &str, args: Json) -> AppStep {
    AppStep { text: text.to_owned(), on_failure: None, group: None, action: action.to_owned(), args }
}

/// A plan of app steps that runs at once and is not recorded: nothing is written to a deployment.
#[must_use]
pub fn window_plan(title: &str, steps: Vec<AppStep>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(Step::App).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: window_text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: vec![],
    }
}

/// What the feature was started with: the variant of its command (`in`, `dark`) or the arguments of the intent.
#[must_use]
pub fn started_with(answers: &Answers) -> &Json {
    args_of(answers)
}

/// The variant a feature was started with, when it is one of `variants`.
#[must_use]
pub fn variant_of<'a>(answers: &Answers, variants: &[&'a str]) -> Option<&'a str> {
    let value = started_with(answers).as_str()?;
    variants.iter().find(|variant| **variant == value).copied()
}

/// The step that writes a setting, carried out by the settings area (`settings.write`).
#[must_use]
pub fn setting_step(text: &str, name: &str, value: Json) -> AppStep {
    app_step(text, "settings.write", json!({ "name": name, "value": value }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    #[test]
    fn writes_an_app_step_and_a_setting_step_as_typescript_does() {
        assert_eq!(
            to_json(&Step::App(app_step("hide the window", "window.hide", Json::Null))),
            json!({ "kind": "app", "text": "hide the window", "action": "window.hide", "args": null })
        );
        assert_eq!(
            to_json(&setting_step("set the theme to dark", "theme", json!("dark"))).get("args"),
            Some(&json!({ "name": "theme", "value": "dark" }))
        );
        assert_eq!(variant_of(&first_answers(json!("in")), &["in", "out"]), Some("in"));
        assert_eq!(variant_of(&first_answers(json!("up")), &["in", "out"]), None);
    }
}
