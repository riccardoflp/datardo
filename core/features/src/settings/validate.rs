//! Ported from `src/features/settings/validate.ts`
//! Feature: settings.validate. Whether a value typed for a setting is accepted, and why not, while the user types: the
//! message shown under the field. A value it accepts is given to the setting as it is: `settings.read` never changes
//! it.

use super::text;
use super::types::{SettingDeclaration, SettingType, SettingValue, SettingsSchema};
use crate::js_like::{is_whole_number_text, number_of_text};
use datardo_shared::text_units::{js_number_text, js_trim};

/// A key separator has at most 8 characters (Datardo's choice).
pub const LONGEST_SEPARATOR: usize = 8;

/// The characters that mean something in a pattern of keys, which a separator cannot hold.
fn is_pattern_character(character: char) -> bool {
    matches!(character, '*' | '?' | '[' | ']' | '\\')
}

/// Feature: settings.validate. Nothing when the text is accepted, or the message to show under the field.
#[must_use]
pub fn setting_problem(schema: &SettingsSchema, name: &str, value: &str) -> Option<String> {
    let Some(declaration) = schema.properties.get(name) else {
        return Some(text::unknown(name));
    };
    match declaration.r#type {
        SettingType::Integer => number_problem(name, declaration, value),
        SettingType::String => text_problem(name, declaration, value),
        SettingType::Boolean => (value != "true" && value != "false").then(|| text::ON_OR_OFF.to_owned()),
    }
}

/// The value of an accepted text, of the type the setting declares; `None` when it is not accepted.
#[must_use]
pub fn setting_from_text(schema: &SettingsSchema, name: &str, value: &str) -> Option<SettingValue> {
    let declaration = schema.properties.get(name)?;
    if setting_problem(schema, name, value).is_some() {
        return None;
    }
    Some(match declaration.r#type {
        SettingType::Integer => SettingValue::Number(number_of_text(js_trim(value))),
        SettingType::Boolean => SettingValue::Boolean(value == "true"),
        SettingType::String => SettingValue::Text(value.to_owned()),
    })
}

/// A value as the field shows it: the number or the text; a switch's `true` or `false`.
#[must_use]
pub fn setting_as_text(value: &SettingValue) -> String {
    match value {
        SettingValue::Boolean(value) => value.to_string(),
        SettingValue::Number(value) => js_number_text(*value),
        SettingValue::Text(value) => value.clone(),
    }
}

fn number_problem(name: &str, declaration: &SettingDeclaration, value: &str) -> Option<String> {
    let low = declaration.minimum.unwrap_or(0.0);
    let high = declaration.maximum;
    let typed = js_trim(value);
    let number = number_of_text(typed);
    let accepted = is_whole_number_text(typed, true) && number >= low && high.is_none_or(|high| number <= high);
    if accepted {
        return None;
    }
    if name == "datardo.mcp.port" {
        return Some(text::port(low, high.unwrap_or(65535.0)));
    }
    Some(match high {
        None => text::whole_number_from(low),
        Some(high) => text::whole_number_within(low, high),
    })
}

fn text_problem(name: &str, declaration: &SettingDeclaration, value: &str) -> Option<String> {
    if let Some(choices) = &declaration.r#enum {
        return (!choices.iter().any(|choice| choice == value)).then(|| text::one_of(choices));
    }
    if declaration.min_length.unwrap_or(0.0) > 0.0 && value.is_empty() {
        return Some(text::NOT_EMPTY.to_owned());
    }
    if name == "datardo.key.separator" && value.chars().any(is_pattern_character) {
        return Some(text::SEPARATOR_CHARACTERS.to_owned());
    }
    #[allow(clippy::cast_precision_loss)]
    let longest = if name == "datardo.key.separator" { Some(LONGEST_SEPARATOR as f64) } else { declaration.max_length };
    #[allow(clippy::cast_precision_loss)]
    let length = value.chars().count() as f64;
    longest.filter(|longest| length > *longest).map(text::at_most)
}

#[cfg(test)]
mod tests {
    use super::super::read::{setting_value, settings_schema};
    use super::*;
    use datardo_shared::state::Record;

    mod settings_validate {
        use super::*;

        #[test]
        fn says_what_a_number_outside_its_bounds_should_be() {
            let schema = settings_schema();
            assert_eq!(
                setting_problem(&schema, "datardo.window.zoom", "250").as_deref(),
                Some("Enter a whole number from 50 to 200.")
            );
            assert_eq!(
                setting_problem(&schema, "datardo.undo.maxDays", "1.5").as_deref(),
                Some("Enter a whole number, 0 or more.")
            );
            assert_eq!(
                setting_problem(&schema, "datardo.mcp.port", "80").as_deref(),
                Some("Enter a port from 1024 to 65535.")
            );
            assert_eq!(setting_problem(&schema, "datardo.window.zoom", "110"), None);
        }

        #[test]
        fn accepts_a_separator_that_is_not_empty_and_holds_no_character_of_a_pattern() {
            let schema = settings_schema();
            assert_eq!(setting_problem(&schema, "datardo.key.separator", "").as_deref(), Some("This can't be empty."));
            assert_eq!(
                setting_problem(&schema, "datardo.key.separator", "*").as_deref(),
                Some("The separator can't contain *, ?, [, ] or \\.")
            );
            assert_eq!(setting_problem(&schema, "datardo.key.separator", "::"), None);
        }

        #[test]
        fn gives_a_value_it_accepts_to_settings_read_which_never_changes_it() {
            let schema = settings_schema();
            for (name, text) in [
                ("datardo.window.zoom", "50"),
                ("datardo.window.zoom", "200"),
                ("datardo.undo.maxDays", "0"),
                ("datardo.mcp.port", "65535"),
                ("datardo.key.separator", "::"),
                ("datardo.undo.enabled", "false"),
            ] {
                let value = setting_from_text(&schema, name, text);
                assert!(value.is_some(), "{name}");
                let stored = Record::new().with(name, value.as_ref().map(SettingValue::to_json).unwrap_or_default());
                assert_eq!(setting_value(&schema, &stored, name).ok(), value, "{name}");
            }
        }
    }
}
