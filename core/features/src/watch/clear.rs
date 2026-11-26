//! Ported from `src/features/watch/clear.ts`
//! Feature: watch.clear
//!
//! Empties the list of change events, what a pause holds and the count of the dropped, with the app step
//! `watch.clear`; the inspector island shows nothing. The stream goes on as it was, the next change event has the next
//! number, and the resume token stays. It asks nothing: the change events are a view of what happened, not data.

use super::page::plans::{page_plan, page_step};
use super::page::state::context_page;
use super::text::control_text;
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use serde_json::json;

/// Feature: watch.clear — the app step that empties the list of the page.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let steps = context_page(context)
        .map(|(tab, _)| page_step(control_text::CLEAR_STEP, "watch.clear", json!({ "tab": tab.as_str() })))
        .into_iter()
        .collect();
    Ok(page_plan(control_text::CLEAR_TITLE, steps, vec![]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    mod watch_clear {
        use super::super::*;
        use crate::watch::page::state::{WatchPageEvent, reduce_watch_pages};
        use crate::watch::testing::{TAB, on_page, outcome_json, page_with, received, typescript_outcome, watching};
        use datardo_shared::json::to_json;

        #[test]
        fn empties_the_list_with_an_app_step_the_next_change_event_has_the_next_number() {
            let outcome = plan(&on_page("watch.clear", page_with(&json!({}))), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("clear"));
            let Outcome::Run { plan: cleared } = outcome else {
                panic!("Expected a plan.");
            };
            assert_eq!(
                to_json(&cleared.steps),
                json!([{
                    "kind": "app",
                    "text": "remove the change events from the list",
                    "action": "watch.clear",
                    "args": { "tab": TAB },
                }])
            );
            let mut pages = reduce_watch_pages(
                received(watching(), &[1, 2]),
                &WatchPageEvent::Selected { tab: TAB.to_owned(), number: Some(2) },
            );
            pages = reduce_watch_pages(pages, &WatchPageEvent::Cleared { tab: TAB.to_owned() });
            let page = pages.get(TAB).unwrap();
            assert_eq!((page.events.len(), page.dropped, page.next_number), (0, 0, 3));
            assert_eq!(page.selected, None);
        }
    }
}
