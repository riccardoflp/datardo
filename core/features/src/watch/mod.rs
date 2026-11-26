//! Ported from `src/features/watch/index.ts`
//! The Operations and the Reads of the Watch changes area, as the runner starts them. Derivations and views are not
//! listed. The stream itself is kept open by the app's change-stream driver (`watch.stream`), which changes the pages'
//! state, the part `watch` of the app's state.

pub mod clear;
pub mod commands;
pub mod copy_events;
pub mod enable_pre_images;
pub mod event_summary;
pub mod export;
pub mod page;
pub mod pause;
pub mod pipeline;
pub mod resume;
pub mod show;
pub mod stop;
pub mod stream;
pub mod text;
pub mod types;
pub mod visible_events;

use datardo_shared::feature::{OperationFeature, RunnableFeature};

/// The features of this area the runner can start, in the order of `index.ts`.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(OperationFeature { id: "watch.show", plan: show::plan }),
        RunnableFeature::Read(stream::feature()),
        RunnableFeature::Operation(OperationFeature { id: "watch.pause", plan: pause::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.stop", plan: stop::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.resume", plan: resume::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.clear", plan: clear::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.enable-pre-images", plan: enable_pre_images::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.copy-events", plan: copy_events::plan }),
        RunnableFeature::Operation(OperationFeature { id: "watch.export", plan: export::plan }),
        RunnableFeature::Read(export::FILE_READ),
        RunnableFeature::Read(show::PRE_IMAGES_READ),
        RunnableFeature::Operation(page::remember::feature()),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the unit tests of the Watch changes area start from (`test/unit/watch/page.ts`): a page in each state, the
    //! change events of the tests, the app's state that holds the page, and a context of a feature started on its tab.
    //! The outcomes some tests compare whole are those TypeScript gives (`scripts/fixtures/watch.ts`), and so are the
    //! change events of the fixtures, which a test compares with those `watch.event-summary` makes here.

    use super::event_summary::event_summary;
    use super::page::state::{WatchPage, WatchPageEvent, WatchPages, default_memory, new_page, reduce_watch_pages};
    use super::types::{EventCategory, WatchEvent, Watched};
    use crate::connection::testing::{context_of, from_json, merged};
    use crate::history::testing::mongo_state;
    use datardo_shared::connection::ServerInfo;
    use datardo_shared::feature::{Context, Outcome, ReadStart};
    use datardo_shared::ids::TabId;
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::AppState;
    use datardo_shared::target::Target;
    use serde_json::json;

    const CHANGE_EVENTS: &str = include_str!("../../tests/fixtures/watch/change-events.json");
    const OUTCOMES: &str = include_str!("../../tests/fixtures/watch/outcomes.json");
    const READS: &str = include_str!("../../tests/fixtures/watch/reads.json");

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

    /// A reply recorded from MongoDB 8.2 (`test/fixtures/replies`): `watch-change-events`, `buildInfo`.
    pub fn recorded(name: &str) -> Json {
        let text = match name {
            "watch-change-events" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-watch-change-events.json")
            }
            "buildInfo" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-buildInfo.json"),
            _ => panic!("no recorded reply {name}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// A change event of the type, numbered, with these fields added or replaced (`changeEvent` of `page.ts`).
    pub fn change_event_of(number: u64, r#type: &str, fields: &Json) -> WatchEvent {
        let mut change = json!({
            "_id": { "_data": format!("token-{number}") },
            "operationType": r#type,
            "ns": { "db": "shop", "coll": "orders" },
            "documentKey": { "_id": { "$numberInt": number.to_string() } },
            "wallTime": { "$date": { "$numberLong": (1_763_400_000_000 + number).to_string() } },
        });
        if r#type == "insert" {
            change["fullDocument"] = json!({ "_id": { "$numberInt": number.to_string() }, "status": "new" });
        }
        let change = merged(change, fields);
        event_summary(&change, number, 0.0)
    }

    /// A change event of the fixtures: `1`, `2-update`, `2-delete`, `3`, `4-update-long`.
    pub fn change_event(name: &str) -> WatchEvent {
        match name {
            "1" => change_event_of(1, "insert", &json!({})),
            "2-update" => {
                change_event_of(2, "update", &json!({ "updateDescription": { "updatedFields": { "a": 1 } } }))
            }
            "2-delete" => change_event_of(2, "delete", &json!({})),
            "3" => change_event_of(3, "insert", &json!({})),
            "4-update-long" => change_event_of(
                4,
                "update",
                &json!({ "updateDescription": { "updatedFields": { "total": { "$numberLong": "5" } } } }),
            ),
            _ => panic!("no change event {name}"),
        }
    }

    /// The change event TypeScript's `watch.event-summary` made for a name of the fixtures.
    pub fn typescript_change_event(name: &str) -> Json {
        let events: Json = serde_json::from_str(CHANGE_EVENTS).unwrap();
        events[name].clone()
    }

    /// A page watching `watched`, its fields changed by `overrides` (the JSON of the page's fields).
    pub fn page_of_watched(overrides: &Json, watched: Watched) -> WatchPage {
        from_json(merged(to_json(&new_page(watched, default_memory())), overrides))
    }

    /// A page watching shop.orders, its fields changed by `overrides`.
    pub fn page_with(overrides: &Json) -> WatchPage {
        page_of_watched(overrides, orders())
    }

    /// A page watching shop.orders with these change events of the fixtures, these types hidden.
    pub fn page_of(events: &[&str], hidden_types: Vec<EventCategory>) -> WatchPage {
        WatchPage {
            events: events.iter().map(|name| change_event(name)).collect(),
            hidden_types,
            ..new_page(orders(), default_memory())
        }
    }

    /// The app's state with Local and Production connected to a MongoDB server of this topology and version.
    pub fn mongo_state_of(topology: &str, version: &str) -> AppState {
        let mut state = mongo_state(topology);
        for id in ["c-local", "c-production"] {
            if let Some(ServerInfo::Mongodb(info)) =
                state.connections.live.get_mut(id).and_then(|live| live.server.as_mut())
            {
                version.clone_into(&mut info.version);
            }
        }
        state
    }

    /// A context of a feature started on the page's tab, with Local and Production connected to a replica set.
    pub fn on_page(feature: &str, page: WatchPage) -> Context {
        let mut state = mongo_state("replica-set");
        state.watch.insert(TAB, page);
        context_of(feature, state, Target::Tab { tab: TabId::from(TAB) })
    }

    /// The pages with shop.orders opened, its stream answered once with the resume token `{ _data: "a" }`.
    pub fn watching() -> WatchPages {
        let opened = reduce_watch_pages(
            WatchPages::new(),
            &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
        );
        let starting = reduce_watch_pages(opened, &WatchPageEvent::Starting { tab: TAB.to_owned() });
        reduce_watch_pages(
            starting,
            &WatchPageEvent::Received {
                tab: TAB.to_owned(),
                events: vec![],
                resume_token: Some(json!({ "_data": "a" })),
                invalidated: false,
            },
        )
    }

    /// The pages after the stream gave these inserts.
    pub fn received(pages: WatchPages, numbers: &[u64]) -> WatchPages {
        reduce_watch_pages(
            pages,
            &WatchPageEvent::Received {
                tab: TAB.to_owned(),
                events: numbers.iter().map(|number| change_event_of(*number, "insert", &json!({}))).collect(),
                resume_token: None,
                invalidated: false,
            },
        )
    }

    /// The outcome TypeScript gives for the start of a test, by its name in the fixtures.
    pub fn typescript_outcome(name: &str) -> Json {
        let cases: Json = serde_json::from_str(OUTCOMES).unwrap();
        cases.as_array().unwrap().iter().find(|case| case["name"] == name).unwrap()["outcome"].clone()
    }

    /// What TypeScript's `watch.stream` sends for the start of a test, by its name in the fixtures.
    pub fn typescript_read(name: &str) -> Json {
        let cases: Json = serde_json::from_str(READS).unwrap();
        cases.as_array().unwrap().iter().find(|case| case["name"] == name).unwrap()["read"].clone()
    }

    /// What a Read's `request` gives, as the JSON TypeScript gave.
    pub fn read_start_json(start: &ReadStart) -> Json {
        match start {
            ReadStart::Request(request) => to_json(request),
            ReadStart::Outcome(outcome) => to_json(outcome),
        }
    }

    /// The outcome as the JSON the window is sent.
    pub fn outcome_json(outcome: &Outcome) -> Json {
        to_json(outcome)
    }

    #[test]
    fn the_change_events_of_the_fixtures_are_those_typescript_makes() {
        for name in ["1", "2-update", "2-delete", "3", "4-update-long"] {
            assert_eq!(to_json(&change_event(name)), typescript_change_event(name), "{name}");
        }
    }
}
