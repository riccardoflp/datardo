//! Ported from `src/main/watch.ts`
//!
//! The Watch changes pages in the core (watch.md): the streams of the run ([`Services::watch`]), whose actions the
//! runner carries out, and what follows the tabs. A tab of the page just opened gets its page and its stream; a tab
//! restored at start gets its page, stopped (`tab.restore`: Datardo opens no stream by itself at start); a tab closed
//! loses its page and its stream. A plan that asked the open pages to read again (`watch.enable-pre-images`) makes the
//! pages of its connection read again whether their collection records pre-images.

use crate::services::{Services, spawn};
use crate::watch_facts::watched_of_tab;
use crate::watch_streams::{closed, open, opened, read_pre_images, stream_of};
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::RunnerEvent;
use datardo_shared::state::tabs::TabsEvent;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Gives a page to each tab of the page that has none, and forgets the pages of the tabs closed.
pub fn follow_tabs(services: &Arc<Services>, restored: bool) {
    let state = services.state.get();
    let open_tabs: BTreeSet<&str> = state.tabs.tabs.iter().map(|tab| tab.id.as_str()).collect();
    for tab in &state.tabs.tabs {
        if watched_of_tab(tab).is_none() || state.watch.contains_key(tab.id.as_str()) {
            continue;
        }
        opened(services, tab);
        if let Some(args) = stream_of(services, tab.id.as_str()).filter(|_| !restored) {
            let services = Arc::clone(services);
            spawn(async move {
                let _ = open(services, args, CancellationToken::new()).await;
            });
        }
    }
    for tab in state.watch.keys().filter(|tab| !open_tabs.contains(tab)) {
        let services = Arc::clone(services);
        let tab = tab.to_owned();
        spawn(async move { closed(&services, &tab).await });
    }
}

/// What follows an event of the app's state: the tabs, or a plan that asked the pages to read again.
pub fn follow_event(services: &Arc<Services>, event: &AppEvent) {
    match event {
        AppEvent::Tabs(tabs) => follow_tabs(services, matches!(tabs, TabsEvent::Restored { .. })),
        AppEvent::Runner(RunnerEvent::RefreshAsked { connection }) => {
            for (tab, page) in services.state.get().watch.iter() {
                if connection.as_ref().is_none_or(|connection| page.watched.connection == connection.as_str()) {
                    let services = Arc::clone(services);
                    let tab = tab.to_owned();
                    spawn(async move { read_pre_images(&services, &tab).await });
                }
            }
        }
        _ => {}
    }
}

/// Follows the tabs and the plans for the run; [`close_all`] closes every stream when Datardo quits.
pub fn start(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let Some(services) = weak.upgrade() {
            follow_event(&services, event);
        }
    }));
}

/// Closes every stream: when Datardo quits.
pub async fn close_all(services: &Services) {
    crate::watch_streams::close_all(services).await;
}
