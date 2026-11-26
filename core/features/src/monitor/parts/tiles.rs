//! Ported from `src/features/monitor/parts/tiles.ts`
//! What the views of the Stats, Replication and Sharding sections return besides their tables: tiles with a label, a
//! value and a smaller line, the tone of a value, the controls that start an Operation, and how a click on a header
//! sorts a table.

use super::failure::Failure;
use datardo_shared::json::Json;
use datardo_shared::state::JsNumber;
use datardo_shared::js::{js_number_text, locale_compare};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// The color a value takes: the theme's ordinary, warning or danger color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// The ordinary color.
    #[default]
    Ordinary,
    /// The warning color.
    Warning,
    /// The danger color.
    Danger,
}

/// A tile of a section: a label, a value, a smaller line, and the points of its line when it draws one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tile {
    /// Its label.
    pub label: String,
    /// Its value.
    pub value: String,
    /// The smaller line.
    pub line: String,
    /// The color of the value.
    pub tone: Tone,
    /// The points of the tile's line, from 0 (smallest) to 1 (largest); absent with fewer than 2 points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<JsNumber>>,
}

/// A tile, with the ordinary tone unless given.
#[must_use]
pub fn tile(label: &str, value: &str, line: &str, tone: Option<Tone>) -> Tile {
    Tile {
        label: label.to_owned(),
        value: value.to_owned(),
        line: line.to_owned(),
        tone: tone.unwrap_or_default(),
        points: None,
    }
}

/// A control that starts an Operation, with its identifier written whole by its caller, and why it is disabled.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionControl {
    /// Its text.
    pub label: String,
    /// Its identifier, `monitor.step-down@replication`.
    pub element: String,
    /// The Operation it starts.
    pub feature: String,
    /// What the Operation is started with.
    pub args: Json,
    /// Why it is disabled, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_because: Option<String>,
}

/// How a table is sorted: a column, and whether the largest (or Z) comes first.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TableSort<Column> {
    /// The column.
    pub column: Column,
    /// Whether the largest (or Z) comes first.
    pub descending: bool,
}

/// The sort after a click on a header: a new column starts with numbers the largest first and names from A; a second
/// click on the same column reverses.
#[must_use]
pub fn next_sort<Column: PartialEq>(
    current: Option<&TableSort<Column>>,
    column: Column,
    is_name: impl Fn(&Column) -> bool,
) -> TableSort<Column> {
    if let Some(current) = current
        && current.column == column
    {
        return TableSort { column, descending: !current.descending };
    }
    let descending = !is_name(&column);
    TableSort { column, descending }
}

/// A value a table is sorted by: a number or a text.
#[derive(Clone, PartialEq, Debug)]
pub enum SortValue {
    /// A number.
    Number(f64),
    /// A text.
    Text(String),
}

impl SortValue {
    /// The value as JavaScript's `String` writes it.
    fn text(&self) -> String {
        match self {
            Self::Number(number) => js_number_text(*number),
            Self::Text(text) => text.clone(),
        }
    }
}

/// Two values compared for a sort: numbers as numbers, texts by their letters, a missing value last.
#[must_use]
pub fn compare_values(one: Option<&SortValue>, other: Option<&SortValue>) -> Ordering {
    match (one, other) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(SortValue::Number(first)), Some(SortValue::Number(second))) => {
            first.partial_cmp(second).unwrap_or(Ordering::Equal)
        }
        (Some(first), Some(second)) => locale_compare(&first.text(), &second.text()),
    }
}

/// Rows sorted by a value of each, in the order of the sort; rows without the value stay last. The sort is stable,
/// as JavaScript's.
#[must_use]
pub fn sorted_by<Row: Clone>(rows: &[Row], value_of: impl Fn(&Row) -> Option<SortValue>, descending: bool) -> Vec<Row> {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|one, other| {
        let first = value_of(one);
        let second = value_of(other);
        if first.is_none() || second.is_none() {
            return compare_values(first.as_ref(), second.as_ref());
        }
        if descending {
            compare_values(second.as_ref(), first.as_ref())
        } else {
            compare_values(first.as_ref(), second.as_ref())
        }
    });
    sorted
}

/// An error line of a part of a section: the server's message.
#[must_use]
pub fn error_line(failure: Option<&Failure>) -> Option<&str> {
    failure.map(|failure| failure.message.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numbers_texts_and_missing_values() {
        let rows = vec![Some(SortValue::Number(2.0)), None, Some(SortValue::Number(10.0))];
        let sorted = sorted_by(&rows, Clone::clone, true);
        assert_eq!(sorted, vec![Some(SortValue::Number(10.0)), Some(SortValue::Number(2.0)), None]);
        assert_eq!(locale_compare("apple", "Banana"), Ordering::Less);
        assert_eq!(locale_compare("a", "A"), Ordering::Less);
        let first = next_sort(None, "data", |column| *column == "name");
        assert!(first.descending);
        assert!(!next_sort(Some(&first), "data", |column| *column == "name").descending);
    }
}
