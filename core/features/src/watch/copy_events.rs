//! Ported from `src/features/watch/copy-events.ts`
//! Feature: watch.copy-events
//!
//! Copies one change event as the server sent it, in mongosh syntax on several lines (`query.format`), or, for
//! **Copy the events shown**, a list `[ … ]` of those that pass the toggles and the search, oldest first. It writes
//! nothing; the status line says *Copied to the clipboard*.
//!
//! Started on the page's tab with `{ number }` for one change event, or `{ shown: true }` for those shown.

use super::page::state::{WatchPage, context_page};
use super::text::{control_text, copy_text};
use super::types::WatchEvent;
use super::visible_events::visible_events;
use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use crate::history::types::object_of;
use datardo_shared::feature::{After, Answers, Context, Decided, Level, NO_DANGER, Outcome, Plan, Undo, run};
use datardo_shared::json::Json;

/// The text of change events: one as a document, several as a list, in mongosh syntax on several lines.
#[must_use]
pub fn events_text(events: &[WatchEvent], as_list: bool) -> String {
    let value = if as_list {
        Json::Array(events.iter().map(|event| Json::Object(event.event.clone())).collect())
    } else {
        events.first().map_or(Json::Null, |event| Json::Object(event.event.clone()))
    };
    formatted_value(&value, Layout::Pretty { width: PRETTY_WIDTH, level: None })
}

/// The change events shown on the page, oldest first.
#[must_use]
pub fn shown_oldest_first(page: &WatchPage) -> Vec<WatchEvent> {
    let mut shown = visible_events(&page.events, &page.hidden_types, &page.search).shown;
    shown.reverse();
    shown
}

/// Feature: watch.copy-events — no step; what follows copies the change event, or those shown.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = object_of(answers.get("args"));
    let page = context_page(context).map(|(_, page)| page);
    let shown = args.get("shown") == Some(&Json::Bool(true));
    let number = args.get("number").and_then(Json::as_f64);
    let events: Vec<WatchEvent> = match page {
        None => vec![],
        Some(page) if shown => shown_oldest_first(page),
        #[allow(clippy::cast_precision_loss)]
        Some(page) => page.events.iter().filter(|event| Some(event.number as f64) == number).cloned().collect(),
    };
    let copies = shown || !events.is_empty();
    Ok(run(Plan {
        title: if shown { copy_text::TITLE_SHOWN } else { copy_text::TITLE_ONE }.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: control_text::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: if copies {
            vec![
                After::Copy { text: events_text(&events, shown) },
                After::Notify {
                    level: Level::Success,
                    text: copy_text::COPIED.to_owned(),
                    actions: None,
                    details: None,
                    element: None,
                },
            ]
        } else {
            vec![]
        },
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod watch_copy_events {
        use super::super::*;
        use crate::watch::testing::{on_page, outcome_json, page_of, typescript_outcome};
        use crate::watch::types::EventCategory;
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn copied_text(plan: &Plan) -> String {
            match plan.after.first() {
                Some(After::Copy { text }) => text.clone(),
                other => panic!("Expected a copy, got {other:?}"),
            }
        }

        #[test]
        fn copies_a_change_event_as_the_server_sent_it_and_says_so() {
            let answers = first_answers(json!({ "number": 1 }));
            let outcome = plan(&on_page("watch.copy-events", page_of(&["1"], vec![])), &answers).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("copy one"));
            let copied = plan_of(outcome);
            let text = copied_text(&copied);
            assert!(text.contains("operationType: \"insert\""), "{text}");
            assert!(text.contains("documentKey: { _id: 1 }"), "{text}");
            assert_eq!(
                to_json(&copied.after[1]),
                json!({ "kind": "notify", "level": "success", "text": "Copied to the clipboard" })
            );
        }

        #[test]
        fn copies_the_events_shown_as_a_list_oldest_first_without_those_hidden() {
            let page = page_of(&["1", "2-update", "3"], vec![EventCategory::Update]);
            let outcome = plan(&on_page("watch.copy-events", page), &first_answers(json!({ "shown": true }))).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("copy shown"));
            let text = copied_text(&plan_of(outcome));
            assert!(text.starts_with('['));
            assert!(text.find("token-1").unwrap() < text.find("token-3").unwrap());
            assert!(!text.contains("token-2"));
        }
    }
}
