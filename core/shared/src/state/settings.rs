//! The part of the app's state that holds the settings the user changed, as `settings.json` stores them. The value of
//! a setting is `settings.read`'s, from these and the schema's defaults. Ported from `src/shared/state/settings.ts`.

use super::js::present_json;
use super::record::Record;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// The settings the user changed, by full name, and whether they can be saved (data.md, "Versions").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SettingsState {
    /// The settings changed, by full name.
    pub stored: Record<Json>,
    /// False when `settings.json` was written by a newer Datardo: changes are refused
    /// (`settings.change/newer-version`).
    pub writable: bool,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum SettingsEvent {
    /// `settings.json` was read.
    Loaded {
        /// The settings changed.
        stored: Record<Json>,
        /// Whether they can be saved.
        writable: bool,
    },
    /// A setting changed.
    Changed {
        /// Its full name.
        name: String,
        /// Its value; none puts the default back.
        #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
        value: Option<Json>,
    },
}

/// No setting changed.
#[must_use]
pub fn initial_settings_state() -> SettingsState {
    SettingsState { stored: Record::new(), writable: true }
}

impl Default for SettingsState {
    fn default() -> Self {
        initial_settings_state()
    }
}

/// Changes this part of the state. A value of none puts the default back.
#[must_use]
pub fn reduce_settings(state: SettingsState, event: &SettingsEvent) -> SettingsState {
    match event {
        SettingsEvent::Loaded { stored, writable } => SettingsState { stored: stored.clone(), writable: *writable },
        SettingsEvent::Changed { name, value } => {
            // The setting leaves its place and, with a value, goes to the end, as TypeScript's spread puts it.
            let stored = state.stored.without(name);
            let stored = match value {
                Some(value) => stored.with(name.clone(), value.clone()),
                None => stored,
            };
            SettingsState { stored, ..state }
        }
    }
}
