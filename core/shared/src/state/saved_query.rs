//! The part of the app's state about the recent and saved queries (`saved-query.show`, `saved-query.run`): the query
//! `saved-query.run` put in a collection tab, which the window then shows in the query bar or the pipeline editor and
//! runs; and a number per connection that grows each time its saved or recent queries change (a save, a rename, a
//! file of its queries folder changed on disk), so that the open queries list, Go to and **Pinned** read them again.
//! Ported from `src/shared/state/saved-query.ts`.

use super::record::Record;
use crate::ids::{ConnectionId, TabId};
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// A query to put in a collection tab and run: the query as `saved-query` writes it, and a new number each time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct QueryLoad {
    /// Its number.
    pub number: u64,
    /// The query.
    pub query: Json,
}

/// This part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedQueryState {
    /// The last query loaded into each collection tab, by tab.
    pub loads: Record<QueryLoad>,
    /// The number the next load takes.
    pub next_load: u64,
    /// How many times the queries of each connection changed in this run, by connection id.
    pub revisions: Record<u64>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum SavedQueryEvent {
    /// A query was loaded into a collection tab.
    Loaded {
        /// The tab.
        tab: TabId,
        /// The query.
        query: Json,
    },
    /// The queries of a connection changed.
    Changed {
        /// The connection.
        connection: ConnectionId,
    },
}

/// Nothing loaded, nothing changed.
#[must_use]
pub fn initial_saved_query_state() -> SavedQueryState {
    SavedQueryState { loads: Record::new(), next_load: 1, revisions: Record::new() }
}

impl Default for SavedQueryState {
    fn default() -> Self {
        initial_saved_query_state()
    }
}

/// How many times the queries of a connection changed in this run.
#[must_use]
pub fn revision_of(state: &SavedQueryState, connection: &str) -> u64 {
    state.revisions.get(connection).copied().unwrap_or(0)
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_saved_query(state: SavedQueryState, event: &SavedQueryEvent) -> SavedQueryState {
    match event {
        SavedQueryEvent::Loaded { tab, query } => SavedQueryState {
            loads: state.loads.with(tab.as_str(), QueryLoad { number: state.next_load, query: query.clone() }),
            next_load: state.next_load + 1,
            ..state
        },
        SavedQueryEvent::Changed { connection } => {
            let revision = revision_of(&state, connection.as_str()) + 1;
            SavedQueryState { revisions: state.revisions.with(connection.as_str(), revision), ..state }
        }
    }
}
