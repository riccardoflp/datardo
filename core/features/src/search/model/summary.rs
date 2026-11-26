//! Ported from `src/features/search/model/summary.ts`
//! The texts of a search as the page shows them: the summary of the options row, its parts joined by ` · ` and
//! followed by the state, and the head of each group (`search.show`, "The summary" and "A group").

use super::super::text::{empty, group, summary};
use super::super::types::{CollectionScan, CollectionState, RunState, SearchRun};
use super::run::is_scan_over;

/// The milliseconds a search took, from **Search** to its end; `None` while it runs.
fn elapsed(run: &SearchRun) -> Option<f64> {
    run.ended_at.map(|ended_at| ended_at - run.started_at)
}

/// A count of scans as a number of JavaScript.
#[allow(clippy::cast_precision_loss, reason = "a count of collections is far below 2^53")]
fn count(scans: usize) -> f64 {
    scans as f64
}

fn collections_part(run: &SearchRun) -> String {
    let total = count(run.scans.len());
    let over = count(
        run.scans
            .iter()
            .filter(|scan| is_scan_over(scan))
            .filter(|scan| scan.state != CollectionState::Stopped)
            .count(),
    );
    match run.state {
        RunState::Listing => summary::LISTING.to_owned(),
        RunState::Searching => summary::reading(over, total),
        RunState::Stopped => summary::stopped(total, over),
        RunState::Done | RunState::Error => summary::collections(total),
    }
}

/// The parts of the summary, in order, without the state.
#[must_use]
pub fn summary_parts(run: &SearchRun) -> Vec<String> {
    if run.state == RunState::Error {
        return Vec::new();
    }
    let read: f64 = run.scans.iter().map(|scan| scan.read).sum();
    let found: f64 = run.scans.iter().map(|scan| scan.found).sum();
    let groups = count(run.scans.iter().filter(|scan| scan.found > 0.0).count());
    let unreadable = count(run.scans.iter().filter(|scan| matches!(scan.state, CollectionState::Error { .. })).count());
    let excluded = run.excluded.unwrap_or(0.0);
    let mut parts = vec![collections_part(run)];
    if read > 0.0 {
        parts.push(summary::documents_read(read));
    }
    if found > 0.0 {
        parts.push(summary::found(found, groups));
    }
    if unreadable > 0.0 {
        parts.push(summary::not_readable(unreadable));
    }
    if excluded > 0.0 {
        parts.push(summary::excluded(excluded));
    }
    if let Some(milliseconds) = elapsed(run) {
        parts.push(summary::seconds(milliseconds));
    }
    parts
}

/// The summary of the options row with its state: *14 collections · 12,400 documents read · 2.4 s · done*.
#[must_use]
pub fn summary_text(run: &SearchRun) -> String {
    let mut parts = summary_parts(run);
    parts.push(summary::states::of(run.state).to_owned());
    parts.join(summary::SEPARATOR)
}

/// What a group's head says after its name: the count, the reading, *first 1,000 read*, the server's message.
#[must_use]
pub fn head_parts(scan: &CollectionScan) -> Vec<String> {
    let mut parts = if scan.found > 0.0 { vec![group::documents(scan.found)] } else { Vec::new() };
    match &scan.state {
        CollectionState::Waiting | CollectionState::Read | CollectionState::Stopped => {}
        CollectionState::Reading => {
            parts.push(group::reading(scan.read, if scan.collection.view { None } else { scan.collection.estimate }));
        }
        CollectionState::FirstRead { limit } => parts.push(group::first_read(*limit)),
        CollectionState::Error { message } => parts.push(message.clone()),
    }
    parts
}

/// The text of an empty search, once it ended or was stopped with nothing found.
#[must_use]
pub fn empty_text(run: &SearchRun) -> Option<String> {
    if run.scans.iter().any(|scan| scan.found > 0.0) {
        return None;
    }
    match run.state {
        RunState::Done => Some(empty::done(&run.text)),
        RunState::Stopped => Some(empty::stopped(&run.text)),
        RunState::Listing | RunState::Searching | RunState::Error => None,
    }
}
