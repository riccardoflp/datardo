//! Ported from `src/features/watch/page/remember.ts`
//! What a Watch changes page remembers, changed from its toolbar: the type toggles and the search
//! (`watch.visible-events`), and, while the stream is not open, the text of **Filter** and **Current document on
//! update** (`watch.stream` remembers them when it opens the stream). The tab keeps them, also across a restart
//! (`tab.restore`). The app step `watch.remember` changes the page; it writes nothing to a deployment.
//!
//! Started on the page's tab with what changed: `{ hiddenTypes }`, `{ search }`, `{ filter }` or `{ fullDocument }`.

use super::plans::{page_plan, page_step};
use super::state::context_page;
use crate::history::types::object_of;
use crate::watch::text::remember_text;
use crate::watch::types::{EVENT_CATEGORIES, category_of};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::watch::WatchMemoryChange;

/// The identifier of the operation, a variant of the card of the toggles and the search.
pub const REMEMBER_ID: &str = "watch.visible-events:remember";

/// What the arguments change of what the page remembers; fields that are not one are left out. The types hidden are
/// those of the toggles any of the given types is of, in the order of the toggles.
#[must_use]
pub fn memory_change(args: &Json) -> WatchMemoryChange {
    let fields = object_of(Some(args));
    let hidden_types = fields.get("hiddenTypes").and_then(Json::as_array).map(|hidden| {
        EVENT_CATEGORIES
            .into_iter()
            .filter(|each| {
                hidden.iter().any(|r#type| r#type.as_str().is_some_and(|r#type| category_of(r#type) == *each))
            })
            .collect()
    });
    WatchMemoryChange {
        filter: fields.get("filter").and_then(Json::as_str).map(str::to_owned),
        full_document: fields.get("fullDocument").and_then(Json::as_bool),
        hidden_types,
        search: fields.get("search").and_then(Json::as_str).map(str::to_owned),
    }
}

/// The change as JSON, its fields in the order TypeScript writes them: `hiddenTypes`, `search`, `filter`,
/// `fullDocument`.
#[must_use]
pub fn memory_change_fields(change: &WatchMemoryChange) -> JsonObject {
    let mut fields = JsonObject::new();
    if let Some(hidden) = &change.hidden_types {
        fields.insert("hiddenTypes".to_owned(), to_json(hidden));
    }
    if let Some(search) = &change.search {
        fields.insert("search".to_owned(), Json::String(search.clone()));
    }
    if let Some(filter) = &change.filter {
        fields.insert("filter".to_owned(), Json::String(filter.clone()));
    }
    if let Some(full_document) = change.full_document {
        fields.insert("fullDocument".to_owned(), Json::Bool(full_document));
    }
    fields
}

/// The app step that changes what the page of the tab remembers; none when the target is not a page.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let change = memory_change_fields(&memory_change(answers.get("args").unwrap_or(&Json::Null)));
    let Some((tab, _)) = context_page(context).filter(|_| !change.is_empty()) else {
        return Ok(page_plan(remember_text::TITLE, vec![], vec![]));
    };
    let mut args = JsonObject::new();
    args.insert("tab".to_owned(), Json::String(tab.as_str().to_owned()));
    args.extend(change);
    let step = page_step(remember_text::STEP, "watch.remember", Json::Object(args));
    Ok(page_plan(remember_text::TITLE, vec![step], vec![]))
}

/// The operation, as the runner starts it.
#[must_use]
pub fn feature() -> OperationFeature {
    OperationFeature { id: "watch.visible-events:remember", plan }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    mod watch_visible_events {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::tab::types::read_memory;
        use crate::watch::page::state::{WatchPageEvent, WatchPages, reduce_watch_pages};
        use crate::watch::testing::{TAB, on_page, orders, outcome_json, page_with, typescript_outcome};
        use datardo_shared::feature::{Step, first_answers};
        use serde_json::json;

        fn change(args: Json) -> Json {
            to_json(&memory_change(&args))
        }

        #[test]
        fn remembers_the_types_hidden_and_the_search_keeping_only_what_the_arguments_change() {
            assert_eq!(
                change(json!({ "hiddenTypes": ["delete", "drop", "nonsense"] })),
                json!({ "hiddenTypes": ["delete", "other"] })
            );
            assert_eq!(change(json!({ "search": "paid" })), json!({ "search": "paid" }));
            assert_eq!(
                change(json!({ "filter": "{ \"operationType\": \"insert\" }", "fullDocument": false })),
                json!({ "filter": "{ \"operationType\": \"insert\" }", "fullDocument": false })
            );
            assert_eq!(change(json!({ "search": 3, "other": true })), json!({}));
        }

        #[test]
        fn changes_the_page_with_an_app_step_writing_nothing_to_the_deployment() {
            let context = on_page(REMEMBER_ID, page_with(&json!({})));
            let Outcome::Run { plan: remembered } =
                plan(&context, &first_answers(json!({ "search": "paid" }))).unwrap()
            else {
                panic!("Expected a plan.");
            };
            assert_eq!(remembered.steps.len(), 1);
            assert_match(
                &to_json(&remembered.steps[0]),
                &json!({ "kind": "app", "action": "watch.remember", "args": { "tab": TAB, "search": "paid" } }),
            );
            let Outcome::Run { plan: empty } = plan(&context, &first_answers(json!({}))).unwrap() else {
                panic!("Expected a plan.");
            };
            assert_eq!(empty.steps, Vec::<Step>::new());
            let all =
                json!({ "fullDocument": true, "filter": "{}", "search": "paid", "hiddenTypes": ["drop", "delete"] });
            assert_eq!(outcome_json(&plan(&context, &first_answers(all)).unwrap()), typescript_outcome("remember"));
        }

        #[test]
        fn keeps_what_the_page_remembers_in_the_tab_across_a_restart() {
            let memory =
                json!({ "filter": "{}", "fullDocument": false, "hiddenTypes": ["update", "bogus"], "search": "x" });
            assert_eq!(
                to_json(&read_memory(&json!({ "watch": memory }))),
                json!({ "watch": { "filter": "{}", "fullDocument": false, "hiddenTypes": ["update"], "search": "x" } })
            );
            assert_eq!(read_memory(&json!({ "watch": { "filter": 3 } })), None);
        }

        #[test]
        fn applies_what_was_remembered_to_the_page() {
            let opened = reduce_watch_pages(
                WatchPages::new(),
                &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
            );
            let pages = reduce_watch_pages(
                opened,
                &WatchPageEvent::Remembered {
                    tab: TAB.to_owned(),
                    memory: WatchMemoryChange { search: Some("paid".to_owned()), ..WatchMemoryChange::default() },
                },
            );
            assert_eq!(pages.get(TAB).unwrap().search, "paid");
        }
    }

    mod watch_show {
        use crate::watch::page::state::{WatchPageEvent, WatchPages, reduce_watch_pages};
        use crate::watch::testing::{TAB, orders};

        #[test]
        fn keeps_the_version_of_the_server_the_page_was_opened_on() {
            let opened = reduce_watch_pages(
                WatchPages::new(),
                &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
            );
            let pages = reduce_watch_pages(
                opened,
                &WatchPageEvent::ServerVersion { tab: TAB.to_owned(), version: "8.2.1".to_owned() },
            );
            assert_eq!(pages.get(TAB).and_then(|page| page.server_version.as_deref()), Some("8.2.1"));
        }
    }
}
