//! Ported from `src/features/key/select.ts`
//! Feature: key.select
//!
//! Chooses the keys the next action applies to, and shows what can be done with them. The selection is kept by key
//! name: it survives sorting and **Scan more**; after **Refresh**, a new pattern or a new type, the keys the first run
//! of the new scan does not find leave it; a row marked **gone** leaves it. `Ctrl+A` selects the keys loaded, not
//! those the scan has not reached.

use super::types::{KeyName, hex_of};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The keys selected, by name in hexadecimal, and the row a `Shift` click extends from.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct KeySelection {
    /// The names selected, in hexadecimal.
    pub keys: BTreeSet<String>,
    /// The row a `Shift` click extends from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
}

/// Nothing selected.
#[must_use]
pub fn no_selection() -> KeySelection {
    KeySelection::default()
}

/// What the user does to the selection on the table.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SelectGesture {
    /// A click: selects one row.
    Click {
        /// The row's key.
        key: KeyName,
    },
    /// `Ctrl` and a click: adds or removes one.
    Toggle {
        /// The row's key.
        key: KeyName,
    },
    /// `Shift` and a click: extends to it.
    Extend {
        /// The row's key.
        key: KeyName,
    },
    /// `Ctrl+A`: every loaded key.
    All,
    /// `Esc`: nothing.
    Clear,
    /// A row marked **gone** leaves the selection.
    Gone {
        /// The row's key.
        key: KeyName,
    },
}

fn extended(selection: &KeySelection, key: String, rows: &[String]) -> KeySelection {
    let from = selection.anchor.as_ref().and_then(|anchor| rows.iter().position(|row| row == anchor));
    let to = rows.iter().position(|row| *row == key);
    let (Some(from), Some(to)) = (from, to) else {
        return KeySelection { keys: BTreeSet::from([key.clone()]), anchor: Some(key) };
    };
    let (low, high) = if from <= to { (from, to) } else { (to, from) };
    KeySelection {
        keys: rows.get(low..=high).unwrap_or_default().iter().cloned().collect(),
        anchor: selection.anchor.clone().or(Some(key)),
    }
}

/// The selection after a gesture, the rows being the loaded keys in the order of the table: a click selects one row,
/// `Ctrl` and a click adds or removes one, `Shift` and a click extends to it, `Ctrl+A` selects every loaded key, `Esc`
/// clears.
#[must_use]
pub fn selection_after(selection: &KeySelection, gesture: &SelectGesture, rows: &[KeyName]) -> KeySelection {
    match gesture {
        SelectGesture::Click { key } => {
            let key = hex_of(key.as_slice());
            KeySelection { keys: BTreeSet::from([key.clone()]), anchor: Some(key) }
        }
        SelectGesture::Toggle { key } => {
            let key = hex_of(key.as_slice());
            let mut keys = selection.keys.clone();
            if !keys.remove(&key) {
                keys.insert(key.clone());
            }
            KeySelection { keys, anchor: Some(key) }
        }
        SelectGesture::Extend { key } => {
            let rows: Vec<String> = rows.iter().map(|row| hex_of(row.as_slice())).collect();
            extended(selection, hex_of(key.as_slice()), &rows)
        }
        SelectGesture::All => KeySelection {
            keys: rows.iter().map(|row| hex_of(row.as_slice())).collect(),
            anchor: selection.anchor.clone(),
        },
        SelectGesture::Clear => no_selection(),
        SelectGesture::Gone { key } => {
            let mut keys = selection.keys.clone();
            keys.remove(&hex_of(key.as_slice()));
            KeySelection { keys, anchor: selection.anchor.clone() }
        }
    }
}

/// The selection once a run of the scan ends: the keys it did not find leave it, so that **Refresh**, a new pattern or
/// a new type keep selected the keys still found.
#[must_use]
pub fn selection_found(selection: &KeySelection, rows: &[KeyName]) -> KeySelection {
    let found: BTreeSet<String> = rows.iter().map(|row| hex_of(row.as_slice())).collect();
    let keys: BTreeSet<String> = selection.keys.iter().filter(|key| found.contains(*key)).cloned().collect();
    if keys.len() == selection.keys.len() {
        return selection.clone();
    }
    let anchor = selection.anchor.clone().filter(|anchor| keys.contains(anchor));
    KeySelection { keys, anchor }
}

/// The selected keys in the order of the table: what the actions on several keys receive.
#[must_use]
pub fn selected_in_order(selection: &KeySelection, rows: &[KeyName]) -> Vec<KeyName> {
    rows.iter().filter(|row| selection.keys.contains(&hex_of(row.as_slice()))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::key::sort::{SortColumn, SortDirection, SortableRow, sorted_keys};
    use crate::key::testing::name;
    use datardo_shared::js::text_decode;

    fn rows() -> Vec<KeyName> {
        (0..10).map(|index| name(&format!("k{}", 9 - index))).collect()
    }

    fn text(names: &[KeyName]) -> Vec<String> {
        names.iter().map(|each| text_decode(each.as_slice())).collect()
    }

    fn clicked(gestures: &[SelectGesture]) -> KeySelection {
        gestures.iter().fold(no_selection(), |selection, gesture| selection_after(&selection, gesture, &rows()))
    }

    fn click(key: &str) -> SelectGesture {
        SelectGesture::Click { key: name(key) }
    }

    fn extend(key: &str) -> SelectGesture {
        SelectGesture::Extend { key: name(key) }
    }

    fn toggle(key: &str) -> SelectGesture {
        SelectGesture::Toggle { key: name(key) }
    }

    mod key_select {
        use super::*;

        #[test]
        fn selects_six_keys_with_a_click_and_shift_and_a_click_five_rows_below() {
            let selection = clicked(&[click("k8"), extend("k3")]);
            assert_eq!(text(&selected_in_order(&selection, &rows())), ["k8", "k7", "k6", "k5", "k4", "k3"]);
        }

        #[test]
        fn keeps_the_same_six_keys_selected_when_sorted_by_key() {
            let selection = clicked(&[click("k8"), extend("k3")]);
            let loaded: Vec<SortableRow> =
                rows().into_iter().map(|each| SortableRow { name: each, ..SortableRow::default() }).collect();
            let sorted: Vec<KeyName> = sorted_keys(&loaded, Some(SortColumn::Key), SortDirection::Ascending)
                .into_iter()
                .map(|row| row.name)
                .collect();
            assert_eq!(text(&selected_in_order(&selection, &sorted)), ["k3", "k4", "k5", "k6", "k7", "k8"]);
        }

        #[test]
        fn selects_the_500_keys_loaded_with_ctrl_a() {
            let loaded: Vec<KeyName> = (0..500).map(|index| name(&format!("k{index}"))).collect();
            let selection = selection_after(&no_selection(), &SelectGesture::All, &loaded);
            assert_eq!(selected_in_order(&selection, &loaded).len(), 500);
        }

        #[test]
        fn keeps_selected_after_refresh_the_keys_the_first_run_finds_and_a_key_deleted_meanwhile_leaves_it() {
            let selection = clicked(&[click("k8"), toggle("k2")]);
            assert_eq!(selection.keys.len(), 2);
            assert_eq!(selection_found(&selection, &rows()), selection);
            let left: Vec<KeyName> =
                rows().into_iter().filter(|row| text(std::slice::from_ref(row))[0] != "k8").collect();
            let found = selection_found(&selection, &left);
            assert_eq!(text(&selected_in_order(&found, &rows())), ["k2"]);
            assert_eq!(found.anchor, selection.anchor);
            assert_eq!(selection_found(&selection, &[]), no_selection());
        }

        #[test]
        fn clears_the_selection_with_esc() {
            let selection = clicked(&[click("k8"), toggle("k2")]);
            assert_eq!(selection_after(&selection, &SelectGesture::Clear, &rows()), no_selection());
        }
    }
}
