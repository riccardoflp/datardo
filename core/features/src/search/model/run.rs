//! Ported from `src/features/search/model/run.ts`
//! One search, from **Search** to its end, as the worker of the search and the page follow it: the collections listed,
//! each collection's scan as it grows, stopping, and the end. Every event names the search it belongs to; an event of
//! a search that is no longer the current one changes nothing (`search.scan`, rule 5).

use super::super::scan::COLLECTIONS_AT_ONCE;
use super::super::types::{CollectionScan, CollectionState, RunState, SearchCollection, SearchInput, SearchRun};
use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::serialize_js_number;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

/// What happens to a search. `at` is the time, in milliseconds since 1970.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SearchEvent {
    /// The collections are listed.
    Listed {
        /// The search.
        #[serde(serialize_with = "serialize_js_number")]
        search: f64,
        /// The collections, in the order they are read.
        collections: Vec<SearchCollection>,
        /// How many databases and collections were left out because they are excluded from searches.
        #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
        excluded: Option<f64>,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// The collections could not be listed.
    ListFailed {
        /// The search.
        #[serde(serialize_with = "serialize_js_number")]
        search: f64,
        /// The server's message.
        message: String,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// A collection starts to be read, or has news: its scan as it is now.
    Scanned {
        /// The search.
        #[serde(serialize_with = "serialize_js_number")]
        search: f64,
        /// The collection's place among the scans.
        index: usize,
        /// Its scan.
        scan: CollectionScan,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// The user stopped the search.
    Stopped {
        /// The search.
        #[serde(serialize_with = "serialize_js_number")]
        search: f64,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
}

impl SearchEvent {
    /// The search the event belongs to.
    #[must_use]
    pub fn search(&self) -> f64 {
        match self {
            Self::Listed { search, .. }
            | Self::ListFailed { search, .. }
            | Self::Scanned { search, .. }
            | Self::Stopped { search, .. } => *search,
        }
    }
}

/// A search started with **Search**, listing its collections.
#[must_use]
pub fn start_run(id: f64, input: &SearchInput, now: f64) -> SearchRun {
    SearchRun {
        id,
        text: js_trim(&input.text).to_owned(),
        every_database: input.database.is_none(),
        state: RunState::Listing,
        scans: Vec::new(),
        excluded: None,
        started_at: now,
        ended_at: None,
        error: None,
    }
}

/// Whether a collection's read has ended: read, read up to **Read**, failed or stopped.
#[must_use]
pub fn is_scan_over(scan: &CollectionScan) -> bool {
    !matches!(scan.state, CollectionState::Waiting | CollectionState::Reading)
}

/// Whether the search still runs.
#[must_use]
pub fn is_running(run: &SearchRun) -> bool {
    matches!(run.state, RunState::Listing | RunState::Searching)
}

fn waiting(collection: &SearchCollection) -> CollectionScan {
    CollectionScan {
        collection: collection.clone(),
        state: CollectionState::Waiting,
        read: 0.0,
        found: 0.0,
        results: Vec::new(),
        ids: Vec::new(),
    }
}

fn ended(run: SearchRun, at: f64) -> SearchRun {
    if run.scans.iter().all(is_scan_over) {
        SearchRun { state: RunState::Done, ended_at: Some(at), ..run }
    } else {
        run
    }
}

fn stopped(run: &SearchRun, at: f64) -> SearchRun {
    let scans = run
        .scans
        .iter()
        .map(|scan| {
            if is_scan_over(scan) {
                scan.clone()
            } else {
                CollectionScan { state: CollectionState::Stopped, ..scan.clone() }
            }
        })
        .collect();
    SearchRun { state: RunState::Stopped, scans, ended_at: Some(at), ..run.clone() }
}

/// The search after an event; the same search when the event is of another one or comes after its end.
#[must_use]
pub fn run_after(run: &SearchRun, event: &SearchEvent) -> SearchRun {
    if event.search() != run.id || !is_running(run) {
        return run.clone();
    }
    match event {
        SearchEvent::Listed { collections, excluded, at, .. } => {
            let excluded = excluded.filter(|count| *count != 0.0).or(run.excluded);
            let scans = collections.iter().map(waiting).collect();
            ended(SearchRun { state: RunState::Searching, scans, excluded, ..run.clone() }, *at)
        }
        SearchEvent::ListFailed { message, at, .. } => {
            SearchRun { state: RunState::Error, error: Some(message.clone()), ended_at: Some(*at), ..run.clone() }
        }
        SearchEvent::Scanned { index, scan, at, .. } => {
            let scans = run
                .scans
                .iter()
                .enumerate()
                .map(|(each, kept)| if each == *index { scan.clone() } else { kept.clone() })
                .collect();
            ended(SearchRun { scans, ..run.clone() }, *at)
        }
        SearchEvent::Stopped { at, .. } => stopped(run, *at),
    }
}

/// The collections to start reading now, so that no more than 3 are read at the same time, in the order listed.
#[must_use]
pub fn next_to_read(run: &SearchRun) -> Vec<usize> {
    if run.state != RunState::Searching {
        return Vec::new();
    }
    let reading = run.scans.iter().filter(|scan| scan.state == CollectionState::Reading).count();
    let free = COLLECTIONS_AT_ONCE.saturating_sub(reading);
    run.scans
        .iter()
        .enumerate()
        .filter(|(_, scan)| scan.state == CollectionState::Waiting)
        .take(free)
        .map(|(index, _)| index)
        .collect()
}
