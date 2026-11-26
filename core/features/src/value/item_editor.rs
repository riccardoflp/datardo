//! Ported from `src/features/value/item-editor.ts`
//! Feature: value.item-editor — the editor that opens over a cell of a value's table, for one field's value or name,
//! one element or one score: the item whole, in the format `value.format` gives it (an item that is not text in
//! **Hex**, as pairs of digits), with the hint of its keys, or the problem of what is typed in its place. A long item,
//! or one of several lines, opens the same editor as a dialog.

use super::format::{Form, Format, decided_format, hex_pairs, shown};
use super::text::view_text;
use super::typed_bytes::{Typed, typed_bytes};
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

/// An item longer than 200 characters (Datardo's choice), or of several lines, is edited in a dialog.
pub const LONGEST_IN_CELL: usize = 200;

/// What the editor is opened on and what has been typed in it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ItemEditorState {
    /// The cell.
    pub cell: EditedCell,
    /// The bytes of the item; for a score, its text as UTF-8.
    pub bytes: Vec<u8>,
    /// The name of the item, for the dialog's title.
    pub name: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The format chosen with **Text**, **JSON** or **Hex**; none for the one `value.format` decides.
    pub choice: Option<Format>,
    /// The text in the editor, once the user typed.
    pub typed: Option<String>,
    /// What the write refused, shown with the editor still open.
    pub refused: Option<String>,
}

/// A control of the editor and the feature it starts, with its identifier.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct EditorControl {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// Its identifier.
    pub element: String,
}

/// How the editor opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum EditorAs {
    Cell,
    Dialog,
}

/// The kind of the line under the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum LineKind {
    Hint,
    Problem,
}

/// The line under the editor.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct EditorLine {
    /// Its kind.
    pub kind: LineKind,
    /// Its text.
    pub text: String,
}

/// What the editor shows when it is open.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpenEditor {
    /// Always true.
    pub open: bool,
    /// In the cell or in a dialog.
    #[serde(rename = "as")]
    pub as_: EditorAs,
    /// The dialog's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The format; none for a score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    /// The item as it opens, selected.
    pub text: String,
    /// **Text**, **JSON**, **Hex**; none for a score, which is typed as a number.
    pub formats: Vec<EditorControl>,
    /// The hint of the keys, or what cannot be read or what the write refused, in its place.
    pub line: EditorLine,
    /// The save control.
    pub save: EditorControl,
}

/// What the editor shows: nothing (`{ open: false }`), or the editor.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ItemEditorView {
    /// Closed.
    Closed {
        /// Always false.
        open: bool,
    },
    /// Open.
    Open(Box<OpenEditor>),
}

fn control(label: &str, feature: &str, element: &str) -> EditorControl {
    EditorControl { label: label.to_owned(), feature: feature.to_owned(), element: element.to_owned() }
}

/// The write of each cell, with the identifier of its control in the editor.
fn save_of(cell: EditedCell) -> EditorControl {
    match cell {
        EditedCell::Value => control(view_text::SAVE, "value.edit-field", "value.edit-field@editor"),
        EditedCell::Name => control(view_text::SAVE, "value.rename-field", "value.rename-field@editor"),
        EditedCell::Element => control(view_text::SAVE, "value.edit-element", "value.edit-element@editor"),
        EditedCell::Score => control(view_text::SAVE, "value.change-score", "value.change-score@editor"),
    }
}

fn formats() -> Vec<EditorControl> {
    vec![
        control("Text", "value.format", "value.format@editor"),
        control("JSON", "value.format", "value.format@editor"),
        control("Hex", "value.format", "value.format@editor"),
    ]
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

/// Feature: value.item-editor — what the editor shows over a cell, or nothing on a read-only connection.
#[must_use]
pub fn view(state: &ItemEditorState) -> ItemEditorView {
    if state.read_only {
        return ItemEditorView::Closed { open: false };
    }
    let score = state.cell == EditedCell::Score;
    let format = if score { Format::Text } else { state.choice.unwrap_or_else(|| decided_format(&state.bytes)) };
    let text = editor_text(&state.bytes, format);
    let typed = state.typed.clone().unwrap_or_else(|| text.clone());
    let problem = state.refused.clone().or_else(|| {
        if score {
            return None;
        }
        match typed_bytes(&typed, format, Some(&state.bytes)) {
            Typed::Problem(problem) => Some(problem),
            Typed::Bytes { .. } => None,
        }
    });
    let long = text.chars().count() > LONGEST_IN_CELL || text.contains('\n');
    ItemEditorView::Open(Box::new(OpenEditor {
        open: true,
        as_: if long { EditorAs::Dialog } else { EditorAs::Cell },
        title: long.then(|| view_text::edit_dialog(&state.name)),
        format: (!score).then_some(format),
        text,
        formats: if score { vec![] } else { formats() },
        line: match problem {
            None => EditorLine { kind: LineKind::Hint, text: view_text::HINT.to_owned() },
            Some(problem) => EditorLine { kind: LineKind::Problem, text: problem },
        },
        save: save_of(state.cell),
    }))
}

#[cfg(test)]
mod tests {
    mod value_item_editor {
        use super::super::*;
        use crate::value::testing::{bytes, utf8};
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn base() -> ItemEditorState {
            ItemEditorState {
                cell: EditedCell::Value,
                bytes: utf8("Ada"),
                name: "nickname".to_owned(),
                read_only: false,
                choice: None,
                typed: None,
                refused: None,
            }
        }

        fn open(view: ItemEditorView) -> OpenEditor {
            match view {
                ItemEditorView::Open(editor) => *editor,
                ItemEditorView::Closed { .. } => panic!("closed"),
            }
        }

        #[test]
        fn opens_on_ada_with_ada_selected_and_the_hint_of_the_keys() {
            let view = open(view(&base()));
            assert_eq!(view.text, "Ada");
            assert_eq!(view.as_, EditorAs::Cell);
            assert_eq!(
                to_json(&view.line),
                json!({ "kind": "hint", "text": "Enter to save · Shift+Enter new line · Esc to cancel" })
            );
            assert_eq!(view.save.element, "value.edit-field@editor");
        }

        #[test]
        fn opens_00_ff_in_hex() {
            let view = open(view(&ItemEditorState { bytes: bytes("00 ff"), ..base() }));
            assert_eq!((view.format, view.text.as_str()), (Some(Format::Hex), "00 ff"));
        }

        #[test]
        fn shows_the_problem_of_0_ff_in_hex_in_the_place_of_the_hint() {
            let view = open(view(&ItemEditorState { bytes: bytes("00 ff"), typed: Some("0 ff".to_owned()), ..base() }));
            assert_eq!(
                to_json(&view.line),
                json!({ "kind": "problem", "text": "Hexadecimal needs two digits a byte: 3 digits found." })
            );
        }

        #[test]
        fn opens_a_value_of_5_000_characters_in_the_dialog_edit_the_value_of_name() {
            let state = ItemEditorState { name: "name".to_owned(), bytes: utf8(&"x".repeat(5000)), ..base() };
            let view = open(view(&state));
            assert_eq!((view.as_, view.title.as_deref()), (EditorAs::Dialog, Some("Edit the value of name")));
        }

        #[test]
        fn opens_no_editor_on_a_read_only_connection() {
            assert_eq!(to_json(&view(&ItemEditorState { read_only: true, ..base() })), json!({ "open": false }));
        }
    }
}
