//! Ported from `src/features/settings/change.ts`
//! Feature: settings.change. A change in the Settings page, saved at once: one app step that writes the setting, or
//! removes it from `settings.json` when the value is its default. Refused when `settings.validate` does not accept the
//! value, and when `settings.json` was written by a newer Datardo.

use super::read::settings_schema;
use super::text;
use super::types::{SettingValue, SettingsSchema};
use super::validate::{setting_from_text, setting_problem};
use datardo_shared::js::{js_number_text, json_text};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, args_of, refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The app action of the main process that writes one setting, `{ name, value }`; a value of `null` removes it.
pub const WRITE_SETTING_ACTION: &str = "settings.write";

/// What the feature is started with: the name of a setting and its new value (a field's text, or a switch's state).
#[derive(Clone, PartialEq, Debug)]
pub struct SettingChange {
    /// The full name of the setting.
    pub name: String,
    /// Its new value.
    pub value: Json,
}

/// Feature: settings.change. One step, `set datardo.undo.maxDays to 14`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(plan_change(&settings_schema(), context, answers))
}

/// The plan with a given schema, for the tests.
#[must_use]
pub fn plan_change(schema: &SettingsSchema, context: &Context, answers: &Answers) -> Outcome {
    let change = started_with(args_of(answers));
    if !context.state.settings.writable {
        return refuse("settings.change/newer-version", text::NEWER_VERSION);
    }
    let typed = match &change.value {
        Json::String(typed) => typed.clone(),
        value => json_text(value),
    };
    let problem = setting_problem(schema, &change.name, &typed);
    let value = setting_from_text(schema, &change.name, &typed);
    let (None, Some(value)) = (&problem, value) else {
        return refuse("settings.change/invalid", problem.unwrap_or_else(|| text::unknown(&change.name)));
    };
    let is_default = schema.properties.get(&change.name).is_some_and(|declaration| declaration.default == value);
    let stored = if is_default { Json::Null } else { value.to_json() };
    run(settings_plan(
        text::CHANGE_TITLE,
        vec![write_step(&text::set(&change.name, &value_text(&value)), &change.name, stored)],
    ))
}

/// What the feature was started with, from the intent's arguments.
fn started_with(args: &Json) -> SettingChange {
    let Json::Object(record) = args else {
        return SettingChange { name: String::new(), value: Json::Null };
    };
    SettingChange {
        name: record.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
        value: record.get("value").cloned().unwrap_or(Json::Null),
    }
}

/// A value as a step writes it: `14`, `dark`, `on`, `off`.
#[must_use]
pub fn value_text(value: &SettingValue) -> String {
    match value {
        SettingValue::Boolean(true) => text::ON.to_owned(),
        SettingValue::Boolean(false) => text::OFF.to_owned(),
        SettingValue::Number(value) => js_number_text(*value),
        SettingValue::Text(value) => value.clone(),
    }
}

/// The app step that writes one setting, or removes it when `value` is `null`.
#[must_use]
pub fn write_step(text: &str, name: &str, value: Json) -> AppStep {
    AppStep {
        text: text.to_owned(),
        on_failure: None,
        group: None,
        action: WRITE_SETTING_ACTION.to_owned(),
        args: json!({ "name": name, "value": value }),
    }
}

/// A plan of the settings area: nothing is written to a deployment, and nothing goes in the undo history.
#[must_use]
pub fn settings_plan(title: &str, steps: Vec<AppStep>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(Step::App).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use datardo_shared::feature::{Danger, Platform, StartedBy, first_answers};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::state::initial_state;
    use datardo_shared::state::settings::SettingsState;
    use datardo_shared::target::Target;
    use std::sync::Arc;

    /// The context of a feature of the settings area, with these settings.
    pub(in crate::settings) fn context(settings: SettingsState) -> Context {
        let mut state = initial_state();
        state.settings = settings;
        Context {
            feature: FeatureId::from("settings.change"),
            now: 0.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// The plan of a run.
    #[allow(clippy::panic, reason = "a test fails on another outcome")]
    pub(in crate::settings) fn plan_of(outcome: Outcome) -> Plan {
        match outcome {
            Outcome::Run { plan } => *plan,
            other => panic!("Expected a plan, not {other:?}."),
        }
    }

    fn writable() -> SettingsState {
        SettingsState::default()
    }

    fn change(name: &str, value: Json) -> Outcome {
        plan_change(&settings_schema(), &context(writable()), &first_answers(json!({ "name": name, "value": value })))
    }

    fn step_json(plan: &Plan) -> Json {
        serde_json::to_value(&plan.steps).unwrap_or_default()
    }

    mod settings_change {
        use super::*;

        #[test]
        fn is_one_app_step_set_datardo_undo_max_days_to_14() {
            let plan = plan_of(change("datardo.undo.maxDays", json!("14")));
            assert_eq!(plan.danger, Danger::None);
            assert_eq!(
                step_json(&plan),
                json!([{
                    "kind": "app",
                    "action": "settings.write",
                    "args": { "name": "datardo.undo.maxDays", "value": 14 },
                    "text": "set datardo.undo.maxDays to 14",
                }])
            );
        }

        #[test]
        fn writes_datardo_undo_enabled_false_when_keep_the_undo_history_is_turned_off() {
            let plan = plan_of(change("datardo.undo.enabled", json!(false)));
            let steps = step_json(&plan);
            assert_eq!(steps[0]["args"], json!({ "name": "datardo.undo.enabled", "value": false }));
            assert_eq!(steps[0]["text"], json!("set datardo.undo.enabled to off"));
        }

        #[test]
        fn refuses_a_value_settings_validate_does_not_accept_with_its_message() {
            assert_eq!(
                change("datardo.window.zoom", json!("0")),
                refuse("settings.change/invalid", "Enter a whole number from 50 to 200.")
            );
        }

        #[test]
        fn removes_a_setting_set_back_to_its_default_by_hand() {
            let plan = plan_of(change("datardo.undo.maxDays", json!("7")));
            assert_eq!(step_json(&plan)[0]["args"], json!({ "name": "datardo.undo.maxDays", "value": null }));
        }

        #[test]
        fn refuses_a_change_when_settings_json_was_written_by_a_newer_version() {
            let outcome = plan_change(
                &settings_schema(),
                &context(SettingsState { writable: false, ..SettingsState::default() }),
                &first_answers(json!({ "name": "datardo.undo.maxDays", "value": "14" })),
            );
            assert!(
                matches!(outcome, Outcome::Refuse { code, .. } if code.as_str() == "settings.change/newer-version")
            );
        }
    }
}
