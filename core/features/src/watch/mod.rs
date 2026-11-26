//! The Watch changes pages (`src/features/watch`).

pub mod commands;
pub mod copy_events;
pub mod export;
pub mod page;
pub mod pipeline;
pub mod text;
pub mod types;
pub mod visible_events;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the unit tests of the Watch changes area start from (`test/unit/watch/page.ts`): a page of change events,
    //! the app's state that holds it, and a context of a feature started on its tab. The change events are those
    //! `watch.event-summary` makes in TypeScript (`scripts/fixtures/watch.ts`), and so are the outcomes the tests
    //! compare whole.

    use super::page::state::{WatchPage, default_memory, new_page};
    use super::types::{EventCategory, WatchEvent, Watched};
    use crate::connection::testing::{context_of, mongo_connection, state_of};
    use datardo_shared::feature::{Context, Outcome};
    use datardo_shared::ids::TabId;
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::target::Target;
    use serde_json::json;

    const CHANGE_EVENTS: &str = include_str!("../../tests/fixtures/watch/change-events.json");
    const OUTCOMES: &str = include_str!("../../tests/fixtures/watch/outcomes.json");

    /// The tab of the page.
    pub const TAB: &str = "t-watch";

    /// The collection shop.orders of Local.
    pub fn orders() -> Watched {
        Watched {
            connection: "c-local".to_owned(),
            database: Some("shop".to_owned()),
            collection: Some("orders".to_owned()),
        }
    }

    /// A change event of the fixtures: `1`, `2-update`, `2-delete`, `3`, `4-update-long`.
    pub fn change_event(name: &str) -> WatchEvent {
        let events: Json = serde_json::from_str(CHANGE_EVENTS).unwrap();
        serde_json::from_value(events[name].clone()).unwrap()
    }

    /// A page watching shop.orders with these change events, these types hidden.
    pub fn page_of(events: &[&str], hidden_types: Vec<EventCategory>) -> WatchPage {
        WatchPage {
            events: events.iter().map(|name| change_event(name)).collect(),
            hidden_types,
            ..new_page(orders(), default_memory())
        }
    }

    /// A context of a feature started on the page's tab, with Local saved.
    pub fn on_page(feature: &str, page: WatchPage) -> Context {
        let mut state = state_of(&[mongo_connection(&json!({}))]);
        state.watch.insert(TAB, page);
        context_of(feature, state, Target::Tab { tab: TabId::from(TAB) })
    }

    /// The outcome TypeScript gives for the start of a test, by its name in the fixtures.
    pub fn typescript_outcome(name: &str) -> Json {
        let cases: Json = serde_json::from_str(OUTCOMES).unwrap();
        cases.as_array().unwrap().iter().find(|case| case["name"] == name).unwrap()["outcome"].clone()
    }

    /// The outcome as the JSON the window is sent.
    pub fn outcome_json(outcome: &Outcome) -> Json {
        to_json(outcome)
    }
}
