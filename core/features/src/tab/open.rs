//! Ported from `src/features/tab/open.ts`
//! Feature: tab.open. Shows something in a tab of the main island: what every feature that shows a page starts, with
//! what to show (`args.shows`). What already has a tab gets no second one: that tab is made active, and what came with
//! the request (its section, its query text) is given to it.

use super::same_target::target_key;
use super::text;
use super::title::new_playground_title;
use super::types::{StartedWith, is_saved, read_memory, read_tab_shows, started_with, step_name};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::feature::{After, Answers, Context, Decided, Failure, OperationFeature, Outcome, refuse, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::tabs::{Draft, Tab, TabMemory, TabShows, connection_of_shows};
use datardo_shared::target::Target;

/// What is asked to be opened.
#[derive(Clone, PartialEq, Debug)]
pub struct OpenRequest {
    /// What to show.
    pub shows: TabShows,
    /// Asked for in the background: a click with the middle button or with `Ctrl`, `Ctrl+Enter` in Go to.
    pub background: bool,
    /// The section to show.
    pub section: Option<String>,
    /// What the tab keeps.
    pub memory: Option<TabMemory>,
    /// The text a new tab opens with, unsaved: a new document's, from the insert dialog (`document.open`).
    pub draft: Option<Draft>,
}

/// The draft given with a request: `{ text, original? }`; `None` when it is not one.
#[must_use]
pub fn draft_of(value: Option<&Json>) -> Option<Draft> {
    let object = value?.as_object()?;
    let draft_text = object.get("text")?.as_str()?.to_owned();
    Some(Draft { text: draft_text, original: object.get("original").and_then(Json::as_str).map(str::to_owned) })
}

/// The request of `args`: `{ shows, background?, section?, memory?, draft? }`; `None` when `shows` is not a tab.
#[must_use]
pub fn open_request(answers: &Answers) -> Option<OpenRequest> {
    let StartedWith::Object(args) = started_with(answers) else {
        return None;
    };
    let shows = read_tab_shows(args.get("shows")?)?;
    Some(OpenRequest {
        shows,
        background: args.get("background") == Some(&Json::Bool(true)),
        section: args.get("section").and_then(Json::as_str).map(str::to_owned),
        memory: args.get("memory").and_then(read_memory),
        draft: draft_of(args.get("draft")),
    })
}

/// The open tab that shows the same thing (`tab.same-target`), when there is one.
#[must_use]
pub fn same_tab<'a>(state: &'a AppState, shows: &TabShows) -> Option<&'a Tab> {
    let key = target_key(shows, state.app.platform);
    state.tabs.tabs.iter().find(|tab| target_key(&tab.shows, state.app.platform) == key)
}

/// A playground never saved with no title yet is given **Playground** and the lowest number free in its group.
fn titled(state: &AppState, shows: &TabShows) -> TabShows {
    let TabShows::Playground { connection, title, file: None } = shows else {
        return shows.clone();
    };
    if !title.is_empty() {
        return shows.clone();
    }
    let siblings: Vec<TabShows> = state
        .tabs
        .tabs
        .iter()
        .filter(|tab| connection_of_shows(&tab.shows) == Some(connection))
        .map(|tab| tab.shows.clone())
        .collect();
    TabShows::Playground { connection: connection.clone(), title: new_playground_title(&siblings), file: None }
}

/// What follows: connecting the connection of a tab opened and shown, when it is not connected.
fn connecting(state: &AppState, request: &OpenRequest) -> Vec<After> {
    match connection_of_shows(&request.shows) {
        Some(connection)
            if !request.background
                && connection_state(&state.connections, connection) == ConnectionStateName::NotConnected =>
        {
            vec![After::Start {
                feature: FeatureId::from("connection.connect"),
                target: Target::Connection { connection: connection.clone() },
                args: None,
            }]
        }
        _ => Vec::new(),
    }
}

/// What came with the request and is given to the tab: `{ section?, memory? }`.
fn given(request: &OpenRequest) -> JsonObject {
    let mut given = JsonObject::new();
    if let Some(section) = &request.section {
        given.insert("section".to_owned(), Json::from(section.as_str()));
    }
    if let Some(memory) = &request.memory {
        given.insert("memory".to_owned(), to_json(memory));
    }
    given
}

/// The form of a new connection, whose engine and folder are not part of what tells it apart.
fn is_new_form(shows: &TabShows) -> bool {
    matches!(shows, TabShows::App { edits: None, engine: Some(_), .. })
}

/// The plan for a request: make the tab that shows it active, or open a new one.
#[must_use]
pub fn plan_of(state: &AppState, request: &OpenRequest) -> Outcome {
    if let Some(connection) = connection_of_shows(&request.shows)
        && !is_saved(state, connection)
    {
        return refuse("tab.open/no-connection", text::refusals::NO_CONNECTION);
    }
    let shows = titled(state, &request.shows);
    if let Some(open) = same_tab(state, &shows) {
        let mut args = JsonObject::new();
        args.insert("tab".to_owned(), Json::from(open.id.as_str()));
        args.extend(given(request));
        if is_new_form(&shows) && open.shows != shows {
            // The form of a new connection is one: it takes the engine and the folder asked (`connection.add`).
            args.insert("shows".to_owned(), to_json(&shows));
        }
        let step = app_step(&text::steps::activate(&step_name(state, &open.shows)), "tab.activate", Json::Object(args));
        return run(app_plan(text::plans::OPEN, vec![step], Vec::new()));
    }
    let mut args = JsonObject::new();
    args.insert("shows".to_owned(), to_json(&shows));
    args.insert("background".to_owned(), Json::Bool(request.background));
    args.extend(given(request));
    if let Some(draft) = &request.draft {
        args.insert("draft".to_owned(), to_json(draft));
    }
    let step = app_step(&text::steps::open(&step_name(state, &shows)), "tab.open", Json::Object(args));
    run(app_plan(text::plans::OPEN, vec![step], connecting(state, request)))
}

/// Opens what `args.shows` names, or makes its tab active.
///
/// # Errors
/// When `args.shows` is not something a tab shows.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let request = open_request(answers).ok_or_else(|| Failure::new("tab.open needs what to show."))?;
    Ok(plan_of(&context.state, &request))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.open", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::testing::{Harness, cache_local, collection, drawn_groups, keys, orders};
    use serde_json::json;

    mod tab_open {
        use super::*;

        #[test]
        fn opens_new_document_1_with_the_text_of_the_insert_dialog_as_its_draft_unsaved() {
            let mut h = Harness::new();
            let shows = json!({
                "kind": "document", "connection": "local", "database": "shop", "collection": "orders",
                "id": "New document 1", "newDocument": 1,
            });
            h.start(FEATURE, json!({ "shows": shows, "draft": { "text": "{ name: \"Ada\" }" } }));
            let tab = to_json(&h.state.tabs.tabs[0]);
            assert_eq!(tab["unsaved"], true);
            assert_eq!(tab["draft"], json!({ "text": "{ name: \"Ada\" }" }));
            assert_eq!(tab["shows"]["newDocument"], 1);
        }

        #[test]
        fn opens_the_collection_tab_at_the_end_of_local_and_makes_it_active_a_second_click_opens_nothing() {
            let mut h = Harness::four_tabs();
            let first = h.open(&collection("products", "shop", None), false);
            assert_eq!(Harness::step_texts(&first), ["open the tab shop.products of Local"]);
            assert_eq!(h.active().as_deref(), Some("products"));
            let second = h.open(&collection("products", "shop", None), false);
            assert_eq!(Harness::step_texts(&second), ["make the tab shop.products of Local active"]);
            assert_eq!(h.titles(), ["Home", "orders", "users", "products", "Keys"]);
        }

        #[test]
        fn the_form_of_a_new_connection_is_one_asked_again_for_redis_it_is_shown_and_takes_redis() {
            let mut h = Harness::new();
            let form =
                |engine: &str| json!({ "shows": { "kind": "app", "page": "connection-form", "engine": engine } });
            h.start(FEATURE, form("mongodb"));
            h.start(FEATURE, json!({ "shows": { "kind": "app", "page": "home" } }));
            let again = h.start(FEATURE, form("redis"));
            assert_eq!(Harness::step_texts(&again).len(), 1);
            assert_eq!(h.titles(), ["New connection", "Home"]);
            assert_eq!(to_json(&h.tab("New connection").shows)["engine"], "redis");
            assert_eq!(h.active().as_deref(), Some("New connection"));
        }

        #[test]
        fn opening_a_saved_query_of_shop_orders_gives_its_filter_to_the_tab_that_is_open() {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, json!({ "shows": to_json(&orders()), "memory": { "query": "{ status: \"new\" }" } }));
            assert_eq!(
                h.tab("orders").memory.as_ref().and_then(|memory| memory.query.as_deref()),
                Some("{ status: \"new\" }")
            );
            assert_eq!(h.active().as_deref(), Some("orders"));
        }

        #[test]
        fn a_click_with_the_middle_button_adds_the_tab_and_leaves_the_active_tab_active_its_page_does_not_load() {
            let mut h = Harness::four_tabs();
            h.open(&collection("products", "shop", None), true);
            assert_eq!(h.active().as_deref(), Some("users"));
            assert!(!h.tab("products").loaded);
            let products = h.tab("products").id.clone();
            h.start(ACTIVATE, json!({ "tab": products.as_str() }));
            assert!(h.tab("products").loaded);
        }

        #[test]
        fn opening_the_first_tab_of_cache_local_adds_its_group_after_the_last_group() {
            let mut h = Harness::new();
            h.open(&orders(), false);
            h.open(&keys(0, None), false);
            let names: Vec<Option<String>> =
                drawn_groups(&h.state).into_iter().map(|group| group.label.map(|label| label.name)).collect();
            assert_eq!(names, [Some("Local".to_owned()), Some("Cache local".to_owned())]);
        }

        #[test]
        fn opening_a_collection_of_a_connection_that_is_not_connected_connects_it() {
            let mut h = Harness::new();
            let outcome = to_json(&h.open(&orders(), false));
            assert_eq!(outcome["plan"]["after"][0]["kind"], "start");
            assert_eq!(outcome["plan"]["after"][0]["feature"], "connection.connect");
        }

        #[test]
        fn a_tab_of_a_connection_removed_in_the_meantime_is_refused_that_connection_no_longer_exists() {
            let mut h = Harness::of(vec![cache_local()]);
            let outcome = to_json(&h.open(&orders(), false));
            assert_eq!(outcome["kind"], "refuse");
            assert_eq!(outcome["code"], "tab.open/no-connection");
            assert_eq!(outcome["message"], "That connection no longer exists.");
        }
    }
}
