//! The part of the app's state about what Datardo remembers of the columns of each collection (`table.columns`): the
//! layout (hidden, order, pinned, widths) and the expanded field paths, for a collection of a connection. They are
//! kept in `state/<connection id>.json` (data.md) and loaded when Datardo starts; `table.expand`, `table.collapse` and
//! `table.arrange-columns` change them through the action `table.save-columns`. It also holds the formatting rules of
//! conditional formatting and whether they are hidden, as `formatting.json` keeps them (`table.add-format-rule`,
//! `table.edit-format-rule`, `table.toggle-formatting`), loaded when Datardo starts. Ported from
//! `src/shared/state/table.ts`.

use super::js::JsNumber;
use super::record::Record;
use crate::formatting_rules::{StoredFormatting, no_formatting};
use crate::ids::ConnectionId;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// The layout of the columns of a collection, as `table.layout` reads it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RememberedLayout {
    /// The columns hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<String>>,
    /// The order of the columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    /// The columns pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<String>>,
    /// The widths of the columns, by field path, in px.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widths: Option<Record<JsNumber>>,
}

/// What is remembered of the columns of one collection.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RememberedColumns {
    /// The layout.
    pub layout: RememberedLayout,
    /// The field paths expanded.
    pub expanded: Vec<String>,
}

/// Nothing remembered: the natural layout, nothing expanded.
#[must_use]
pub fn nothing_remembered() -> RememberedColumns {
    RememberedColumns::default()
}

/// This part of the state: the columns remembered, by [`columns_key`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TableState {
    /// The columns remembered.
    pub columns: Record<RememberedColumns>,
    /// Every formatting rule, by scope, and whether **Hide formatting** is on.
    pub formatting: StoredFormatting,
}

/// The key of a collection of a connection in [`TableState::columns`]: `["<connection>","<database>","<collection>"]`,
/// as `JSON.stringify` writes the array.
#[must_use]
pub fn columns_key(connection: &str, database: &str, collection: &str) -> String {
    Json::from(vec![connection, database, collection]).to_string()
}

/// What is remembered of the columns of a collection of a connection; nothing when nothing was.
#[must_use]
pub fn remembered_columns(state: &TableState, connection: &str, database: &str, collection: &str) -> RememberedColumns {
    state.columns.get(&columns_key(connection, database, collection)).cloned().unwrap_or_default()
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TableEvent {
    /// The columns of a connection were loaded.
    ColumnsLoaded {
        /// The connection.
        connection: ConnectionId,
        /// By [`columns_key`], every key of that connection.
        columns: Record<RememberedColumns>,
    },
    /// The columns of a collection were saved.
    ColumnsSaved {
        /// By [`columns_key`].
        key: String,
        /// What is remembered.
        columns: RememberedColumns,
    },
    /// A connection was removed.
    ConnectionForgotten {
        /// The connection.
        connection: ConnectionId,
    },
    /// The formatting rules, or whether they are hidden, changed: everything `formatting.json` holds, as it is now.
    FormattingChanged {
        /// What `formatting.json` holds.
        formatting: StoredFormatting,
    },
}

/// Nothing loaded yet: no formatting rule, formatting shown.
#[must_use]
pub fn initial_table_state() -> TableState {
    TableState { columns: Record::new(), formatting: StoredFormatting { hidden: false, kept: no_formatting() } }
}

impl Default for TableState {
    fn default() -> Self {
        initial_table_state()
    }
}

fn connection_of_key(key: &str) -> Option<String> {
    let parsed: Json = serde_json::from_str(key).ok()?;
    parsed.as_array()?.first()?.as_str().map(str::to_owned)
}

fn without(columns: Record<RememberedColumns>, connection: &ConnectionId) -> Record<RememberedColumns> {
    let mut columns = columns;
    columns.retain(|key, _| connection_of_key(key).as_deref() != Some(connection.as_str()));
    columns
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_table(state: TableState, event: &TableEvent) -> TableState {
    match event {
        TableEvent::ColumnsLoaded { connection, columns } => {
            let mut kept = without(state.columns, connection);
            for (key, value) in columns.iter() {
                kept.insert(key, value.clone());
            }
            TableState { columns: kept, ..state }
        }
        TableEvent::ColumnsSaved { key, columns } => {
            TableState { columns: state.columns.with(key.clone(), columns.clone()), ..state }
        }
        TableEvent::ConnectionForgotten { connection } => {
            TableState { columns: without(state.columns, connection), ..state }
        }
        TableEvent::FormattingChanged { formatting } => TableState { formatting: formatting.clone(), ..state },
    }
}
