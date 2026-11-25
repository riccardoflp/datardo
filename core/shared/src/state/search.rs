//! The part of the app's state about the Search documents page (`search.show`): for each page tab, the search that
//! runs or ran last, as the main process reads it (`search.scan`), and what the main process asks the page to do (set
//! its scope to a node of the tree, or fill it and search, for the tool `open_search`). A search is kept until its tab
//! closes or Datardo quits; it is never saved.
//!
//! The search is kept as the search area writes it (`SearchRun` of the search area), which this module may not use
//! (R1.3): its head without its collections, and the scan of each collection apart, so that the news of one
//! collection changes only it. Ported from `src/shared/state/search.ts`.

use super::js::present_json;
use super::record::Record;
use crate::ids::TabId;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// What the main process asks a page tab: a scope, or a whole input to search with; a new number each time.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchAsk {
    /// Its number.
    pub number: u64,
    /// What is asked.
    pub ask: Json,
}

/// One page tab's search.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct SearchTabState {
    /// The head of the search: everything but its collections.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub run: Option<Json>,
    /// The scan of each collection, in the order of `search.collections`.
    pub scans: Vec<Json>,
    /// What was asked last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<SearchAsk>,
}

/// This part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchState {
    /// The search of each page tab.
    pub tabs: Record<SearchTabState>,
    /// The number the next ask takes.
    pub next_ask: u64,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum SearchStateEvent {
    /// The head of the search changed; with `scans`, its collections are replaced too (a new search, its listing).
    Run {
        /// The tab.
        tab: TabId,
        /// The head.
        run: Json,
        /// The scans.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scans: Option<Vec<Json>>,
    },
    /// One collection of the search has news.
    Scan {
        /// The tab.
        tab: TabId,
        /// The index of the collection.
        index: i64,
        /// Its scan.
        scan: Json,
    },
    /// The main process asked the page something.
    Asked {
        /// The tab.
        tab: TabId,
        /// What.
        ask: Json,
    },
    /// The tab closed: its search is forgotten.
    Forgotten {
        /// The tab.
        tab: TabId,
    },
}

impl SearchStateEvent {
    fn tab(&self) -> &TabId {
        match self {
            Self::Run { tab, .. } | Self::Scan { tab, .. } | Self::Asked { tab, .. } | Self::Forgotten { tab } => tab,
        }
    }
}

/// No search.
#[must_use]
pub fn initial_search_state() -> SearchState {
    SearchState { tabs: Record::new(), next_ask: 1 }
}

impl Default for SearchState {
    fn default() -> Self {
        initial_search_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_search(state: SearchState, event: &SearchStateEvent) -> SearchState {
    let tab = event.tab().as_str();
    let before = state.tabs.get(tab).cloned().unwrap_or_default();
    match event {
        SearchStateEvent::Run { run, scans, .. } => {
            let changed = SearchTabState {
                run: Some(run.clone()),
                scans: scans.clone().unwrap_or(before.scans),
                ask: before.ask,
            };
            SearchState { tabs: state.tabs.with(tab, changed), ..state }
        }
        SearchStateEvent::Scan { index, scan, .. } => {
            let Some(at) = usize::try_from(*index).ok().filter(|at| *at < before.scans.len()) else {
                return state;
            };
            let mut scans = before.scans;
            scans[at] = scan.clone();
            SearchState { tabs: state.tabs.with(tab, SearchTabState { scans, ..before }), ..state }
        }
        SearchStateEvent::Asked { ask, .. } => {
            let ask = SearchAsk { number: state.next_ask, ask: ask.clone() };
            SearchState {
                tabs: state.tabs.with(tab, SearchTabState { ask: Some(ask), ..before }),
                next_ask: state.next_ask + 1,
            }
        }
        SearchStateEvent::Forgotten { .. } => SearchState { tabs: state.tabs.without(tab), ..state },
    }
}
