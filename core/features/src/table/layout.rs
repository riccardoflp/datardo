//! Ported from `src/features/table/layout.ts`
//! Feature: table.layout
//!
//! Applies the remembered layout of a collection to the columns found in a page: the hidden columns removed, the
//! others in the order wanted, the pinned top-level columns first, the widths set by hand.

use super::detect_columns::leaf_count;
use super::types::{ColumnLayout, ColumnNode};
use std::collections::{HashMap, HashSet};

/// The narrowest a column can be made, in px.
pub const NARROWEST_COLUMN: f64 = 40.0;

/// The columns to draw, and how many of the leading leaves are pinned.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Arranged {
    /// The columns to draw.
    pub columns: Vec<ColumnNode>,
    /// How many of the leading leaves are pinned.
    pub pinned: usize,
}

fn ordered(nodes: &[ColumnNode], layout: &ColumnLayout) -> Vec<ColumnNode> {
    let hidden: HashSet<&str> = layout.hidden.iter().flatten().map(String::as_str).collect();
    let mut rank: HashMap<&str, usize> = HashMap::new();
    for (index, key) in layout.order.iter().flatten().enumerate() {
        rank.insert(key.as_str(), index);
    }
    let kept: Vec<ColumnNode> = nodes
        .iter()
        .filter(|node| !hidden.contains(node.key.as_str()))
        .filter_map(|node| match &node.children {
            None => Some(node.clone()),
            Some(children) => {
                let children = ordered(children, layout);
                (!children.is_empty()).then(|| ColumnNode { children: Some(children), ..node.clone() })
            }
        })
        .collect();
    let mut ranked: Vec<(usize, ColumnNode)> = kept
        .into_iter()
        .enumerate()
        .map(|(index, node)| (rank.get(node.key.as_str()).copied().unwrap_or(rank.len() + index), node))
        .collect();
    // A stable sort, as JavaScript's.
    ranked.sort_by_key(|(at, _)| *at);
    ranked.into_iter().map(|(_, node)| node).collect()
}

/// Feature: table.layout
///
/// The tree with the hidden columns removed (a group with every child hidden too), siblings in the order of the layout
/// and those not named after them in their natural order, pinned top-level columns first; and how many leaves are
/// pinned. Keys no column has are ignored.
#[must_use]
pub fn arranged_columns(columns: &[ColumnNode], layout: &ColumnLayout) -> Arranged {
    let sorted = ordered(columns, layout);
    let pinned: HashSet<&str> = layout.pinned.iter().flatten().map(String::as_str).collect();
    let (first, rest): (Vec<ColumnNode>, Vec<ColumnNode>) =
        sorted.into_iter().partition(|node| pinned.contains(node.key.as_str()));
    let count = first.iter().map(leaf_count).sum();
    Arranged { columns: first.into_iter().chain(rest).collect(), pinned: count }
}

/// The width of a leaf: the one set by hand, never less than 40 px; `None` for the automatic width.
#[must_use]
pub fn column_width(layout: &ColumnLayout, key: &str) -> Option<f64> {
    let width = layout.widths.as_ref()?.get(key)?.0;
    Some(if width.is_nan() { f64::NAN } else { NARROWEST_COLUMN.max(width) })
}

fn siblings_of<'a>(nodes: &'a [ColumnNode], key: &str) -> Option<&'a [ColumnNode]> {
    if nodes.iter().any(|node| node.key == key) {
        return Some(nodes);
    }
    nodes.iter().find_map(|node| node.children.as_deref().and_then(|children| siblings_of(children, key)))
}

/// A move of a column before or after another.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ColumnMove {
    /// The column moved.
    pub source: String,
    /// The column it is dropped on.
    pub target: String,
    /// After the target, else before.
    pub after: bool,
}

/// The layout with `source` moved before or after `target` among its siblings, `target` counting as the sibling group
/// it is in; next to a pinned top-level column it is pinned, next to one that is not it is unpinned. `None` when
/// `target` is not at the level of `source`.
#[must_use]
pub fn moved_layout(columns: &[ColumnNode], layout: &ColumnLayout, change: &ColumnMove) -> Option<ColumnLayout> {
    let ColumnMove { source, target, after } = change;
    let siblings = siblings_of(columns, source)?;
    let destination = siblings
        .iter()
        .find(|node| *target == node.key || target.starts_with(&format!("{}.", node.key)))
        .filter(|node| node.key != *source)?;
    let mut keys: Vec<String> = siblings.iter().map(|node| node.key.clone()).filter(|key| key != source).collect();
    let at = keys.iter().position(|key| *key == destination.key).map_or(0, |at| at + usize::from(*after));
    keys.insert(at.min(keys.len()), source.clone());
    let mut order: Vec<String> = layout.order.iter().flatten().filter(|key| !keys.contains(key)).cloned().collect();
    order.extend(keys.iter().cloned());
    if !std::ptr::eq(siblings, columns) {
        return Some(ColumnLayout { order: Some(order), ..layout.clone() });
    }
    let mut pinned: Vec<String> = layout.pinned.clone().unwrap_or_default();
    if pinned.contains(&destination.key) {
        if !pinned.contains(source) {
            pinned.push(source.clone());
        }
    } else {
        pinned.retain(|key| key != source);
    }
    let pinned = keys.iter().filter(|key| pinned.contains(key)).cloned().collect();
    Some(ColumnLayout { order: Some(order), pinned: Some(pinned), ..layout.clone() })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests {
    use crate::connection::testing::from_json;
    use crate::table::detect_columns::columns_of_documents;
    use crate::table::testing::people;
    use crate::table::types::{ColumnLayout, ColumnNode};

    /// The columns of the three people with `address` expanded.
    pub(crate) fn address_expanded() -> Vec<ColumnNode> {
        columns_of_documents(&people(), &["address"])
    }

    /// A layout from JSON.
    pub(crate) fn layout(value: serde_json::Value) -> ColumnLayout {
        from_json(value)
    }

    mod table_layout {
        use super::super::*;
        use super::{address_expanded, layout};
        use crate::table::testing::leaf_keys;
        use serde_json::json;

        fn moved(source: &str, target: &str, after: bool) -> ColumnMove {
            ColumnMove { source: source.to_owned(), target: target.to_owned(), after }
        }

        #[test]
        fn gives_the_natural_leaves_for_an_empty_layout() {
            let arranged = arranged_columns(&address_expanded(), &layout(json!({})));
            assert_eq!(
                leaf_keys(&arranged.columns),
                ["_id", "name", "address.city", "address.zip", "address.geo", "items", "tags", "email"]
            );
            assert_eq!(arranged.pinned, 0);
        }

        #[test]
        fn hides_pins_and_orders_as_the_worked_example_says() {
            let arranged = arranged_columns(
                &address_expanded(),
                &layout(json!({ "hidden": ["name", "address.zip"], "pinned": ["tags"], "order": ["email", "_id"] })),
            );
            assert_eq!(leaf_keys(&arranged.columns), ["tags", "email", "_id", "address.city", "address.geo", "items"]);
            assert_eq!(arranged.pinned, 1);
        }

        #[test]
        fn writes_the_order_of_the_siblings_on_a_move() {
            let columns = address_expanded();
            assert_eq!(
                moved_layout(&columns, &layout(json!({})), &moved("tags", "name", false)).unwrap().order.unwrap(),
                ["_id", "tags", "name", "address", "items", "email"]
            );
            let pinned =
                moved_layout(&columns, &layout(json!({ "pinned": ["_id"] })), &moved("tags", "_id", true)).unwrap();
            assert_eq!(pinned.pinned.unwrap(), ["_id", "tags"]);
            assert_eq!(
                moved_layout(&columns, &layout(json!({})), &moved("address.zip", "address.city", false))
                    .unwrap()
                    .order
                    .unwrap(),
                ["address.zip", "address.city", "address.geo"]
            );
            assert_eq!(moved_layout(&columns, &layout(json!({})), &moved("address.zip", "name", false)), None);
        }

        #[test]
        fn keeps_a_hidden_key_no_column_has_removes_a_group_whose_children_are_all_hidden_widths_are_at_least_40() {
            let columns = address_expanded();
            assert_eq!(
                leaf_keys(&arranged_columns(&columns, &layout(json!({ "hidden": ["phone"] }))).columns).len(),
                8
            );
            let hidden = arranged_columns(
                &columns,
                &layout(json!({ "hidden": ["address.city", "address.zip", "address.geo"] })),
            );
            assert!(!hidden.columns.iter().any(|node| node.key == "address"));
            assert_eq!(column_width(&layout(json!({ "widths": { "name": 10 } })), "name"), Some(40.0));
            assert_eq!(column_width(&layout(json!({})), "name"), None);
        }
    }
}
