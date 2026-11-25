//! The part of the app's state about the references between collections (`relation.read`): the references kept per
//! connection and database, which the collection tabs, the inspector island and the Relationship diagram use; and,
//! for each diagram tab, how its own sample goes (its progress, the server's message when it failed) and the box it
//! was asked to select. Nothing of it is saved.
//!
//! The references are kept as the relation area writes them (`KeptEntry` of the relation area), which this module may
//! not use (R1.3), without the sampled values of the fields, which only finding them needs. Ported from
//! `src/shared/state/relation.ts`.

use super::record::Record;
use crate::ids::TabId;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// The box to select and bring into view, a new number each time it is asked.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DiagramSelect {
    /// The number of the request.
    pub number: u64,
    /// The collection of the box.
    pub collection: String,
}

/// How the sample of one diagram tab goes.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct DiagramReading {
    /// While it reads: the progress of `relation.read`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
    /// The server's message of the last sample that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The box to select.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<DiagramSelect>,
}

/// This part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationState {
    /// The references kept, one entry per connection and database.
    pub kept: Vec<Json>,
    /// How the sample of each diagram tab goes, by tab.
    pub diagrams: Record<DiagramReading>,
    /// The number of the next box to select.
    pub next_select: u64,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum RelationStateEvent {
    /// The references kept changed.
    Kept {
        /// The references kept.
        kept: Vec<Json>,
    },
    /// The sample of a diagram tab went on.
    DiagramRead {
        /// The tab.
        tab: TabId,
        /// Its progress.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
        /// Its error.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A box was asked to be selected.
    Select {
        /// The tab.
        tab: TabId,
        /// The collection of the box.
        collection: String,
    },
    /// A diagram tab closed.
    DiagramClosed {
        /// The tab.
        tab: TabId,
    },
}

/// Nothing kept.
#[must_use]
pub fn initial_relation_state() -> RelationState {
    RelationState { kept: Vec::new(), diagrams: Record::new(), next_select: 1 }
}

impl Default for RelationState {
    fn default() -> Self {
        initial_relation_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_relation(state: RelationState, event: &RelationStateEvent) -> RelationState {
    match event {
        RelationStateEvent::Kept { kept } => RelationState { kept: kept.clone(), ..state },
        RelationStateEvent::DiagramRead { tab, progress, error } => {
            let select = state.diagrams.get(tab.as_str()).and_then(|before| before.select.clone());
            let reading = DiagramReading { progress: progress.clone(), error: error.clone(), select };
            RelationState { diagrams: state.diagrams.with(tab.as_str(), reading), ..state }
        }
        RelationStateEvent::Select { tab, collection } => {
            let before = state.diagrams.get(tab.as_str()).cloned().unwrap_or_default();
            let select = DiagramSelect { number: state.next_select, collection: collection.clone() };
            RelationState {
                diagrams: state.diagrams.with(tab.as_str(), DiagramReading { select: Some(select), ..before }),
                next_select: state.next_select + 1,
                ..state
            }
        }
        RelationStateEvent::DiagramClosed { tab } => {
            RelationState { diagrams: state.diagrams.without(tab.as_str()), ..state }
        }
    }
}
