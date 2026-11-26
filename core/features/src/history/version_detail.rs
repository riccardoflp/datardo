//! Ported from `src/features/history/version-detail.ts`
//! Feature: history.version-detail
//!
//! Shows, in the inspector island, the write selected on the document history page: its time, the buttons that restore
//! or copy its version, the notes that apply, the difference from the version before (`history.diff`) as a table
//! **field**, **before**, **after**, and the document after the write in mongosh syntax with `?` for its unknown
//! values. Nothing in it can be edited. `Enter` on the selected write shows the island and moves the focus into it.

use super::text::{detail_text, show_text};
use super::time::time_text::local_date_time;
use super::types::{DiffRow, DiffSide, DocumentVersion, VersionState, WriteKind, is_unknown};
use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A part of a text in mongosh syntax: plain text, or a value that is not known, drawn as `?` with its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TextSegment {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// A value that is not known.
    Unknown {
        /// `?`.
        text: String,
        /// Its tooltip.
        tooltip: String,
    },
}

/// A control of the detail: its text, its identifier with its place, and the feature it starts with what.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DetailControl {
    /// Its text.
    pub label: String,
    /// Its identifier with its place.
    pub element: String,
    /// The feature it starts.
    pub feature: String,
    /// With what.
    pub args: Json,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Whether it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

/// One cell of the table of the difference.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DiffCell {
    /// A value.
    Value {
        /// Its text.
        segments: Vec<TextSegment>,
        /// Its type, when two values look the same.
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        type_: Option<String>,
    },
    /// A value that is not known.
    Unknown {
        /// `?`.
        text: String,
        /// Its tooltip.
        tooltip: String,
    },
    /// A field that is missing.
    Missing {
        /// `—`.
        text: String,
        /// Its tooltip.
        tooltip: String,
    },
}

/// What a line of the table says of its field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum DiffLineKind {
    Added,
    Removed,
    Changed,
}

/// One line of the table: a field added, removed or changed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DiffLine {
    /// The field path.
    pub field: String,
    /// Added, removed or changed.
    pub kind: DiffLineKind,
    /// Before.
    pub before: DiffCell,
    /// After.
    pub after: DiffCell,
}

/// The table of the difference.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DiffTable {
    /// The headers of its columns.
    pub columns: Vec<String>,
    /// Its lines.
    pub lines: Vec<DiffLine>,
}

/// The document after the write.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DetailDocument {
    /// Its title.
    pub title: String,
    /// Whether it is shown open.
    pub open: bool,
    /// Its text.
    pub segments: Vec<TextSegment>,
}

/// What the detail shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum VersionDetailView {
    /// No write is selected.
    NothingSelected {
        /// What is said.
        text: String,
    },
    /// The page loads or failed.
    Empty,
    /// The selected write.
    Version {
        /// Its time.
        heading: String,
        /// Restore and copy.
        buttons: Vec<DetailControl>,
        /// The notes that apply.
        notes: Vec<String>,
        /// The difference from the version before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        table: Option<DiffTable>,
        /// That no field changed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        no_change: Option<String>,
        /// The document after the write.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        document: Option<DetailDocument>,
    },
}

/// What the detail is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionDetailInput {
    /// The page loads or failed: the detail is empty.
    pub page_ready: bool,
    /// The selected version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<DocumentVersion>,
    /// Whether the version is the current one: the newest, of a document that exists.
    pub current: bool,
    /// Whether the document exists now.
    pub exists: bool,
    /// The title of the operation of the undo history that made the write (`history.own-writes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_title: Option<String>,
    /// The name of the connection when it is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    /// Whether the history is being read: the restore buttons wait.
    pub loading: bool,
    /// The time zone, in minutes east of UTC.
    pub offset_minutes: f64,
}

/// The text that stands for an unknown value while a value is written, then cut out: `JSON.stringify("\u0000?")`.
const UNKNOWN_TOKEN: &str = "\"\\u0000?\"";

fn with_tokens(value: &Json) -> Json {
    if is_unknown(Some(value)) {
        return Json::String("\u{0}?".to_owned());
    }
    match value {
        Json::Array(items) => Json::Array(items.iter().map(with_tokens).collect()),
        Json::Object(object) => {
            Json::Object(object.iter().map(|(key, item)| (key.clone(), with_tokens(item))).collect())
        }
        _ => value.clone(),
    }
}

fn unknown_segment() -> TextSegment {
    TextSegment::Unknown {
        text: detail_text::UNKNOWN_VALUE.to_owned(),
        tooltip: detail_text::UNKNOWN_VALUE_TIP.to_owned(),
    }
}

/// A value in mongosh syntax on several lines, with its unknown values as `?` segments.
#[must_use]
pub fn value_segments(value: &Json, width: usize) -> Vec<TextSegment> {
    let text = formatted_value(&with_tokens(value), Layout::Pretty { width, level: None });
    let mut segments = Vec::new();
    for (index, part) in text.split(UNKNOWN_TOKEN).enumerate() {
        if index > 0 {
            segments.push(unknown_segment());
        }
        if !part.is_empty() {
            segments.push(TextSegment::Text { text: part.to_owned() });
        }
    }
    segments
}

fn cell_of(side: Option<&DiffSide>, type_: Option<&String>) -> DiffCell {
    match side {
        None => {
            DiffCell::Missing { text: detail_text::MISSING.to_owned(), tooltip: detail_text::MISSING_TIP.to_owned() }
        }
        Some(DiffSide::Unknown) => DiffCell::Unknown {
            text: detail_text::UNKNOWN_VALUE.to_owned(),
            tooltip: detail_text::UNKNOWN_VALUE_TIP.to_owned(),
        },
        Some(DiffSide::Value { value }) => {
            DiffCell::Value { segments: value_segments(value, 70), type_: type_.cloned() }
        }
    }
}

/// A row of the difference as a line of the table: added when only after, removed when only before.
#[must_use]
pub fn diff_line(row: &DiffRow) -> DiffLine {
    let kind = if row.before.is_none() {
        DiffLineKind::Added
    } else if row.after.is_none() {
        DiffLineKind::Removed
    } else {
        DiffLineKind::Changed
    };
    DiffLine {
        field: row.path.clone(),
        kind,
        before: cell_of(row.before.as_ref(), row.types.as_ref().map(|types| &types.0)),
        after: cell_of(row.after.as_ref(), row.types.as_ref().map(|types| &types.1)),
    }
}

fn restore_button(input: &VersionDetailInput, version: &DocumentVersion) -> Vec<DetailControl> {
    if version.state != VersionState::Exact || input.current {
        return Vec::new();
    }
    let writable = if input.exists { show_text::RESTORE_TIP } else { show_text::INSERT_AGAIN_TIP };
    vec![DetailControl {
        label: (if input.exists { detail_text::RESTORE } else { detail_text::INSERT_AGAIN }).to_owned(),
        element: "document.restore-version@inspector".to_owned(),
        feature: "document.restore-version".to_owned(),
        args: json!({ "key": version.key }),
        tooltip: Some(input.read_only.as_deref().map_or_else(|| writable.to_owned(), show_text::read_only)),
        disabled: (input.loading || input.read_only.is_some()).then_some(true),
    }]
}

fn copy_button(version: &DocumentVersion) -> Vec<DetailControl> {
    let Some(document) = version.document.as_ref().filter(|_| version.state == VersionState::Exact) else {
        return Vec::new();
    };
    vec![DetailControl {
        label: detail_text::COPY.to_owned(),
        element: "history.copy-version@inspector".to_owned(),
        feature: "history.copy-version".to_owned(),
        args: json!({ "document": document, "state": version.state }),
        tooltip: Some(detail_text::COPY_TIP.to_owned()),
        disabled: None,
    }]
}

fn notes_of(version: &DocumentVersion, own_title: Option<&str>) -> Vec<String> {
    let mut notes = Vec::new();
    if version.state == VersionState::Partial {
        notes.push(detail_text::partial(&version.unknown.clone().unwrap_or_default().join(", ")));
    }
    if version.state == VersionState::Unknown {
        notes.push(detail_text::UNKNOWN.to_owned());
    }
    if let Some(mismatch) = &version.mismatch {
        notes.push(detail_text::mismatch(mismatch));
    }
    if let Some(title) = own_title {
        notes.push(detail_text::datardo(title));
    }
    notes
}

/// The text of an oplog timestamp, as mongosh writes it.
#[must_use]
pub fn timestamp_text(t: f64, i: f64) -> String {
    format!("Timestamp({{ t: {}, i: {} }})", js_number_text(t), js_number_text(i))
}

/// The time of a write: its wall clock time, or the seconds of its oplog timestamp.
#[must_use]
pub fn write_time(version: &DocumentVersion) -> f64 {
    version.write.wall.unwrap_or(version.write.t * 1000.0)
}

fn document_of(version: &DocumentVersion) -> Option<DetailDocument> {
    let document: &JsonObject = version.document.as_ref()?;
    let partial = match version.state {
        VersionState::Exact => false,
        VersionState::Partial => true,
        VersionState::Absent | VersionState::Unknown => return None,
    };
    Some(DetailDocument {
        title: (if partial { detail_text::PARTIAL_DOCUMENT } else { detail_text::DOCUMENT }).to_owned(),
        open: version.diff.is_empty(),
        segments: value_segments(&Json::Object(document.clone()), PRETTY_WIDTH),
    })
}

/// Feature: history.version-detail. What the inspector shows of the selected write.
#[must_use]
pub fn view(input: &VersionDetailInput) -> VersionDetailView {
    if !input.page_ready {
        return VersionDetailView::Empty;
    }
    let Some(version) = &input.version else {
        return VersionDetailView::NothingSelected { text: detail_text::NOTHING_SELECTED.to_owned() };
    };
    let no_change =
        version.diff.is_empty() && version.kind == WriteKind::Update && version.state != VersionState::Unknown;
    let mut buttons = restore_button(input, version);
    buttons.extend(copy_button(version));
    VersionDetailView::Version {
        heading: detail_text::heading(
            &local_date_time(write_time(version), input.offset_minutes),
            &timestamp_text(version.write.t, version.write.i),
        ),
        buttons,
        notes: notes_of(version, input.own_title.as_deref()),
        table: (!version.diff.is_empty()).then(|| DiffTable {
            columns: vec![
                detail_text::columns::FIELD.to_owned(),
                detail_text::columns::BEFORE.to_owned(),
                detail_text::columns::AFTER.to_owned(),
            ],
            lines: version.diff.iter().map(diff_line).collect(),
        }),
        no_change: no_change.then(|| detail_text::NO_CHANGE.to_owned()),
        document: document_of(version),
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_version_detail {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::history::testing::{three_writes, write};
        use crate::history::types::DocumentWrite;
        use crate::history::versions::document_history;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn current() -> JsonObject {
            json!({ "_id": int(7), "status": "shipped" }).as_object().cloned().unwrap_or_default()
        }

        fn detail_input() -> VersionDetailInput {
            let history = document_history(&three_writes(), Some(&current()));
            VersionDetailInput {
                page_ready: true,
                version: history.versions.get(1).cloned(),
                current: false,
                exists: true,
                own_title: None,
                read_only: None,
                loading: false,
                offset_minutes: 60.0,
            }
        }

        #[test]
        fn shows_the_time_the_buttons_the_difference_and_the_document_after_the_write() {
            let VersionDetailView::Version { heading, buttons, table, document, .. } = view(&detail_input()) else {
                unreachable!("expected a version");
            };
            assert_eq!(heading, "1970-01-01 01:00:20 · Timestamp({ t: 20, i: 1 })");
            assert_eq!(
                buttons.iter().map(|button| button.element.as_str()).collect::<Vec<_>>(),
                vec!["document.restore-version@inspector", "history.copy-version@inspector"]
            );
            let lines: Vec<(String, DiffLineKind)> = table
                .map(|table| table.lines.into_iter().map(|line| (line.field, line.kind)).collect())
                .unwrap_or_default();
            assert_eq!(
                lines,
                vec![("status".to_owned(), DiffLineKind::Changed), ("note".to_owned(), DiffLineKind::Removed)]
            );
            assert_eq!(document.map(|document| document.open), Some(false));
        }

        #[test]
        fn shows_for_an_unknown_value_and_says_why_and_no_copy_for_a_partial_version() {
            let writes: Vec<DocumentWrite> = three_writes().into_iter().skip(1).collect();
            let history = document_history(&writes, Some(&current()));
            let input = VersionDetailInput { version: history.versions.first().cloned(), ..detail_input() };
            let VersionDetailView::Version { buttons, notes, document, .. } = view(&input) else {
                unreachable!("expected a version");
            };
            assert!(buttons.is_empty());
            assert!(notes[0].starts_with("Partial: the values marked ? aren't known"));
            assert!(document.is_some_and(|document| {
                document.segments.iter().any(|segment| matches!(segment, TextSegment::Unknown { .. }))
            }));
        }

        #[test]
        fn says_nothing_selected_and_nothing_while_the_page_loads() {
            let input = VersionDetailInput { version: None, ..detail_input() };
            assert_eq!(
                view(&input),
                VersionDetailView::NothingSelected { text: "Select a write to see what it changed.".to_owned() }
            );
            let loading = VersionDetailInput { page_ready: false, ..detail_input() };
            assert_eq!(view(&loading), VersionDetailView::Empty);
        }

        #[test]
        fn says_no_field_changed_for_an_update_that_changed_nothing() {
            let mut writes = three_writes();
            writes
                .push(write(json!({ "t": 40, "op": "u", "o": { "$v": int(2), "diff": {} }, "o2": { "_id": int(7) } })));
            let history = document_history(&writes, Some(&current()));
            let input =
                VersionDetailInput { version: history.versions.get(3).cloned(), current: true, ..detail_input() };
            assert_match(&view(&input), &json!({ "noChange": "No field changed.", "document": { "open": true } }));
        }
    }
}
