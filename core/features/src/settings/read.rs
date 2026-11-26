//! Ported from `src/features/settings/read.ts`
//! Feature: settings.read. The value of a setting, always a valid one, from the schema and the values the user changed.

use super::types::{SettingDeclaration, SettingType, SettingValue, SettingsSchema};
use datardo_shared::feature::Failure;
use datardo_shared::js::math_round;
use datardo_shared::json::Json;
use datardo_shared::state::Record;
use datardo_shared::state::settings::SettingsState;

/// The schema as Datardo is built with it: `resources/settings.schema.json`.
const DECLARED: &str = include_str!("../../../../resources/settings.schema.json");

/// The schema Datardo is built with. It is read from the text built in at each call (the core keeps no global); a text
/// that could not be read, which a test rules out, gives a schema without settings.
#[must_use]
pub fn settings_schema() -> SettingsSchema {
    serde_json::from_str(DECLARED).unwrap_or_default()
}

/// The value to use for a setting: the stored one when it is valid, brought within bounds, or the default.
///
/// # Errors
/// When the setting is not declared (the TypeScript's types rule it out; the TypeScript throws).
pub fn setting_value(schema: &SettingsSchema, stored: &Record<Json>, name: &str) -> Result<SettingValue, Failure> {
    let declaration =
        schema.properties.get(name).ok_or_else(|| Failure::new(format!("The setting {name} is not declared.")))?;
    Ok(usable(declaration, stored.get(name)))
}

/// The value of a setting in the app's state, with the schema Datardo is built with.
///
/// # Errors
/// When the setting is not declared.
pub fn setting(settings: &SettingsState, name: &str) -> Result<SettingValue, Failure> {
    setting_value(&settings_schema(), &settings.stored, name)
}

fn usable(declaration: &SettingDeclaration, value: Option<&Json>) -> SettingValue {
    match declaration.r#type {
        SettingType::Boolean => match value {
            Some(Json::Bool(value)) => SettingValue::Boolean(*value),
            _ => declaration.default.clone(),
        },
        SettingType::Integer => match value.and_then(Json::as_f64) {
            Some(number) if number.is_finite() => SettingValue::Number(within_bounds(declaration, math_round(number))),
            _ => declaration.default.clone(),
        },
        SettingType::String => match value {
            Some(Json::String(text)) if declaration.r#enum.as_ref().is_none_or(|choices| choices.contains(text)) => {
                SettingValue::Text(text.clone())
            }
            _ => declaration.default.clone(),
        },
    }
}

fn within_bounds(declaration: &SettingDeclaration, value: f64) -> f64 {
    let low = declaration.minimum.unwrap_or(f64::NEG_INFINITY);
    let high = declaration.maximum.unwrap_or(f64::INFINITY);
    high.min(low.max(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stored(name: &str, value: Json) -> Record<Json> {
        Record::new().with(name, value)
    }

    fn value(stored: &Record<Json>, name: &str) -> Option<SettingValue> {
        setting_value(&settings_schema(), stored, name).ok()
    }

    mod settings_read {
        use super::*;

        #[test]
        fn gives_the_default_of_a_setting_that_is_not_stored() {
            assert_eq!(value(&Record::new(), "datardo.undo.maxDays"), Some(SettingValue::Number(7.0)));
            assert_eq!(value(&Record::new(), "datardo.mcp.port"), Some(SettingValue::Number(37018.0)));
        }

        #[test]
        fn ignores_a_stored_value_of_the_wrong_type() {
            let stored = stored("datardo.undo.maxDays", json!("ten"));
            assert_eq!(value(&stored, "datardo.undo.maxDays"), Some(SettingValue::Number(7.0)));
        }

        #[test]
        fn brings_a_number_outside_the_bounds_to_the_nearest_bound() {
            let high = stored("datardo.window.zoom", json!(500));
            assert_eq!(value(&high, "datardo.window.zoom"), Some(SettingValue::Number(200.0)));
            let low = stored("datardo.window.zoom", json!(10));
            assert_eq!(value(&low, "datardo.window.zoom"), Some(SettingValue::Number(50.0)));
        }

        #[test]
        fn ignores_a_value_that_is_not_one_of_the_choices() {
            let stored = stored("datardo.window.theme", json!("blue"));
            assert_eq!(value(&stored, "datardo.window.theme"), Some(SettingValue::Text("system".to_owned())));
        }

        #[test]
        fn reads_the_schema_datardo_is_built_with() {
            let schema = settings_schema();
            assert_eq!(schema.properties.keys().next(), Some("datardo.window.theme"));
            assert!(schema.properties.len() >= 20);
            assert!(setting_value(&schema, &Record::new(), "datardo.no.such").is_err());
        }
    }
}
