//! The formatting rules of conditional formatting as Datardo keeps them, in `formatting.json` and in a formatting file
//! alike (`table.formatting-file`): their form, their limits, and how they are read back from what a file holds,
//! trusting nothing. Shared, so that storage reads `formatting.json` with the same rules as an import does.
//! Mongoster's form, so either reads the other's rules (`src/shared/formatting.ts › readFormatRules` in Mongoster).
//! Ported from `src/shared/formatting-rules.ts`.

use crate::json::{Json, JsonObject, js_number};
use crate::text_units::{js_slice, js_trim};
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

/// The eleven presets of `connection.color-presets` (D69), the only colors of a formatting rule; never a custom color,
/// which would be unreadable under the text of one theme or the other (D72). One list for the whole of Datardo.
pub use crate::color::{PRESET_COLORS, PresetColor, is_preset_color};

/// The rules a formatting scope keeps at most *(as in Mongoster)*.
pub const MOST_FORMATTING_RULES: usize = 100;

/// The values a field rule pins to a color at most *(as in Mongoster)*.
pub const MOST_PINNED_VALUES: usize = 100;

/// The characters a rule's name, and the name of a database or a collection in a file, keep at most.
pub const LONGEST_FORMATTING_NAME: usize = 200;

/// What a rule is known by when it is edited, reordered, moved or removed: random and stable.
pub type FormatRuleId = String;

/// The value `false`, for a field that TypeScript types `?: false`: present only when it is false.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct False;

impl Serialize for False {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }
}

impl<'de> Deserialize<'de> for False {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? { Err(de::Error::custom("expected false")) } else { Ok(Self) }
    }
}

/// The tag of a condition rule, which may be left out: Mongoster 0.9.0's rules have none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConditionKind {
    /// `"condition"`.
    Condition,
}

/// The tag of a field rule.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    /// `"field"`.
    Field,
}

/// Colors the row, or one field's cell, of the documents matching a condition. Without `kind`: Mongoster 0.9.0's.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConditionRule {
    /// What it is known by.
    pub id: FormatRuleId,
    /// Its tag, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ConditionKind>,
    /// The filter in mongosh syntax, as the user typed it.
    pub condition: String,
    /// The color.
    pub color: PresetColor,
    /// The field path whose cell is colored; absent: the document's whole row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// What the Formatting view shows for the rule; absent: its condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Absent means on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<False>,
}

/// How a field rule colors, once `auto` is decided from the values of the page (`table.format-field`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FieldMode {
    Boolean,
    Scale,
    Values,
}

/// The mode of a field rule: `auto`, decided from the values of the page, or a [`FieldMode`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FieldRuleMode {
    Auto,
    Boolean,
    Scale,
    Values,
}

impl FieldRuleMode {
    /// The mode of a name, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Self::Auto),
            "boolean" => Some(Self::Boolean),
            "scale" => Some(Self::Scale),
            "values" => Some(Self::Values),
            _ => None,
        }
    }

    /// The mode it states, `None` for `auto`.
    #[must_use]
    pub const fn field_mode(self) -> Option<FieldMode> {
        match self {
            Self::Auto => None,
            Self::Boolean => Some(FieldMode::Boolean),
            Self::Scale => Some(FieldMode::Scale),
            Self::Values => Some(FieldMode::Values),
        }
    }
}

/// What a field rule colors.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FieldTarget {
    Row,
    Cell,
}

/// The scale of a field rule: `to` alone grows stronger; with `from`, from one through yellow to the other. Booleans:
/// true and false.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct FieldScale {
    /// Where it starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<PresetColor>,
    /// Where it ends.
    pub to: PresetColor,
}

/// Where the values of a field rule that are not pinned take their colors: `all`, or the shades of one preset. In JSON,
/// its text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FieldPalette {
    /// Every preset.
    All,
    /// The shades of one preset.
    Preset(PresetColor),
}

impl FieldPalette {
    /// The palette as text: `all`, `teal`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Preset(preset) => preset.name(),
        }
    }

    /// The palette of a name, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        if name == "all" { Some(Self::All) } else { PresetColor::from_name(name).map(Self::Preset) }
    }
}

impl Serialize for FieldPalette {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for FieldPalette {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_name(&text).ok_or_else(|| de::Error::custom(format!("not a palette: {text:?}")))
    }
}

/// A value of a field rule given a color of its own.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct PinnedValue {
    /// The value, by its text in mongosh syntax.
    pub value: String,
    /// Its color.
    pub color: PresetColor,
}

/// Colors by the values of one field, with no condition (`table.format-field`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldRule {
    /// What it is known by.
    pub id: FormatRuleId,
    /// Its tag.
    pub kind: FieldKind,
    /// The field path whose values choose the color.
    pub field: String,
    /// What it colors.
    pub target: FieldTarget,
    /// `auto`: decided from the values of the page.
    pub mode: FieldRuleMode,
    /// The low end of a scale, a date as its milliseconds; the page's when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "optional_js_number")]
    pub min: Option<f64>,
    /// The high end of a scale, a date as its milliseconds; the page's when absent.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "optional_js_number")]
    pub max: Option<f64>,
    /// Its scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<FieldScale>,
    /// The values given a color of their own, by their text in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<PinnedValue>>,
    /// Where the values that are not pinned take their colors. Absent: `all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<FieldPalette>,
    /// What the Formatting view shows for the rule; absent: its field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Absent means on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<False>,
}

impl FieldRule {
    /// A field rule in `auto` on the cell, with nothing else.
    #[must_use]
    pub fn new(id: &str, field: &str) -> Self {
        Self {
            id: id.to_owned(),
            kind: FieldKind::Field,
            field: field.to_owned(),
            target: FieldTarget::Cell,
            mode: FieldRuleMode::Auto,
            min: None,
            max: None,
            scale: None,
            pinned: None,
            palette: None,
            name: None,
            enabled: None,
        }
    }
}

#[allow(clippy::ref_option)]
fn optional_js_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    number.map(js_number).serialize(serializer)
}

/// A formatting rule: a condition rule or a field rule. In JSON, a field rule has `"kind": "field"`; a condition rule
/// has `"kind": "condition"` or no `kind`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FormatRule {
    /// A field rule.
    Field(FieldRule),
    /// A condition rule.
    Condition(ConditionRule),
}

impl FormatRule {
    /// What the rule is known by.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Field(rule) => &rule.id,
            Self::Condition(rule) => &rule.id,
        }
    }

    /// Its name, when it has one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Field(rule) => rule.name.as_deref(),
            Self::Condition(rule) => rule.name.as_deref(),
        }
    }

    /// Whether it is on.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Field(rule) => rule.enabled.is_none(),
            Self::Condition(rule) => rule.enabled.is_none(),
        }
    }
}

/// Whether a rule is a field rule.
#[must_use]
pub fn is_field_rule(rule: &FormatRule) -> bool {
    matches!(rule, FormatRule::Field(_))
}

/// Where a formatting rule applies.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FormatScope {
    Collection,
    Database,
    Connection,
    Global,
}

/// The formatting scopes, from the nearest: this collection, its database, its connection, everywhere.
pub const FORMAT_SCOPES: [FormatScope; 4] =
    [FormatScope::Collection, FormatScope::Database, FormatScope::Connection, FormatScope::Global];

impl FormatScope {
    /// The scope's name: `collection`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Database => "database",
            Self::Connection => "connection",
            Self::Global => "global",
        }
    }

    /// The scope of a name, or `None`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        FORMAT_SCOPES.into_iter().find(|scope| scope.name() == name)
    }
}

/// Whether a value is the name of a formatting scope.
#[must_use]
pub fn is_format_scope(value: Option<&Json>) -> bool {
    value.and_then(Json::as_str).and_then(FormatScope::from_name).is_some()
}

/// The rules of a list read back: those that can be used, and how many entries could not be.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ReadRules {
    /// The rules that can be used.
    pub rules: Vec<FormatRule>,
    /// How many entries could not be.
    pub unreadable: usize,
}

fn non_empty_text(value: Option<&Json>) -> Option<&str> {
    let text = js_trim(value?.as_str()?);
    if text.is_empty() { None } else { Some(text) }
}

fn condition_rule_of(id: &str, entry: &JsonObject) -> Option<ConditionRule> {
    let condition = entry.get("condition")?.as_str()?;
    let color = PresetColor::of_json(entry.get("color"))?;
    Some(ConditionRule {
        id: id.to_owned(),
        kind: None,
        condition: condition.to_owned(),
        color,
        field: non_empty_text(entry.get("field")).map(str::to_owned),
        name: None,
        enabled: None,
    })
}

fn pinned_values_of(value: Option<&Json>) -> Vec<PinnedValue> {
    let mut pins: Vec<PinnedValue> = Vec::new();
    for pin in value.and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default() {
        if pins.len() >= MOST_PINNED_VALUES {
            break;
        }
        let Some(pin) = pin.as_object() else {
            continue;
        };
        let (Some(text), Some(color)) =
            (pin.get("value").and_then(Json::as_str), PresetColor::of_json(pin.get("color")))
        else {
            continue;
        };
        if !pins.iter().any(|each| each.value == text) {
            pins.push(PinnedValue { value: text.to_owned(), color });
        }
    }
    pins
}

fn scale_of(value: Option<&Json>) -> Option<FieldScale> {
    let scale = value?.as_object()?;
    let to = PresetColor::of_json(scale.get("to"))?;
    Some(FieldScale { from: PresetColor::of_json(scale.get("from")), to })
}

fn end_of(value: Option<&Json>) -> Option<f64> {
    value?.as_f64().filter(|number| number.is_finite())
}

fn field_rule_of(id: &str, entry: &JsonObject) -> Option<FieldRule> {
    let field = non_empty_text(entry.get("field"))?;
    let pinned = pinned_values_of(entry.get("pinned"));
    Some(FieldRule {
        target: if entry.get("target").and_then(Json::as_str) == Some("row") {
            FieldTarget::Row
        } else {
            FieldTarget::Cell
        },
        mode: entry
            .get("mode")
            .and_then(Json::as_str)
            .and_then(FieldRuleMode::from_name)
            .unwrap_or(FieldRuleMode::Auto),
        min: end_of(entry.get("min")),
        max: end_of(entry.get("max")),
        scale: scale_of(entry.get("scale")),
        pinned: if pinned.is_empty() { None } else { Some(pinned) },
        palette: entry.get("palette").and_then(Json::as_str).and_then(FieldPalette::from_name),
        ..FieldRule::new(id, field)
    })
}

fn rule_of(entry: &Json) -> Option<FormatRule> {
    let entry = entry.as_object()?;
    let id = entry.get("id")?.as_str().filter(|id| !id.is_empty())?;
    let mut rule = match entry.get("kind") {
        Some(Json::String(kind)) if kind == "field" => FormatRule::Field(field_rule_of(id, entry)?),
        None => FormatRule::Condition(condition_rule_of(id, entry)?),
        Some(Json::String(kind)) if kind == "condition" => FormatRule::Condition(condition_rule_of(id, entry)?),
        Some(_) => return None,
    };
    let name = non_empty_text(entry.get("name")).map(|text| js_slice(text, LONGEST_FORMATTING_NAME).to_owned());
    let enabled = (entry.get("enabled") == Some(&Json::Bool(false))).then_some(False);
    match &mut rule {
        FormatRule::Field(field) => (field.name, field.enabled) = (name, enabled),
        FormatRule::Condition(condition) => (condition.name, condition.enabled) = (name, enabled),
    }
    Some(rule)
}

/// The rules of a list, as a formatting file or `formatting.json` holds them, any version of either: a condition rule
/// with a string id, a string condition and a preset; a field rule with a string id and a field that is not empty, its
/// target and mode taking `cell` and `auto` when unknown, and what can be used of its ends, its scale, its pinned values
/// and its palette. An id seen already, a kind that is neither, and every other property are dropped; a name is trimmed
/// and cut at 200 characters; at most 100 rules are kept. What is not a list is no rules.
#[must_use]
pub fn read_format_rules(value: Option<&Json>) -> ReadRules {
    let entries = value.and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut rules: Vec<FormatRule> = Vec::new();
    for entry in entries {
        if let Some(rule) = rule_of(entry)
            && !rules.iter().any(|each| each.id() == rule.id())
        {
            rules.push(rule);
        }
        if rules.len() >= MOST_FORMATTING_RULES {
            break;
        }
    }
    let unreadable = entries.len() - rules.len();
    ReadRules { rules, unreadable }
}

/// The rules of one collection, and the scopes it leaves out.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct CollectionFormatting {
    /// Its rules.
    pub rules: Vec<FormatRule>,
    /// The scopes it leaves out.
    pub off: Vec<FormatScope>,
}

/// The rules of one database, and those of its collections by name.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct DatabaseFormatting {
    /// Its rules.
    pub rules: Vec<FormatRule>,
    /// Those of its collections, by name.
    pub collections: BTreeMap<String, CollectionFormatting>,
}

/// The rules of one connection, and those of its databases by name.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ConnectionFormatting {
    /// Its rules.
    pub rules: Vec<FormatRule>,
    /// Those of its databases, by name.
    pub databases: BTreeMap<String, DatabaseFormatting>,
}

/// Every formatting rule Datardo keeps, by scope: those for everywhere, and those of each connection by its id. Its
/// default is no rule anywhere.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct KeptFormatting {
    /// The rules for everywhere.
    pub global: Vec<FormatRule>,
    /// Those of each connection, by its id.
    pub connections: BTreeMap<String, ConnectionFormatting>,
}

/// No rule anywhere.
#[must_use]
pub fn no_formatting() -> KeptFormatting {
    KeptFormatting::default()
}

/// What `formatting.json` holds besides its version: whether **Hide formatting** is on, and every rule.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct StoredFormatting {
    /// Whether **Hide formatting** is on.
    pub hidden: bool,
    /// Every rule.
    #[serde(flatten)]
    pub kept: KeptFormatting,
}

fn entries_of(value: Option<&Json>) -> impl Iterator<Item = (&String, &JsonObject)> {
    value
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, kept)| kept.as_object().map(|kept| (key, kept)))
}

fn scopes_off(value: Option<&Json>) -> Vec<FormatScope> {
    let listed = value.and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    FORMAT_SCOPES.into_iter().filter(|scope| listed.iter().any(|each| each.as_str() == Some(scope.name()))).collect()
}

fn collections_of(value: Option<&Json>) -> BTreeMap<String, CollectionFormatting> {
    entries_of(value)
        .map(|(name, kept)| {
            let rules = read_format_rules(kept.get("rules")).rules;
            (name.clone(), CollectionFormatting { rules, off: scopes_off(kept.get("off")) })
        })
        .collect()
}

fn databases_of(value: Option<&Json>) -> BTreeMap<String, DatabaseFormatting> {
    entries_of(value)
        .map(|(name, kept)| {
            let rules = read_format_rules(kept.get("rules")).rules;
            (name.clone(), DatabaseFormatting { rules, collections: collections_of(kept.get("collections")) })
        })
        .collect()
}

/// What `formatting.json` holds, read with the rules of a formatting file (`table.formatting-file`): each list of rules
/// as [`read_format_rules`] keeps it, the known scopes a collection leaves out, and anything of another form as
/// nothing. The version is the store's to check.
#[must_use]
pub fn read_stored_formatting(value: Option<&Json>) -> StoredFormatting {
    let stored = value.and_then(Json::as_object);
    let field = |key: &str| stored.and_then(|object| object.get(key));
    let connections = entries_of(field("connections"))
        .map(|(id, kept)| {
            let rules = read_format_rules(kept.get("rules")).rules;
            (id.clone(), ConnectionFormatting { rules, databases: databases_of(kept.get("databases")) })
        })
        .collect();
    StoredFormatting {
        hidden: field("hidden") == Some(&Json::Bool(true)),
        kept: KeptFormatting { global: read_format_rules(field("global")).rules, connections },
    }
}

/// A rule as it is written: its properties in a stated order, `enabled` only as `false`.
fn written_rule(rule: &FormatRule) -> Json {
    let mut written = JsonObject::new();
    let mut put = |key: &str, value: Json| {
        written.insert(key.to_owned(), value);
    };
    let (name, enabled) = match rule {
        FormatRule::Condition(rule) => {
            put("id", Json::from(rule.id.as_str()));
            put("condition", Json::from(rule.condition.as_str()));
            if let Some(field) = &rule.field {
                put("field", Json::from(field.as_str()));
            }
            put("color", Json::from(rule.color.name()));
            (&rule.name, rule.enabled)
        }
        FormatRule::Field(rule) => {
            put("id", Json::from(rule.id.as_str()));
            put("kind", Json::from("field"));
            put("field", Json::from(rule.field.as_str()));
            put("target", crate::json::to_json(&rule.target));
            put("mode", crate::json::to_json(&rule.mode));
            if let Some(min) = rule.min {
                put("min", js_number(min));
            }
            if let Some(max) = rule.max {
                put("max", js_number(max));
            }
            if let Some(scale) = &rule.scale {
                put("scale", crate::json::to_json(scale));
            }
            if let Some(pinned) = &rule.pinned {
                put("pinned", crate::json::to_json(pinned));
            }
            if let Some(palette) = rule.palette {
                put("palette", Json::from(palette.name()));
            }
            (&rule.name, rule.enabled)
        }
    };
    if let Some(name) = name {
        put("name", Json::from(name.as_str()));
    }
    if enabled.is_some() {
        put("enabled", Json::Bool(false));
    }
    Json::Object(written)
}

/// Rules as `formatting.json` and a formatting file write them (`table.formatting-file`): their properties in a stated
/// order, `enabled` only as `false`, which [`read_format_rules`] reads back to the same rules.
#[must_use]
pub fn written_rules(rules: &[FormatRule]) -> Vec<Json> {
    rules.iter().map(written_rule).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::to_json;
    use serde_json::json;

    fn condition(id: &str, written: &str, color: PresetColor) -> FormatRule {
        FormatRule::Condition(ConditionRule {
            id: id.to_owned(),
            kind: None,
            condition: written.to_owned(),
            color,
            field: None,
            name: None,
            enabled: None,
        })
    }

    mod table_formatting_file {
        use super::*;

        #[test]
        fn reads_a_field_rule_back_as_written_and_an_unknown_target_mode_palette_or_scale_color_as_cell_and_auto() {
            let rule = FormatRule::Field(FieldRule {
                target: FieldTarget::Row,
                mode: FieldRuleMode::Scale,
                min: Some(0.0),
                max: Some(10.0),
                scale: Some(FieldScale { from: Some(PresetColor::Red), to: PresetColor::Green }),
                pinned: Some(vec![PinnedValue { value: "\"gone\"".into(), color: PresetColor::Gray }]),
                palette: Some(FieldPalette::Preset(PresetColor::Blue)),
                name: Some("By status".into()),
                enabled: Some(False),
                ..FieldRule::new("f", "status")
            });
            assert_eq!(read_format_rules(Some(&json!([to_json(&rule)]))).rules, vec![rule]);
            let odd = json!({
                "id": "g",
                "kind": "field",
                "field": " status ",
                "target": "side",
                "mode": "pie",
                "palette": "mauve",
                "scale": { "to": "x" },
            });
            assert_eq!(
                read_format_rules(Some(&json!([odd]))).rules,
                vec![FormatRule::Field(FieldRule::new("g", "status"))]
            );
        }

        #[test]
        fn reads_the_rules_of_formatting_json_with_the_same_rules_100_at_most_in_a_scope() {
            let many: Vec<Json> =
                (0..120).map(|index| json!({ "id": format!("r{index}"), "condition": "{}", "color": "red" })).collect();
            let stored = read_stored_formatting(Some(&json!({
                "version": 1,
                "hidden": true,
                "global": many,
                "connections": {
                    "local": {
                        "rules": [{ "id": "c", "condition": "{}", "color": "mauve" }],
                        "databases": {
                            "shop": { "rules": [], "collections": { "orders": { "rules": [], "off": ["global", "table"] } } }
                        },
                    },
                    "broken": "x",
                },
            })));
            assert!(stored.hidden);
            assert_eq!(stored.kept.global.len(), 100);
            let local = stored.kept.connections.get("local");
            assert_eq!(local.map(|each| each.rules.clone()), Some(vec![]));
            let off = local
                .and_then(|each| each.databases.get("shop"))
                .and_then(|shop| shop.collections.get("orders"))
                .map(|orders| orders.off.clone());
            assert_eq!(off, Some(vec![FormatScope::Global]));
            assert_eq!(stored.kept.connections.keys().collect::<Vec<_>>(), vec!["local"]);
            assert_eq!(read_stored_formatting(Some(&Json::Null)), StoredFormatting::default());
            assert_eq!(
                to_json(&read_stored_formatting(None)),
                json!({ "hidden": false, "global": [], "connections": {} })
            );
        }
    }

    #[test]
    fn writes_rules_in_a_stated_order_and_reads_them_back() {
        let mut first = condition("n", "{ a: 1 }", PresetColor::Yellow);
        if let FormatRule::Condition(rule) = &mut first {
            rule.kind = Some(ConditionKind::Condition);
            rule.name = Some("Named".into());
            rule.field = Some("a".into());
        }
        let second = FormatRule::Field(FieldRule {
            min: Some(1.5),
            palette: Some(FieldPalette::All),
            enabled: Some(False),
            ..FieldRule::new("f", "total")
        });
        let written = written_rules(&[first, second.clone()]);
        assert_eq!(
            serde_json::to_string(&written).unwrap_or_default(),
            r#"[{"id":"n","condition":"{ a: 1 }","field":"a","color":"yellow","name":"Named"},{"id":"f","kind":"field","field":"total","target":"cell","mode":"auto","min":1.5,"palette":"all","enabled":false}]"#
        );
        let read = read_format_rules(Some(&Json::Array(written)));
        assert_eq!(read.unreadable, 0);
        assert_eq!(read.rules.get(1), Some(&second));
        assert!(matches!(read.rules.first(), Some(FormatRule::Condition(ConditionRule { kind: None, .. }))));
    }

    #[test]
    fn drops_what_cannot_be_used_and_counts_it() {
        let entries = json!([
            { "id": "a", "condition": "{}", "color": "red", "name": format!("  {}  ", "é".repeat(250)) },
            { "id": "a", "condition": "{}", "color": "blue" },
            { "id": "", "condition": "{}", "color": "red" },
            { "id": "b", "kind": "other", "condition": "{}", "color": "red" },
            { "id": "c", "condition": "{}", "color": "#ff0000" },
            { "id": "d", "kind": "field", "field": "  " },
            { "id": "e", "kind": "field", "field": "n", "enabled": true,
              "pinned": [{ "value": "1", "color": "red" }, { "value": "1", "color": "blue" }, { "value": 2, "color": "red" }] },
            "x"
        ]);
        let read = read_format_rules(Some(&entries));
        assert_eq!(read.unreadable, 6);
        assert_eq!(read.rules.first().and_then(FormatRule::name).map(|name| name.chars().count()), Some(200));
        let pinned = match read.rules.get(1) {
            Some(FormatRule::Field(rule)) => rule.pinned.clone(),
            _ => None,
        };
        assert_eq!(pinned, Some(vec![PinnedValue { value: "1".into(), color: PresetColor::Red }]));
        assert!(read.rules.iter().all(FormatRule::is_enabled));
        assert_eq!(read_format_rules(Some(&json!({}))), ReadRules::default());
        assert!(is_format_scope(Some(&json!("global"))));
        assert!(!is_format_scope(Some(&json!("table"))));
    }
}
