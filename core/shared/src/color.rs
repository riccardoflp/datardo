//! The colors that mark a connection, a database and a collection (glossary, "color"; D69): eleven presets, drawn with
//! a token of each theme, and custom colors `#rrggbb`, drawn as they are. How a color is read from a field, a file or
//! a setting is here, where the stored files, the features and the window all reach it
//! (`connection.color-presets`, `tree.color-of`). Ported from `src/shared/color.ts`.

use crate::json::Json;
use crate::js::js_trim;
use crate::state::Record;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// One of the eleven presets (glossary, "preset").
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum PresetColor {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Teal,
    Indigo,
    Brown,
    Gray,
}

/// The presets, in the order every list shows them.
pub const PRESET_COLORS: [PresetColor; 11] = [
    PresetColor::Red,
    PresetColor::Orange,
    PresetColor::Yellow,
    PresetColor::Green,
    PresetColor::Blue,
    PresetColor::Purple,
    PresetColor::Pink,
    PresetColor::Teal,
    PresetColor::Indigo,
    PresetColor::Brown,
    PresetColor::Gray,
];

impl PresetColor {
    /// The preset's name, in lower case: `red`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Teal => "teal",
            Self::Indigo => "indigo",
            Self::Brown => "brown",
            Self::Gray => "gray",
        }
    }

    /// The preset of a name in lower case, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        PRESET_COLORS.into_iter().find(|preset| preset.name() == name)
    }

    /// The preset a JSON value names, or `None` when it is not the name of a preset in lower case.
    #[must_use]
    pub fn of_json(value: Option<&Json>) -> Option<Self> {
        value.and_then(Json::as_str).and_then(Self::from_name)
    }
}

impl fmt::Display for PresetColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A custom color: `#` and six hexadecimal digits in lower case (glossary, "custom color"). As the TypeScript type
/// `` `#${string}` ``, it is only sure to start with `#`; [`is_hex_color`] says whether it is kept as it should be.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct HexColor(String);

impl HexColor {
    /// A custom color from a text that starts with `#`, or `None`.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        text.starts_with('#').then(|| Self(text.to_owned()))
    }

    /// The color as text: `#aabbcc`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A color: a preset or a custom color. In JSON, its text.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum ConnectionColor {
    /// A preset.
    Preset(PresetColor),
    /// A custom color.
    Custom(HexColor),
}

impl ConnectionColor {
    /// The color as text: `red`, `#aabbcc`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Preset(preset) => preset.name(),
            Self::Custom(hex) => hex.as_str(),
        }
    }

    /// The color of a text as it is kept (a preset's name, or `#` and what follows), or `None`.
    #[must_use]
    pub fn from_kept(text: &str) -> Option<Self> {
        PresetColor::from_name(text).map(Self::Preset).or_else(|| HexColor::new(text).map(Self::Custom))
    }
}

impl From<PresetColor> for ConnectionColor {
    fn from(preset: PresetColor) -> Self {
        Self::Preset(preset)
    }
}

impl fmt::Display for ConnectionColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ConnectionColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConnectionColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_kept(&text).ok_or_else(|| de::Error::custom(format!("not a color: {text:?}")))
    }
}

/// The own color of a database or a collection: a color, or **None**, which is no color even in a colored connection.
/// In JSON, its text, `none` for **None**.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum OwnColor {
    /// A color.
    Color(ConnectionColor),
    /// No color, even in a colored connection.
    None,
}

impl OwnColor {
    /// The own color as text: `red`, `#aabbcc`, `none`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Color(color) => color.as_str(),
            Self::None => "none",
        }
    }
}

impl From<ConnectionColor> for OwnColor {
    fn from(color: ConnectionColor) -> Self {
        Self::Color(color)
    }
}

impl From<PresetColor> for OwnColor {
    fn from(preset: PresetColor) -> Self {
        Self::Color(ConnectionColor::Preset(preset))
    }
}

impl Serialize for OwnColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OwnColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "none" {
            return Ok(Self::None);
        }
        ConnectionColor::from_kept(&text)
            .map(Self::Color)
            .ok_or_else(|| de::Error::custom(format!("not an own color: {text:?}")))
    }
}

/// The own colors of the databases or of the collections of a connection, by their key (`tree.color-of`), in the
/// order JavaScript keeps them: as they were set, or as the file gave them.
pub type ColorMap = Record<OwnColor>;

/// Whether a text is the name of a preset, in lower case.
#[must_use]
pub fn is_preset_color(value: &str) -> bool {
    PresetColor::from_name(value).is_some()
}

/// Whether a text is a custom color as it is kept: `#rrggbb` in lower case.
#[must_use]
pub fn is_hex_color(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|digits| digits.len() == 6 && digits.chars().all(is_lower_hex_digit))
}

fn is_lower_hex_digit(character: char) -> bool {
    matches!(character, '0'..='9' | 'a'..='f')
}

/// A color read from a text: trimmed, its case ignored; a preset's name is that preset; `#rrggbb` and `#rgb`, with or
/// without `#`, a custom color, `#rgb` doubling each digit; anything else no color.
#[must_use]
pub fn color_of_text(value: &str) -> Option<ConnectionColor> {
    let text = js_trim(value).to_lowercase();
    if let Some(preset) = PresetColor::from_name(&text) {
        return Some(ConnectionColor::Preset(preset));
    }
    let hex = text.strip_prefix('#').unwrap_or(&text);
    if !(hex.len() == 3 || hex.len() == 6) || !hex.chars().all(is_lower_hex_digit) {
        return None;
    }
    let digits: String =
        if hex.len() == 3 { hex.chars().flat_map(|digit| [digit, digit]).collect() } else { hex.to_owned() };
    Some(ConnectionColor::Custom(HexColor(format!("#{digits}"))))
}

/// A color read from a value of a file or a setting: as [`color_of_text`] reads a text; what is not a text, no color.
#[must_use]
pub fn color_of_value(value: &Json) -> Option<ConnectionColor> {
    value.as_str().and_then(color_of_text)
}

/// An own color read from a text: `none`, or what [`color_of_text`] reads.
#[must_use]
pub fn own_color_of_text(value: &str) -> Option<OwnColor> {
    if js_trim(value).to_lowercase() == "none" {
        Some(OwnColor::None)
    } else {
        color_of_text(value).map(OwnColor::Color)
    }
}

/// An own color read from a value of a file: as [`own_color_of_text`] reads a text; what is not a text, no color.
#[must_use]
pub fn own_color_of_value(value: &Json) -> Option<OwnColor> {
    value.as_str().and_then(own_color_of_text)
}

/// The keys of one of the two maps of colors.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMapKeys {
    /// A database's name, which has no `.`.
    Databases,
    /// A collection's key, `<database>.<collection>`.
    Collections,
}

impl ColorMapKeys {
    /// Whether a text is a key of this map.
    #[must_use]
    pub fn accepts(self, key: &str) -> bool {
        match self {
            Self::Databases => is_database_key(key),
            Self::Collections => is_collection_key(key),
        }
    }
}

/// Whether a key is a database's: not empty, without `.` (the pattern `^[^.]+$`).
pub(crate) fn is_database_key(key: &str) -> bool {
    !key.is_empty() && !key.contains('.')
}

/// Whether a key is a collection's: a database's name, `.`, then a name of one line at least one character long (the
/// pattern `^[^.]+\..+$`, whose `.` matches no line terminator).
pub(crate) fn is_collection_key(key: &str) -> bool {
    key.split_once('.').is_some_and(|(database, collection)| {
        !database.is_empty() && !collection.is_empty() && !collection.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
    })
}

/// The valid entries of a map of colors read from a file: a key that names a database or a collection, and an own
/// color; `None` when none is left, or when the value is not an object.
#[must_use]
pub fn color_map_of(value: &Json, keys: ColorMapKeys) -> Option<ColorMap> {
    let object = value.as_object()?;
    let map: ColorMap = object
        .iter()
        .filter(|(key, _)| keys.accepts(key))
        .filter_map(|(key, color)| own_color_of_value(color).map(|own| (key.as_str(), own)))
        .collect();
    if map.is_empty() { None } else { Some(map) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::to_json;
    use serde_json::json;

    mod tree_color_of {
        use super::*;

        #[test]
        fn keeps_only_the_entries_of_a_valid_key_and_color_when_it_reads_the_maps() {
            assert_eq!(color_map_of(&json!({ "a.b": "red", "shop": "lime" }), ColorMapKeys::Databases), None);
            let collections =
                color_map_of(&json!({ "orders": "red", "shop.orders": "#ABC" }), ColorMapKeys::Collections);
            assert_eq!(collections.as_ref().map(to_json), Some(json!({ "shop.orders": "#aabbcc" })));
            let databases = color_map_of(&json!({ "shop": "none", "3": "Green" }), ColorMapKeys::Databases);
            assert_eq!(databases.as_ref().map(to_json), Some(json!({ "shop": "none", "3": "green" })));
            // In JavaScript's order: as the file gives them, an array index first.
            let keys = |map: Option<ColorMap>| map.map(|map| map.keys().map(str::to_owned).collect::<Vec<_>>());
            assert_eq!(keys(databases), Some(vec!["3".to_owned(), "shop".to_owned()]));
            let collections = color_map_of(&json!({ "z.b": "red", "a.b": "teal" }), ColorMapKeys::Collections);
            assert_eq!(keys(collections), Some(vec!["z.b".to_owned(), "a.b".to_owned()]));
        }
    }

    #[test]
    fn reads_a_color_from_a_text() {
        assert_eq!(color_of_text(" Teal "), Some(ConnectionColor::Preset(PresetColor::Teal)));
        assert_eq!(color_of_text("#ABC").map(|color| color.to_string()), Some("#aabbcc".to_owned()));
        assert_eq!(color_of_text("1a2b3c").map(|color| color.to_string()), Some("#1a2b3c".to_owned()));
        assert_eq!(color_of_text("#12345"), None);
        assert_eq!(color_of_text("lime"), None);
        assert_eq!(color_of_value(&json!(3)), None);
        assert_eq!(own_color_of_text(" NONE"), Some(OwnColor::None));
        assert!(is_hex_color("#a0b1c2"));
        assert!(!is_hex_color("#A0B1C2"));
        assert!(is_preset_color("gray"));
    }

    #[test]
    fn crosses_as_its_text() {
        let colors = vec![
            OwnColor::from(PresetColor::Red),
            OwnColor::None,
            OwnColor::Color(ConnectionColor::from_kept("#00ff00").unwrap_or(ConnectionColor::Preset(PresetColor::Red))),
        ];
        let value = to_json(&colors);
        assert_eq!(value, json!(["red", "none", "#00ff00"]));
        let back: Vec<OwnColor> = serde_json::from_value(value).unwrap_or_default();
        assert_eq!(back, colors);
        assert!(serde_json::from_value::<ConnectionColor>(json!("lime")).is_err());
    }
}
