//! Ported from `src/features/settings/types.ts`
//! The shapes of the settings: how `resources/settings.schema.json` declares one, and the type of each value.
//!
//! The TypeScript's `SettingValues` (the type of each setting by its full name) has no Rust counterpart: a value is a
//! [`SettingValue`], read with [`SettingValue::as_bool`], [`SettingValue::as_number`] or [`SettingValue::as_text`].

use datardo_shared::json::{Json, js_number, serialize_js_number};
use datardo_shared::state::Record;
use serde::{Deserialize, Serialize};

/// A value a setting can hold.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue {
    /// A switch.
    Boolean(bool),
    /// A number.
    Number(#[serde(serialize_with = "serialize_js_number")] f64),
    /// A text.
    Text(String),
}

impl SettingValue {
    /// The value as JSON: a number is written as JavaScript writes it (`14`, not `14.0`).
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Boolean(value) => Json::Bool(*value),
            Self::Number(value) => js_number(*value),
            Self::Text(value) => Json::String(value.clone()),
        }
    }

    /// The switch's state; `None` for a number or a text.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    /// The number; `None` for a switch or a text.
    #[must_use]
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// The text; `None` for a switch or a number.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }
}

/// The type a setting declares.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingType {
    /// On or off.
    Boolean,
    /// A whole number.
    Integer,
    /// A text.
    String,
}

/// How the schema declares one setting.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingDeclaration {
    /// Its type.
    #[serde(rename = "type")]
    pub r#type: SettingType,
    /// Its default.
    pub default: SettingValue,
    /// The values it may take.
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub r#enum: Option<Vec<String>>,
    /// The name the menu of the Settings page shows for each value of `enum`, in its order; the value itself without.
    #[serde(rename = "x-enumTitles", default, skip_serializing_if = "Option::is_none")]
    pub enum_titles: Option<Vec<String>>,
    /// The lowest number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,
    /// The highest number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
    /// The fewest characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<f64>,
    /// The most characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<f64>,
    /// The title in the Settings page.
    pub title: String,
    /// The group of the Settings page it is listed under.
    #[serde(rename = "x-group")]
    pub group: String,
    /// What it does.
    pub description: String,
}

/// The schema of the settings: every setting by its full name, in the order of the schema.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct SettingsSchema {
    /// Every setting by its full name.
    pub properties: Record<SettingDeclaration>,
}
