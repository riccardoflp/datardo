//! Ported from `src/features/settings/reset.ts`
//! Feature: settings.reset. Puts a setting back to its default, or all of them after a confirmation that lists the
//! values that are lost. Connections, pins, saved queries and the undo history are not touched: they are not settings.

use super::change::{settings_plan, value_text, write_step};
use super::read::{setting_value, settings_schema};
use super::text;
use super::types::{SettingValue, SettingsSchema};
use datardo_shared::feature::{Answers, Context, Danger, Decided, Outcome, Undo, args_of, refuse, run};
use datardo_shared::json::Json;
use datardo_shared::state::settings::SettingsState;

/// Feature: settings.reset. One step for each setting, `reset datardo.undo.maxDays to 7`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    plan_reset(&settings_schema(), context, answers)
}

/// The plan with a given schema, for the tests.
///
/// # Errors
/// Never: every setting listed is declared.
pub fn plan_reset(schema: &SettingsSchema, context: &Context, answers: &Answers) -> Decided<Outcome> {
    if !context.state.settings.writable {
        return Ok(refuse("settings.reset/newer-version", text::NEWER_VERSION));
    }
    if let Some(name) = args_of(answers).get("name").and_then(Json::as_str) {
        let value = schema.properties.get(name).map(|declaration| value_text(&declaration.default)).unwrap_or_default();
        return Ok(run(settings_plan(
            text::RESET_ONE_TITLE,
            vec![write_step(&text::reset_to(name, &value), name, Json::Null)],
        )));
    }
    reset_all(schema, &context.state.settings)
}

fn reset_all(schema: &SettingsSchema, settings: &SettingsState) -> Decided<Outcome> {
    let names = changed_settings(schema, settings);
    let default_of = |name: &str| {
        schema
            .properties
            .get(name)
            .map_or_else(|| SettingValue::Text(String::new()), |declaration| declaration.default.clone())
    };
    let steps: Vec<_> = names
        .iter()
        .map(|name| write_step(&text::reset_to(name, &value_text(&default_of(name))), name, Json::Null))
        .collect();
    let values = names
        .iter()
        .map(|name| {
            let title = schema.properties.get(name).map_or(name.as_str(), |declaration| declaration.title.as_str());
            Ok(text::value_now(title, &value_text(&setting_value(schema, &settings.stored, name)?)))
        })
        .collect::<Decided<Vec<String>>>()?;
    let count = steps.len();
    let plan = settings_plan(text::RESET_ALL_TITLE, steps);
    if count == 0 {
        return Ok(run(plan));
    }
    let question = std::iter::once(text::RESET_ALL_QUESTION.to_owned()).chain(values).collect::<Vec<_>>().join("\n");
    #[allow(clippy::cast_precision_loss)]
    let touches = text::settings_count(count as f64);
    Ok(run(datardo_shared::feature::Plan {
        danger: Danger::Confirm { text: question, button: text::RESET_ALL_BUTTON.to_owned() },
        touches: Some(touches),
        undo: Undo::Cannot { cannot: text::RESET_ALL_UNDO.to_owned() },
        ..plan
    }))
}

/// The declared settings that are stored, in the order of the schema: those **Reset all settings…** puts back.
#[must_use]
pub fn changed_settings(schema: &SettingsSchema, settings: &SettingsState) -> Vec<String> {
    schema.properties.keys().filter(|name| settings.stored.contains_key(name)).map(str::to_owned).collect()
}

/// Whether **Reset all settings…** is offered: at least one setting is not at its default.
#[must_use]
pub fn is_offered(settings: &SettingsState) -> bool {
    !changed_settings(&settings_schema(), settings).is_empty()
}

#[cfg(test)]
mod tests {
    use super::super::change::tests::{context, plan_of};
    use super::*;
    use datardo_shared::feature::{Step, first_answers};
    use datardo_shared::state::Record;
    use serde_json::json;

    fn stored(values: &[(&str, Json)]) -> SettingsState {
        SettingsState {
            stored: values.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect::<Record<Json>>(),
            writable: true,
        }
    }

    fn reset(settings: SettingsState, args: Json) -> Outcome {
        plan_reset(&settings_schema(), &context(settings), &first_answers(args))
            .unwrap_or_else(|failure| refuse("test/failed", failure.message))
    }

    mod settings_reset {
        use super::*;

        #[test]
        fn puts_the_default_of_one_setting_back_and_removes_it_from_settings_json() {
            let plan = plan_of(reset(
                stored(&[("datardo.undo.maxDays", json!(14))]),
                json!({ "name": "datardo.undo.maxDays" }),
            ));
            assert_eq!(plan.danger, Danger::None);
            assert_eq!(
                serde_json::to_value(&plan.steps).unwrap_or_default(),
                json!([{
                    "kind": "app",
                    "action": "settings.write",
                    "args": { "name": "datardo.undo.maxDays", "value": null },
                    "text": "reset datardo.undo.maxDays to 7",
                }])
            );
        }

        #[test]
        fn lists_the_settings_changed_with_their_values_before_resetting_them_all() {
            let settings = stored(&[
                ("datardo.undo.maxDays", json!(14)),
                ("datardo.window.zoom", json!(120)),
                ("datardo.mcp.enabled", json!(true)),
            ]);
            let plan = plan_of(reset(settings, Json::Null));
            assert_eq!(
                plan.danger,
                Danger::Confirm {
                    text: "Reset all settings to their defaults?\nZoom: 120\nDays to keep: 14\nRun the MCP server: on"
                        .to_owned(),
                    button: "Reset all".to_owned(),
                }
            );
            assert_eq!(plan.touches.as_deref(), Some("3 settings"));
            let args: Vec<Json> = plan
                .steps
                .iter()
                .map(|step| if let Step::App(step) = step { step.args.clone() } else { Json::Null })
                .collect();
            assert_eq!(
                args,
                vec![
                    json!({ "name": "datardo.window.zoom", "value": null }),
                    json!({ "name": "datardo.undo.maxDays", "value": null }),
                    json!({ "name": "datardo.mcp.enabled", "value": null }),
                ]
            );
        }

        #[test]
        fn is_not_offered_when_every_setting_is_at_its_default() {
            assert!(!is_offered(&stored(&[])));
            assert!(is_offered(&stored(&[("datardo.undo.maxDays", json!(14))])));
        }

        #[test]
        fn touches_nothing_but_the_settings_declared() {
            let settings = stored(&[("datardo.undo.maxDays", json!(14)), ("datardo.future.setting", json!("kept"))]);
            assert_eq!(changed_settings(&settings_schema(), &settings), vec!["datardo.undo.maxDays".to_owned()]);
            let plan = plan_of(reset(settings, Json::Null));
            assert!(plan.steps.iter().all(|step| matches!(step, Step::App(step) if step.action == "settings.write")));
        }
    }
}
