//! Ported from `src/main/watch-streams.ts`
//!
//! The change streams of the Watch changes pages (`watch.stream`), kept open in the core, one for each tab.

/// The streams of the pages, by tab.
#[derive(Default)]
pub struct WatchStreams {}
