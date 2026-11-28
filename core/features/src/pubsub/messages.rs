//! Ported from `src/features/pubsub/messages.ts`
//! Feature: pubsub.messages
//!
//! The list of the messages the page received, the newest at the top, each with the time it arrived, its channel and
//! what it says on one line (`value.format`). With **Events of** on, one row per event (`pubsub.event-rows`), with its
//! operation, its collection, its document and its fields. The table draws only the rows on screen: `range` says which
//! of the rows shown are wanted, counted from the top.

use super::text;

/// The table adds what arrived at most this many times a second (Datardo's choice).
pub const ADDITIONS_PER_SECOND: u32 = 10;

/// A screen reader is told of new messages at most this often, in milliseconds (Datardo's choice).
pub const ANNOUNCE_EVERY_MS: f64 = 5000.0;

/// The words of a screen reader's announcement of new rows: *12 new messages*.
#[must_use]
pub fn announce_text(rows: usize) -> String {
    text::messages::announce(rows as f64)
}

/// The button at the top of a table scrolled down: **12 new**.
#[must_use]
pub fn new_rows_text(rows: usize) -> String {
    text::messages::new_rows(rows as f64)
}
