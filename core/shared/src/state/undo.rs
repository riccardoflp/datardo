//! The part of the app's state about the undo history (undo.md): the operations of `undo/index.json`, newest first,
//! whether the index may be written, the undos running and the last message of the **Undo history** page. What the
//! page alone remembers (its filter, the row expanded with its details) has its place here too, so that the page's
//! View reads one state; the window keeps those fields for itself and the main process never sets them. Ported from
//! `src/shared/state/undo.ts`.

use crate::ids::ConnectionId;
use crate::js::serialize_opt_js_number;
use crate::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The identifier of an operation of the undo history, which also names its file.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OperationId(pub String);

impl OperationId {
    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl From<&str> for OperationId {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

/// What an operation is on: a collection, or a database of keys. Crosses as the fields `engine`, `database` and
/// `collection` of the operation.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "engine", rename_all = "lowercase")]
pub enum UndoPlace {
    /// A collection.
    Mongodb {
        /// Its database.
        database: String,
        /// The collection.
        collection: String,
    },
    /// A database of keys.
    Redis {
        /// The database.
        database: u32,
    },
}

/// An operation of the undo history (glossary, "operation"), on a collection or on a database of keys.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoEntry {
    /// Its identifier.
    pub id: OperationId,
    /// When it was recorded, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The connection.
    pub connection: ConnectionId,
    /// The connection's name when it was recorded, shown when the connection is gone.
    pub connection_name: String,
    /// The plan's title, cut to 300 characters.
    pub title: String,
    /// The documents or keys inserted.
    pub inserted: u64,
    /// Those updated.
    pub updated: u64,
    /// Those deleted.
    pub deleted: u64,
    /// The bytes of its compressed file; 0 once undone.
    pub size: u64,
    /// When it was undone.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub undone: Option<f64>,
    /// The operation this one undid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<OperationId>,
    /// What it is on.
    #[serde(flatten)]
    pub place: UndoPlace,
}

/// A row of the table of a document: a field, its value now and after the undo; `—` when missing on one side.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldRow {
    /// The field.
    pub field: String,
    /// Its value now.
    pub now: String,
    /// Its value after the undo.
    pub after: String,
    /// The whole value now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_tooltip: Option<String>,
    /// The whole value after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_tooltip: Option<String>,
}

/// A key's cell: its type, the size of its dump and its expiry, or `—` when it is missing on that side.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeyCell {
    /// Its text.
    pub text: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A key now and after the undo.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeyCells {
    /// Now.
    pub now: KeyCell,
    /// After the undo.
    pub after: KeyCell,
}

/// One document or key of the details of an operation (`undo.details`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailItem {
    /// The `_id` in mongosh syntax, or the key's name.
    pub name: String,
    /// `updated: the undo restores it`.
    pub what: String,
    /// Whether it changed since the operation.
    pub changed_since: bool,
    /// *Already as it was: the undo changes nothing.* or *Already deleted.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The rows of a document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldRow>>,
    /// The cells of a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<KeyCells>,
}

/// What the expanded row of the page shows (`undo.details`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DetailsBox {
    /// The details are read.
    Loading {
        /// The text.
        text: String,
    },
    /// There are no details.
    Refused {
        /// Why.
        text: String,
    },
    /// The details.
    Shown {
        /// *First 100 of 2,500 documents.*
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first: Option<String>,
        /// *3 documents changed after the operation: undoing overwrites those changes too.*
        #[serde(default, skip_serializing_if = "Option::is_none")]
        changed: Option<String>,
        /// The documents or keys.
        items: Vec<DetailItem>,
    },
}

/// The last message of the page: the result of the last undo started from it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PageMessage {
    /// Its text.
    pub text: String,
    /// Whether it says a failure.
    pub failed: bool,
}

/// The part of the app's state about the undo history.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct UndoState {
    /// Newest first.
    pub entries: Vec<UndoEntry>,
    /// False when `undo/index.json` was written by a newer Datardo: changes are not saved (data.md, "Versions").
    pub writable: bool,
    /// The text of the page's filter, kept while another tab is active (kept by the window).
    pub filter: String,
    /// The row whose details are shown (kept by the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<OperationId>,
    /// What the expanded row shows: loading, the details, or why there are none (kept by the window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<DetailsBox>,
    /// The operations being undone.
    pub undoing: Vec<OperationId>,
    /// The last message of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<PageMessage>,
}

/// No operation.
#[must_use]
pub fn initial_undo_state() -> UndoState {
    UndoState {
        entries: Vec::new(),
        writable: true,
        filter: String::new(),
        expanded: None,
        details: None,
        undoing: Vec::new(),
        message: None,
    }
}

impl Default for UndoState {
    fn default() -> Self {
        initial_undo_state()
    }
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum UndoEvent {
    /// The index was read.
    Loaded {
        /// The operations, newest first.
        entries: Vec<UndoEntry>,
        /// Whether it may be written.
        writable: bool,
    },
    /// An operation was recorded.
    Recorded {
        /// The operation.
        entry: UndoEntry,
    },
    /// Operations were removed.
    Removed {
        /// Their identifiers.
        operations: Vec<OperationId>,
    },
    /// An operation was undone.
    Undone {
        /// Its identifier.
        operation: OperationId,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        time: f64,
    },
    /// The page's filter changed.
    Filtered {
        /// The filter.
        filter: String,
    },
    /// A row was expanded, or none.
    Expanded {
        /// The operation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation: Option<OperationId>,
    },
    /// The details of a row were read.
    Details {
        /// The operation.
        operation: OperationId,
        /// What the row shows.
        #[serde(rename = "box")]
        details: DetailsBox,
    },
    /// An undo started or ended.
    Undoing {
        /// The operation.
        operation: OperationId,
        /// Whether it runs.
        running: bool,
    },
    /// The message of the page changed, or was cleared (none).
    Message {
        /// The message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<PageMessage>,
    },
}

fn expanded(state: UndoState, operation: Option<&OperationId>) -> UndoState {
    UndoState { expanded: operation.cloned(), details: None, ..state }
}

fn removed(state: UndoState, operations: &[OperationId]) -> UndoState {
    let entries = state.entries.iter().filter(|each| !operations.contains(&each.id)).cloned().collect();
    let expanded_gone = state.expanded.as_ref().is_some_and(|row| operations.contains(row));
    let state = UndoState { entries, ..state };
    if expanded_gone { expanded(state, None) } else { state }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_undo(state: UndoState, event: &UndoEvent) -> UndoState {
    match event {
        UndoEvent::Loaded { entries, writable } => UndoState { entries: entries.clone(), writable: *writable, ..state },
        UndoEvent::Recorded { entry } => {
            let entries = std::iter::once(entry.clone())
                .chain(state.entries.into_iter().filter(|each| each.id != entry.id))
                .collect();
            UndoState { entries, ..state }
        }
        UndoEvent::Removed { operations } => removed(state, operations),
        UndoEvent::Undone { operation, time } => UndoState {
            entries: state
                .entries
                .into_iter()
                .map(
                    |each| {
                        if &each.id == operation { UndoEntry { undone: Some(*time), size: 0, ..each } } else { each }
                    },
                )
                .collect(),
            ..state
        },
        UndoEvent::Filtered { filter } => UndoState { filter: filter.clone(), ..state },
        UndoEvent::Expanded { operation } => expanded(state, operation.as_ref()),
        UndoEvent::Details { operation, details } => {
            if state.expanded.as_ref() == Some(operation) {
                UndoState { details: Some(details.clone()), ..state }
            } else {
                state
            }
        }
        UndoEvent::Undoing { operation, running } => {
            let mut undoing: Vec<OperationId> = state.undoing.into_iter().filter(|each| each != operation).collect();
            if *running {
                undoing.push(operation.clone());
            }
            UndoState { undoing, ..state }
        }
        UndoEvent::Message { message } => UndoState { message: message.clone(), ..state },
    }
}

/// An operation as JSON, for the arguments of an app step.
#[must_use]
pub fn entry_json(entry: &UndoEntry) -> Json {
    to_json(entry)
}
