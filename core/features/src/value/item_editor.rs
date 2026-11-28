//! Ported from `src/features/value/item-editor.ts`
//! Feature: value.item-editor — the editor that opens over a cell of a value's table, for one field's value or name,
//! one element or one score: the item whole, in the format `value.format` gives it (an item that is not text in
//! **Hex**, as pairs of digits), with the hint of its keys, or the problem of what is typed in its place. A long item,
//! or one of several lines, opens the same editor as a dialog.

use super::format::{Form, Format, hex_pairs, shown};
use super::text::view_text;
use super::types::ValueType;
use serde::{Deserialize, Serialize};

/// The cells an editor opens on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum EditedCell {
    Value,
    Name,
    Element,
    Score,
}

/// The item as the editor opens it: hexadecimal as pairs of digits, text and JSON as `value.format` writes them.
#[must_use]
pub fn editor_text(bytes: &[u8], format: Format) -> String {
    if format == Format::Hex { hex_pairs(bytes) } else { shown(bytes, Some(format), Form::Full).text }
}

/// Whether a cell of a table can be edited, and the tooltip of one that cannot.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct CellEditing {
    /// The cell an editor opens on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<EditedCell>,
    /// The tooltip of a cell that cannot be edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// Whether a cell of a table can be edited, and the tooltip of one that cannot.
#[must_use]
pub fn cell_editing(type_: ValueType, column: &str, read_only: bool) -> CellEditing {
    let tooltip = |text: &str| CellEditing { cell: None, tooltip: Some(text.to_owned()) };
    if type_ == ValueType::Set {
        return tooltip(view_text::MEMBER_FIXED);
    }
    if type_ == ValueType::Stream {
        return tooltip(view_text::ENTRY_FIXED);
    }
    if type_ == ValueType::Zset && column == "Member" {
        return tooltip(view_text::MEMBER_FIXED);
    }
    if read_only {
        return CellEditing::default();
    }
    let cell = match column {
        "Field" => Some(EditedCell::Name),
        "Value" => Some(EditedCell::Value),
        "Element" => Some(EditedCell::Element),
        "Score" => Some(EditedCell::Score),
        _ => None,
    };
    CellEditing { cell, tooltip: None }
}

#[cfg(test)]
mod tests {
    mod value_item_editor {
        use super::super::*;
        use crate::value::format::decided_format;
        use crate::value::testing::{bytes, utf8};
        use crate::value::typed_bytes::{Typed, typed_bytes};

        #[test]
        fn opens_ada_as_ada() {
            assert_eq!(editor_text(&utf8("Ada"), decided_format(&utf8("Ada"))), "Ada");
        }

        #[test]
        fn opens_00_ff_in_hex() {
            let item = bytes("00 ff");
            assert_eq!(decided_format(&item), Format::Hex);
            assert_eq!(editor_text(&item, Format::Hex), "00 ff");
        }

        #[test]
        fn finds_the_problem_of_0_ff_in_hex() {
            let item = bytes("00 ff");
            let Typed::Problem(problem) = typed_bytes("0 ff", Format::Hex, Some(&item)) else {
                panic!("Expected a problem")
            };
            assert_eq!(problem, "Hexadecimal needs two digits a byte: 3 digits found.");
        }
    }
}
