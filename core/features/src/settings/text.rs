//! Ported from `src/features/settings/text.ts`
//! The text of the interface of the settings area, word for word from its cards (R10.1).

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

/// *Settings*
pub const TITLE: &str = "Settings";

/// *Filter settings*
pub const FILTER: &str = "Filter settings";

/// *Groups*
pub const GROUPS: &str = "Groups";

/// *Reset*
pub const RESET: &str = "Reset";

/// *Reset all settings…*
pub const RESET_ALL: &str = "Reset all settings…";

/// *Reset all*
pub const RESET_ALL_BUTTON: &str = "Reset all";

/// *Reset all settings to their defaults?*
pub const RESET_ALL_QUESTION: &str = "Reset all settings to their defaults?";

/// *Reset all settings*
pub const RESET_ALL_TITLE: &str = "Reset all settings";

/// *Reset a setting*
pub const RESET_ONE_TITLE: &str = "Reset a setting";

/// *Change a setting*
pub const CHANGE_TITLE: &str = "Change a setting";

/// *Clear filter*
pub const CLEAR_FILTER: &str = "Clear filter";

/// *About Datardo*
pub const ABOUT_DATARDO: &str = "About Datardo";

/// *Open data folder*
pub const OPEN_DATA_FOLDER: &str = "Open data folder";

/// *Changed from its default*
pub const CHANGED: &str = "Changed from its default";

/// *It cannot be undone: the values above are lost.*
pub const RESET_ALL_UNDO: &str = "It cannot be undone: the values above are lost.";

/// *Nothing is written to a deployment; Reset puts the default back.*
pub const NOTHING_TO_UNDO: &str = "Nothing is written to a deployment; Reset puts the default back.";

/// *These settings were written by a newer version of Datardo. Changes are not saved until Datardo is updated.*
pub const NEWER_VERSION: &str =
    "These settings were written by a newer version of Datardo. Changes are not saved until Datardo is updated.";

/// `No setting matches "${filter}".`
#[must_use]
pub fn no_match(filter: &str) -> String {
    format!("No setting matches \"{filter}\".")
}

/// *This can't be empty.*
pub const NOT_EMPTY: &str = "This can't be empty.";

/// `Enter a port from ${String(low)} to ${String(high)}.`
#[must_use]
pub fn port(low: f64, high: f64) -> String {
    format!("Enter a port from {} to {}.", js_number_text(low), js_number_text(high))
}

/// `Enter a whole number from ${groupThousands(low)} to ${groupThousands(high)}.`
#[must_use]
pub fn whole_number_within(low: f64, high: f64) -> String {
    format!("Enter a whole number from {} to {}.", group_thousands(low), group_thousands(high))
}

/// `Enter a whole number, ${groupThousands(low)} or more.`
#[must_use]
pub fn whole_number_from(low: f64) -> String {
    format!("Enter a whole number, {} or more.", group_thousands(low))
}

/// `Enter at most ${String(characters)} characters.`
#[must_use]
pub fn at_most(characters: f64) -> String {
    format!("Enter at most {} characters.", js_number_text(characters))
}

/// *The separator can't contain *, ?, [, ] or \.*
pub const SEPARATOR_CHARACTERS: &str = "The separator can't contain *, ?, [, ] or \\.";

/// `Choose one of ${choices.join(', ')}.`
#[must_use]
pub fn one_of(choices: &[String]) -> String {
    format!("Choose one of {}.", choices.join(", "))
}

/// *Choose on or off.*
pub const ON_OR_OFF: &str = "Choose on or off.";

/// `Datardo has no setting named ${name}.`
#[must_use]
pub fn unknown(name: &str) -> String {
    format!("Datardo has no setting named {name}.")
}

/// `set ${name} to ${value}`
#[must_use]
pub fn set(name: &str, value: &str) -> String {
    format!("set {name} to {value}")
}

/// `reset ${name} to ${value}`
#[must_use]
pub fn reset_to(name: &str, value: &str) -> String {
    format!("reset {name} to {value}")
}

/// `${title}: ${value}`
#[must_use]
pub fn value_now(title: &str, value: &str) -> String {
    format!("{title}: {value}")
}

/// `${String(count)} ${count === 1 ? 'setting' : 'settings'}`
#[must_use]
pub fn settings_count(count: f64) -> String {
    format!("{} {}", js_number_text(count), if count == 1.0 { "setting" } else { "settings" })
}

/// *on*
pub const ON: &str = "on";

/// *off*
pub const OFF: &str = "off";
