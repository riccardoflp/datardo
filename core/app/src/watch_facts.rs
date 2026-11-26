//! Ported from `src/main/watch-facts.ts`
//!
//! What the Watch changes pages need to know of a tab and of an error, for the streams the core keeps
//! (`watch_streams.rs`) and for the start of the area (`watch.rs`).

use datardo_features::history::oplog_window::error_facts;
use datardo_features::watch::resume::resume_error;
use datardo_features::watch::show::WATCH_PAGE;
use datardo_features::watch::stream::stream_error;
use datardo_runner::Thrown;
use datardo_shared::json::Json;
use datardo_shared::state::tabs::{Tab, TabShows};
use datardo_shared::state::watch::{PageMessage, WatchMemory, Watched, default_memory};

fn message_of(error: &Thrown) -> String {
    let text = error_facts(&error.to_json()).text;
    if text.is_empty() { error.text() } else { text }
}

/// The message of an error of a stream: a standalone server, a resume token too old, or the server's own.
#[must_use]
pub fn failed_message(error: &Thrown) -> PageMessage {
    let json = error.to_json();
    if let Some(standalone) = stream_error(&json) {
        return PageMessage::Standalone { text: standalone.message };
    }
    let text = resume_error(&json).map_or_else(|| message_of(error), |lost| lost.message);
    PageMessage::Error { text }
}

/// What a tab of a Watch changes page watches; `None` for any other tab.
#[must_use]
pub fn watched_of_tab(tab: &Tab) -> Option<Watched> {
    let TabShows::Page { connection, page, database, of, .. } = &tab.shows else { return None };
    if page != WATCH_PAGE {
        return None;
    }
    let collection = database.as_ref().and_then(|_| of.as_ref().and_then(|of| of.first().cloned()));
    Some(Watched { connection: connection.to_string(), database: database.clone(), collection })
}

/// What a tab remembers of its page.
#[must_use]
pub fn memory_of_tab(tab: &Tab) -> WatchMemory {
    tab.memory.as_ref().and_then(|memory| memory.watch.clone()).unwrap_or_else(default_memory)
}

/// The tab a control of the page was started on.
///
/// # Errors
/// *The control of the page names no tab.*
pub fn tab_of(args: &Json) -> Result<String, Thrown> {
    crate::actions::text(args, "tab")
        .map(str::to_owned)
        .ok_or_else(|| Thrown::message("The control of the page names no tab."))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn tab(shows: TabShows) -> Tab {
        Tab {
            id: "t-1".into(),
            shows,
            section: None,
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        }
    }

    mod the_facts_of_a_watch_tab {
        use super::*;

        #[test]
        fn say_what_a_page_of_a_collection_watches() {
            let shows = TabShows::Page {
                connection: "c-1".into(),
                title: "Watch".to_owned(),
                page: "watch".to_owned(),
                database: Some("shop".to_owned()),
                of: Some(vec!["orders".to_owned()]),
            };
            assert_eq!(
                watched_of_tab(&tab(shows)),
                Some(Watched {
                    connection: "c-1".to_owned(),
                    database: Some("shop".to_owned()),
                    collection: Some("orders".to_owned())
                })
            );
            assert_eq!(watched_of_tab(&tab(TabShows::Console { connection: "c-1".into() })), None);
            assert_eq!(memory_of_tab(&tab(TabShows::Console { connection: "c-1".into() })), default_memory());
        }

        #[test]
        fn tell_a_standalone_server_and_the_servers_own_error() {
            let standalone = Thrown::with_code("The $changeStream stage is only supported on replica sets", 40573);
            assert!(matches!(failed_message(&standalone), PageMessage::Standalone { .. }));
            let other = Thrown::message("not authorized on shop");
            assert_eq!(failed_message(&other), PageMessage::Error { text: "not authorized on shop".to_owned() });
            assert_eq!(tab_of(&serde_json::json!({ "tab": "t-2" })).unwrap(), "t-2");
            assert_eq!(tab_of(&Json::Null).unwrap_err().text(), "The control of the page names no tab.");
        }
    }
}
