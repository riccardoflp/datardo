//! Ported from `src/features/watch/stop.ts`
//! Feature: watch.stop
//!
//! **Stop** closes the change stream and its cursor on the server (the app step `watch.close-stream`): the page says
//! **Stopped**, a pause ends and what was held is added to the list, which stays. When the stream is stopped or in
//! error the button is **Start**: it opens the stream as `watch.stream` says, from now, with the **Filter** and the
//! options of the page; what was written in between is not shown (`watch.resume` is the way to see it).

use super::page::plans::{page_plan, page_step, start_stream};
use super::page::state::{StreamStatus, WatchPage, context_page};
use super::stream::{StreamFrom, stream_args};
use super::text::control_text;
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Whether the stream is open, or opening: the button is **Stop**; otherwise **Start**.
#[must_use]
pub fn is_open(page: &WatchPage) -> bool {
    page.status == StreamStatus::Starting || page.status == StreamStatus::Watching
}

/// The button **Stop** or **Start**: its text and tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StopButton {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
}

/// The button: its text and tooltip.
#[must_use]
pub fn stop_button(page: &WatchPage) -> StopButton {
    let (label, tooltip) = if is_open(page) {
        (control_text::STOP, control_text::STOP_TIP)
    } else {
        (control_text::START, control_text::START_TIP)
    };
    StopButton { label: label.to_owned(), tooltip: tooltip.to_owned() }
}

/// Feature: watch.stop — close the stream when it is open; otherwise open it from now.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some((tab, page)) = context_page(context) else {
        return Ok(page_plan(control_text::STOP_TITLE, vec![], vec![]));
    };
    if is_open(page) {
        let step = page_step(control_text::STOP_STEP, "watch.close-stream", json!({ "tab": tab.as_str() }));
        return Ok(page_plan(control_text::STOP_TITLE, vec![step], vec![]));
    }
    let args = stream_args(tab.as_str(), page, StreamFrom::Now);
    Ok(page_plan(control_text::START_TITLE, vec![], vec![start_stream(tab, &args)]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    mod watch_stop {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::watch::page::state::{WatchPageEvent, reduce_watch_pages};
        use crate::watch::testing::{TAB, on_page, outcome_json, page_with, received, typescript_outcome, watching};
        use datardo_shared::feature::Plan;
        use datardo_shared::json::to_json;

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        #[test]
        fn closes_the_stream_when_it_is_open() {
            let page = page_with(&json!({ "status": "watching" }));
            let outcome = plan(&on_page("watch.stop", page), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("stop close"));
            let stopped = plan_of(outcome);
            assert_eq!(
                to_json(&stopped.steps),
                json!([{ "kind": "app", "text": "close the change stream", "action": "watch.close-stream", "args": { "tab": TAB } }])
            );
        }

        #[test]
        fn opens_the_stream_from_now_with_the_filter_and_the_options_of_the_page_when_it_is_stopped_or_failed() {
            let page = page_with(&json!({
                "status": "error",
                "filter": "{ a: 1 }",
                "fullDocument": false,
                "resumeToken": { "_data": "r" },
                "nextNumber": 9,
            }));
            let outcome = plan(&on_page("watch.stop", page), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("stop start"));
            let started = plan_of(outcome);
            assert!(started.steps.is_empty());
            assert_eq!(
                to_json(&started.after),
                json!([{
                    "kind": "start",
                    "feature": "watch.stream",
                    "target": { "kind": "tab", "tab": TAB },
                    "args": {
                        "tab": TAB,
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "orders",
                        "filter": "{ a: 1 }",
                        "fullDocument": false,
                        "nextNumber": 9,
                    },
                }])
            );
        }

        #[test]
        fn leaves_the_list_as_it_is_and_a_stopped_empty_page_says_to_press_start() {
            let pages =
                reduce_watch_pages(received(watching(), &[1]), &WatchPageEvent::Stopped { tab: TAB.to_owned() });
            assert_match(
                &to_json(pages.get(TAB).unwrap()),
                &json!({ "status": "stopped", "events": [{ "number": 1 }] }),
            );
        }
    }
}
