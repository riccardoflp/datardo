//! Ported from `src/features/compare/page/inspector.ts`
//! What the inspector island shows for a selected row of the comparison page (`compare.show`): the fields of a
//! different document with their two values, or the whole document of a row on one side only.

use super::super::field_diff::{FIELD_ORDER_PATH, FieldRow, relaxed_value_text};
use super::super::read_details::{DetailEntry, SelectedDocument};
use super::super::text;
use super::super::types::Side;
use crate::query::format::{Layout, formatted_value};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// A cell of a side: the value in mongosh syntax with its type when the types are the only difference, or `—`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ValueCell {
    /// The value, or `—`.
    pub text: String,
    /// The BSON type, when the types are the only difference.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The tooltip of a missing field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// A row of the table of a different document; the row `(field order)` has one sentence across the two values.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FieldRowView {
    /// A field with its two values.
    Field {
        /// The path.
        path: String,
        /// The left value.
        left: ValueCell,
        /// The right value.
        right: ValueCell,
    },
    /// The row `(field order)`.
    FieldOrder {
        /// The path, `(field order)`.
        path: String,
        /// The sentence across the two values.
        text: String,
    },
}

/// A button that opens a side's document.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpenButton {
    /// **Open left**, **Open right**.
    pub label: String,
    /// The side.
    pub side: Side,
}

/// The button that copies the document.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CopyButton {
    /// **Copy**.
    pub label: String,
    /// What it copies.
    pub text: String,
}

/// What the inspector shows of a selected row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InspectorView {
    /// A different document.
    Different {
        /// The heads of the table.
        columns: [String; 3],
        /// The rows.
        rows: Vec<FieldRowView>,
        /// **Open left** and **Open right**.
        open: Vec<OpenButton>,
    },
    /// A document on one side only.
    OneSide {
        /// The side it is on.
        side: Side,
        /// *Missing on the right side*.
        missing: String,
        /// The button that opens it.
        open: OpenButton,
        /// The document whole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        document: Option<String>,
        /// The sentence that says it is gone, or the server's message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// The button that copies it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<CopyButton>,
    },
}

/// The document read when a row was selected: found, gone, or the server's error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum InspectorRead {
    /// The document.
    Document {
        /// The document, canonical Extended JSON.
        document: Json,
    },
    /// The document is gone.
    Gone {
        /// *The document no longer exists.*
        message: String,
    },
    /// The read failed.
    Error {
        /// The server's message.
        message: String,
    },
}

impl From<SelectedDocument> for InspectorRead {
    fn from(selected: SelectedDocument) -> Self {
        match selected {
            SelectedDocument::Document { document } => Self::Document { document },
            SelectedDocument::Gone { message } => Self::Gone { message },
        }
    }
}

fn cell(value: Option<&Json>, kind: Option<&String>) -> ValueCell {
    let Some(value) = value else {
        return ValueCell {
            text: text::inspector::MISSING.to_owned(),
            kind: None,
            hint: Some(text::inspector::MISSING_HINT.to_owned()),
        };
    };
    // Values that differ only by type are written as relaxed Extended JSON shows them, with the type beside them.
    match kind {
        None => ValueCell { text: formatted_value(value, Layout::OneLine, None), kind: None, hint: None },
        Some(kind) => ValueCell { text: relaxed_value_text(value), kind: Some(kind.clone()), hint: None },
    }
}

fn open_button(side: Side) -> OpenButton {
    let label = match side {
        Side::Left => text::inspector::OPEN_LEFT,
        Side::Right => text::inspector::OPEN_RIGHT,
    };
    OpenButton { label: label.to_owned(), side }
}

fn row_view(row: &FieldRow) -> FieldRowView {
    if row.path == FIELD_ORDER_PATH {
        return FieldRowView::FieldOrder { path: row.path.clone(), text: text::inspector::FIELD_ORDER.to_owned() };
    }
    let [left, right] = match &row.types {
        Some([left, right]) => [Some(left), Some(right)],
        None => [None, None],
    };
    FieldRowView::Field {
        path: row.path.clone(),
        left: cell(row.left.as_ref(), left),
        right: cell(row.right.as_ref(), right),
    }
}

/// The inspector of a different document.
fn different_view(rows: &[FieldRow]) -> InspectorView {
    InspectorView::Different {
        columns: [
            text::inspector::FIELD.to_owned(),
            text::inspector::LEFT.to_owned(),
            text::inspector::RIGHT.to_owned(),
        ],
        rows: rows.iter().map(row_view).collect(),
        open: vec![open_button(Side::Left), open_button(Side::Right)],
    }
}

/// The inspector of a row on one side only, with the document read when the row was selected, when it was.
fn one_side_view(side: Side, read: Option<&InspectorRead>) -> InspectorView {
    let other = match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    };
    let (document, message, copy) = match read {
        None => (None, None, None),
        Some(InspectorRead::Gone { message } | InspectorRead::Error { message }) => (None, Some(message.clone()), None),
        Some(InspectorRead::Document { document }) => {
            let document = formatted_value(document, Layout::Pretty, None);
            let copy = CopyButton { label: text::inspector::COPY.to_owned(), text: document.clone() };
            (Some(document), None, Some(copy))
        }
    };
    InspectorView::OneSide {
        side,
        missing: text::inspector::missing_on(other),
        open: open_button(side),
        document,
        message,
        copy,
    }
}

/// What the inspector island shows for the selected entry.
#[must_use]
pub fn inspector_view(entry: &DetailEntry, read: Option<&InspectorRead>) -> InspectorView {
    match entry {
        DetailEntry::Different { rows, .. } => different_view(rows),
        DetailEntry::OnlyLeft { .. } => one_side_view(Side::Left, read),
        DetailEntry::OnlyRight { .. } => one_side_view(Side::Right, read),
    }
}
