//! Ported from `src/features/field/layout-follows.ts`
//! Feature: field.layout-follows. After a rename the column keeps its layout under the new name; after a removal its
//! layout is dropped. The expanded columns are renamed the same way and saved with the layout.

use datardo_shared::json::JsonObject;
use datardo_shared::state::{JsNumber, Record};
use serde::{Deserialize, Serialize};

/// What Datardo remembers of the columns of a collection (`table.columns`): hidden, order, pinned, widths; and what
/// else the layout holds, kept as it is.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ColumnsLayout {
    /// The hidden columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<String>>,
    /// Keys in the order the user put them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    /// Top-level columns kept at the left while the others scroll sideways.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<String>>,
    /// Widths set by hand, in px, by key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widths: Option<Record<JsNumber>>,
    /// The columns of sub-documents and arrays shown as groups of child columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<Vec<String>>,
    /// What else the layout holds.
    #[serde(flatten)]
    pub other: JsonObject,
}

/// Feature: field.layout-follows — `key` after the field `from` was renamed to `to`: the field itself and the columns
/// below it follow; `None` when it was removed (no `to`). A key that only starts with the same letters stays.
#[must_use]
pub fn renamed_key(key: &str, from: &str, to: Option<&str>) -> Option<String> {
    let below = key.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('.'));
    match below {
        None => Some(key.to_owned()),
        Some(rest) => to.map(|to| format!("{to}{rest}")),
    }
}

/// The keys renamed, one of each, in their order.
fn renamed_keys(keys: &[String], from: &str, to: Option<&str>) -> Vec<String> {
    let mut renamed: Vec<String> = Vec::new();
    for key in keys.iter().filter_map(|key| renamed_key(key, from, to)) {
        if !renamed.contains(&key) {
            renamed.push(key);
        }
    }
    renamed
}

fn renamed_widths(widths: &Record<JsNumber>, from: &str, to: Option<&str>) -> Record<JsNumber> {
    let mut renamed = Record::new();
    for (key, width) in widths.iter() {
        if let Some(next) = renamed_key(key, from, to) {
            renamed.insert(next, *width);
        }
    }
    renamed
}

/// Feature: field.layout-follows — the layout after the field `from` was renamed to `to`, or removed without `to`. The
/// hidden columns, the order and the expanded columns are renamed and keep one of each key; the pinned columns are
/// renamed and keep only top-level keys; the widths move to the new keys. What else the layout holds is kept.
#[must_use]
pub fn renamed_layout(layout: &ColumnsLayout, from: &str, to: Option<&str>) -> ColumnsLayout {
    ColumnsLayout {
        hidden: layout.hidden.as_ref().map(|keys| renamed_keys(keys, from, to)),
        order: layout.order.as_ref().map(|keys| renamed_keys(keys, from, to)),
        pinned: layout
            .pinned
            .as_ref()
            .map(|keys| renamed_keys(keys, from, to).into_iter().filter(|key| !key.contains('.')).collect()),
        widths: layout.widths.as_ref().map(|widths| renamed_widths(widths, from, to)),
        expanded: layout.expanded.as_ref().map(|keys| renamed_keys(keys, from, to)),
        other: layout.other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layout_of(value: serde_json::Value) -> ColumnsLayout {
        serde_json::from_value(value).unwrap_or_default()
    }

    fn json_of(layout: &ColumnsLayout) -> serde_json::Value {
        serde_json::to_value(layout).unwrap_or_default()
    }

    mod field_layout_follows {
        use super::*;

        #[test]
        fn renames_a_key_below_the_field() {
            assert_eq!(renamed_key("addr.city", "addr", Some("address")).as_deref(), Some("address.city"));
        }

        #[test]
        fn keeps_another_key_also_one_that_only_starts_with_the_same_letters() {
            assert_eq!(renamed_key("name", "addr", Some("address")).as_deref(), Some("name"));
            assert_eq!(renamed_key("address", "addr", Some("location")).as_deref(), Some("address"));
        }

        #[test]
        fn drops_a_removed_key() {
            assert_eq!(renamed_key("tmp", "tmp", None), None);
        }

        #[test]
        fn unpins_a_field_moved_below_the_top_level() {
            let layout = renamed_layout(&layout_of(json!({ "pinned": ["name", "email"] })), "name", Some("info.name"));
            assert_eq!(layout.pinned, Some(vec!["email".to_owned()]));
        }

        #[test]
        fn keeps_a_hidden_column_hidden_under_its_new_name_with_the_same_width() {
            let layout = renamed_layout(
                &layout_of(json!({ "hidden": ["name"], "widths": { "name": 180, "email": 90 } })),
                "name",
                Some("fullName"),
            );
            assert_eq!(json_of(&layout), json!({ "hidden": ["fullName"], "widths": { "fullName": 180, "email": 90 } }));
        }

        #[test]
        fn keeps_the_place_and_the_pin_of_a_renamed_column() {
            let layout = renamed_layout(
                &layout_of(json!({ "order": ["email", "name"], "pinned": ["name"] })),
                "name",
                Some("fullName"),
            );
            assert_eq!(json_of(&layout), json!({ "order": ["email", "fullName"], "pinned": ["fullName"] }));
        }

        #[test]
        fn keeps_an_expanded_column_expanded_under_its_new_name() {
            let layout = renamed_layout(
                &layout_of(json!({ "expanded": ["addr"], "widths": { "addr.city": 120 } })),
                "addr",
                Some("address"),
            );
            assert_eq!(json_of(&layout), json!({ "expanded": ["address"], "widths": { "address.city": 120 } }));
        }

        #[test]
        fn leaves_no_key_of_tmp_after_it_is_removed() {
            let layout = renamed_layout(
                &layout_of(json!({
                    "hidden": ["tmp", "a"],
                    "order": ["tmp.x", "tmp", "b"],
                    "pinned": ["tmp"],
                    "widths": { "tmp": 40, "tmp.x": 50, "tmpx": 60 },
                    "expanded": ["tmp"],
                })),
                "tmp",
                None,
            );
            assert_eq!(
                json_of(&layout),
                json!({ "hidden": ["a"], "order": ["b"], "pinned": [], "widths": { "tmpx": 60 }, "expanded": [] })
            );
        }

        #[test]
        fn keeps_one_of_each_key_when_two_become_the_same() {
            let layout = renamed_layout(&layout_of(json!({ "order": ["a", "b"] })), "a", Some("b"));
            assert_eq!(layout.order, Some(vec!["b".to_owned()]));
        }
    }
}
