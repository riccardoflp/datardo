//! Ported from `src/features/watch/page/state.ts`
//! The state of the Watch changes pages, one for each tab: what is watched, the stream, the change events kept and
//! held, the resume token, and what the tab remembers. It is the part `watch` of the app's state, whose reducer the
//! main process changes it with, from the stream (`watch.stream`) and from the app steps of `watch.pause`,
//! `watch.stop`, `watch.clear` and `watch.visible-events`. This module reads it for the features started on a page.

use datardo_shared::feature::Context;
use datardo_shared::ids::TabId;
use datardo_shared::state::AppState;
use datardo_shared::target::Target;

pub use datardo_shared::state::watch::{
    PageMessage, StreamStatus, WatchMemory, WatchPage, WatchPageEvent, WatchPages, default_memory, end_pause, new_page,
    reduce_page, reduce_watch_pages,
};

/// The pages, as the app's state holds them.
#[must_use]
pub fn watch_pages_of(state: &AppState) -> &WatchPages {
    &state.watch
}

/// The page of a tab, when the tab is a Watch changes page.
#[must_use]
pub fn watch_page_of<'a>(state: &'a AppState, tab: &str) -> Option<&'a WatchPage> {
    watch_pages_of(state).get(tab)
}

/// The page a feature was started on, with its tab: its target is the tab of a Watch changes page.
#[must_use]
pub fn context_page(context: &Context) -> Option<(TabId, &WatchPage)> {
    let Target::Tab { tab } = &context.target else {
        return None;
    };
    watch_page_of(&context.state, tab.as_str()).map(|page| (tab.clone(), page))
}
