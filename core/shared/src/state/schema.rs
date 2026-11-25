//! The part of the app's state about the Schema section of the collection tabs (`schema.show`): the last sample each
//! tab asked for (`schema.sample`), whether it runs, and what it gave, which the main process sets as its read starts
//! and ends, so that a sample started by the section, by Go to or after a click on a value
//! (`schema.filter-from-value`) is shown alike; and the filter a feature put in the query bar of a tab
//! (`query.set-filter`), which the window then shows there. Only the last sample of a tab counts: the end of an
//! earlier one, arriving later, is dropped. Nothing of it is saved. Ported from `src/shared/state/schema.ts`.

use super::js::present_json;
use super::record::Record;
use crate::ids::TabId;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// How the last sample of a tab ended: what it read (the result of `schema.sample`), its error, or cancelled.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SampleEnd {
    /// It read.
    Read {
        /// What it read.
        result: Json,
    },
    /// It failed.
    Failed {
        /// The error.
        message: String,
    },
    /// It was cancelled.
    Cancelled,
}

/// How a sample ended without a result: its error, or cancelled (`Exclude<SampleEnd, { kind: 'read' }>`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SampleFailure {
    /// It failed.
    Failed {
        /// The error.
        message: String,
    },
    /// It was cancelled.
    Cancelled,
}

/// The last sample of a tab.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TabSample {
    /// The number of the request, which grows with each one.
    pub number: u64,
    /// Whether it runs.
    pub running: bool,
    /// The last result read, kept while a newer sample runs, so that the section shows it dimmed.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    /// The error of the last sample, or that it was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<SampleFailure>,
}

/// A filter put in the query bar of a tab, with a new number each time.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FilterSet {
    /// Its number.
    pub number: u64,
    /// The filter.
    pub filter: String,
}

/// This part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SchemaState {
    /// The last sample of each tab.
    pub samples: Record<TabSample>,
    /// The filter set in each tab.
    pub filters: Record<FilterSet>,
    /// The number the next sample or filter takes.
    pub next: u64,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum SchemaEvent {
    /// A sample started.
    SampleStarted {
        /// The tab.
        tab: TabId,
    },
    /// A sample ended.
    SampleEnded {
        /// The tab.
        tab: TabId,
        /// The number of the sample.
        number: u64,
        /// How it ended.
        end: SampleEnd,
    },
    /// A filter was set in the query bar of a tab.
    FilterSet {
        /// The tab.
        tab: TabId,
        /// The filter.
        filter: String,
    },
    /// The tabs that are still open: what was kept for the others is dropped.
    KeptFor {
        /// The tabs open.
        tabs: Vec<TabId>,
    },
}

/// No sample read, no filter set.
#[must_use]
pub fn initial_schema_state() -> SchemaState {
    SchemaState { samples: Record::new(), filters: Record::new(), next: 1 }
}

impl Default for SchemaState {
    fn default() -> Self {
        initial_schema_state()
    }
}

fn ended(sample: TabSample, end: &SampleEnd) -> TabSample {
    match end {
        SampleEnd::Read { result } => TabSample { running: false, result: Some(result.clone()), ended: None, ..sample },
        SampleEnd::Failed { message } => {
            TabSample { running: false, ended: Some(SampleFailure::Failed { message: message.clone() }), ..sample }
        }
        SampleEnd::Cancelled => TabSample { running: false, ended: Some(SampleFailure::Cancelled), ..sample },
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_schema(state: SchemaState, event: &SchemaEvent) -> SchemaState {
    match event {
        SchemaEvent::SampleStarted { tab } => {
            let result = state.samples.get(tab.as_str()).and_then(|before| before.result.clone());
            let sample = TabSample { number: state.next, running: true, result, ended: None };
            SchemaState { samples: state.samples.with(tab.as_str(), sample), next: state.next + 1, ..state }
        }
        SchemaEvent::SampleEnded { tab, number, end } => match state.samples.get(tab.as_str()) {
            Some(sample) if sample.number == *number => {
                let sample = ended(sample.clone(), end);
                SchemaState { samples: state.samples.with(tab.as_str(), sample), ..state }
            }
            _ => state,
        },
        SchemaEvent::FilterSet { tab, filter } => SchemaState {
            filters: state.filters.with(tab.as_str(), FilterSet { number: state.next, filter: filter.clone() }),
            next: state.next + 1,
            ..state
        },
        SchemaEvent::KeptFor { tabs } => {
            let open = |tab: &str| tabs.iter().any(|each| each.as_str() == tab);
            let mut samples = state.samples;
            samples.retain(|tab, _| open(tab));
            let mut filters = state.filters;
            filters.retain(|tab, _| open(tab));
            SchemaState { samples, filters, ..state }
        }
    }
}
