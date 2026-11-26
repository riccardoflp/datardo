//! Ported from `src/features/watch/pause.ts`
//! Feature: watch.pause
//!
//! Holds the new change events out of the list while the user reads it, without closing the stream; **Resume** adds
//! them to the list in order, under the cap of `watch.visible-events`. While paused the page holds at most 1,000
//! change events, the older ones dropped and counted (Datardo's choice). The app step `watch.pause` changes the page.

use super::page::plans::{page_plan, page_step};
use super::page::state::{StreamStatus, WatchPage, context_page};
use super::text::control_text;
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use serde_json::json;

/// Whether **Pause** is offered: the stream is starting or watching, or the list is paused.
#[must_use]
pub fn is_offered(page: &WatchPage) -> bool {
    page.paused || page.status == StreamStatus::Starting || page.status == StreamStatus::Watching
}

/// The text of the button: **Pause**, **Resume**, or **Resume (`<n>`)** with the number held.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn pause_label(page: &WatchPage) -> String {
    if !page.paused {
        return control_text::PAUSE.to_owned();
    }
    if page.held.is_empty() {
        control_text::RESUME.to_owned()
    } else {
        control_text::resume_held(page.held.len() as f64)
    }
}

/// Feature: watch.pause — the app step that pauses the list, or resumes it when it is paused.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some((tab, page)) = context_page(context).filter(|(_, page)| is_offered(page)) else {
        return Ok(page_plan(control_text::PAUSE_TITLE, vec![], vec![]));
    };
    let pausing = !page.paused;
    let (title, text) = if pausing {
        (control_text::PAUSE_TITLE, control_text::PAUSE_STEP)
    } else {
        (control_text::RESUME_TITLE, control_text::RESUME_STEP)
    };
    let step = page_step(text, "watch.pause", json!({ "tab": tab.as_str(), "paused": pausing }));
    Ok(page_plan(title, vec![step], vec![]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    mod watch_pause {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::watch::page::state::{PageMessage, WatchPageEvent, reduce_watch_pages};
        use crate::watch::testing::{
            TAB, on_page, orders, outcome_json, page_of_watched, page_with, received, typescript_outcome, watching,
        };
        use crate::watch::types::Watched;
        use datardo_shared::json::Json;
        use datardo_shared::json::to_json;

        fn paused(paused: bool) -> WatchPageEvent {
            WatchPageEvent::Paused { tab: TAB.to_owned(), paused }
        }

        #[test]
        fn holds_the_new_change_events_out_of_the_list_then_adds_them_in_order() {
            let mut pages = reduce_watch_pages(watching(), &paused(true));
            pages = received(pages, &[1, 2, 3]);
            assert!(pages.get(TAB).unwrap().events.is_empty());
            assert_eq!(pause_label(pages.get(TAB).unwrap()), "Resume (3)");
            pages = reduce_watch_pages(pages, &paused(false));
            let page = pages.get(TAB).unwrap();
            let numbers: Vec<u64> = page.events.iter().map(|event| event.number).collect();
            assert_eq!(numbers, [1, 2, 3]);
            assert_match(&to_json(page), &json!({ "paused": false, "status": "watching", "held": [] }));
        }

        #[test]
        fn ends_the_pause_when_the_stream_stops_or_fails_and_clear_empties_what_is_held() {
            let held = received(reduce_watch_pages(watching(), &paused(true)), &[1]);
            let stopped = reduce_watch_pages(held.clone(), &WatchPageEvent::Stopped { tab: TAB.to_owned() });
            assert_match(&to_json(stopped.get(TAB).unwrap()), &json!({ "paused": false, "events": [{ "number": 1 }] }));
            let failed = reduce_watch_pages(
                held.clone(),
                &WatchPageEvent::Failed { tab: TAB.to_owned(), message: PageMessage::Error { text: "x".to_owned() } },
            );
            assert_eq!(failed.get(TAB).unwrap().events.len(), 1);
            let cleared = reduce_watch_pages(held, &WatchPageEvent::Cleared { tab: TAB.to_owned() });
            assert_match(&to_json(cleared.get(TAB).unwrap()), &json!({ "held": [], "events": [], "dropped": 0 }));
        }

        #[test]
        fn paused_for_1_500_change_events_shows_the_newest_1_000_and_counts_the_others() {
            let mut pages = reduce_watch_pages(watching(), &paused(true));
            let numbers: Vec<u64> = (1..=1500).collect();
            pages = received(pages, &numbers);
            pages = reduce_watch_pages(pages, &paused(false));
            let page = pages.get(TAB).unwrap();
            assert_eq!(page.events.len(), 1000);
            assert_eq!(page.events[0].number, 501);
            assert_eq!(page.dropped, 500);
        }

        #[test]
        fn is_an_app_step_on_the_page_and_works_on_a_read_only_connection() {
            let production = Watched { connection: "c-production".to_owned(), ..orders() };
            let page = page_of_watched(&json!({ "status": "watching" }), production);
            let Outcome::Run { plan: paused } = plan(&on_page("watch.pause", page), &Answers::new()).unwrap() else {
                panic!("Expected a plan.");
            };
            assert_eq!(
                to_json(&paused.steps),
                json!([{
                    "kind": "app",
                    "text": "hold the new change events out of the list",
                    "action": "watch.pause",
                    "args": { "tab": TAB, "paused": true },
                }])
            );
            assert_eq!(to_json(&paused.danger), json!({ "kind": "none" }));
            let outcome_of =
                |page: Json| outcome_json(&plan(&on_page("watch.pause", page_with(&page)), &Answers::new()).unwrap());
            assert_eq!(outcome_of(json!({ "status": "watching" })), typescript_outcome("pause"));
            assert_eq!(outcome_of(json!({ "status": "watching", "paused": true })), typescript_outcome("pause resume"));
            assert_eq!(outcome_of(json!({})), typescript_outcome("pause stopped"));
        }
    }
}
