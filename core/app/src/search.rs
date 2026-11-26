//! Ported from `src/main/search.ts`
//!
//! What the search area does in the core (`search.show`, `search.scan`): one search at a time per Search documents
//! tab, carried out by `search_run.rs`, followed in the app's state for the page and on the status line as work in
//! progress (*Searching “mario” in Local*, with **Cancel**). A new search of the tab stops the one that runs; closing
//! the tab or disconnecting its connection stops it too. The news of a search that is no longer the tab's current one
//! is dropped.

use crate::app_reads::{needed_text, send, send_to_close};
use crate::connections::connection_name;
use crate::search_run::{Changed, SearchAsked, SearchRunPorts, run_search};
use crate::services::{Services, spawn};
use crate::stores::lock;
use datardo_features::search::model::page::{head_of, input_json, input_of, scan_json};
use datardo_features::search::text::progress;
use datardo_features::search::types::SearchRun;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_runner::work::WorkStart;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::search::SearchStateEvent;
use datardo_shared::state::tabs::{TabShows, TabsEvent};
use datardo_shared::text_units::js_trim;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The page of the Search documents tabs (`searchPage`).
pub const SEARCH_PAGE: &str = "search";

/// The search of a tab that runs now.
struct Running {
    id: u64,
    connection: ConnectionId,
    stop: CancellationToken,
}

/// The searches that run, one per tab at most.
#[derive(Default)]
pub struct Searches {
    running: Mutex<HashMap<TabId, Running>>,
    next: AtomicU64,
}

impl Searches {
    /// Whether the search `id` is the tab's current one.
    fn is_current(&self, tab: &TabId, id: u64) -> bool {
        lock(&self.running).get(tab).is_some_and(|running| running.id == id)
    }

    /// Stops the search of a tab, when one runs.
    pub fn stop(&self, tab: &TabId) {
        if let Some(running) = lock(&self.running).get(tab) {
            running.stop.cancel();
        }
    }

    /// Whether a search of the tab runs.
    #[must_use]
    pub fn is_running(&self, tab: &TabId) -> bool {
        lock(&self.running).contains_key(tab)
    }

    fn stop_on(&self, connection: &ConnectionId) {
        for running in lock(&self.running).values().filter(|running| &running.connection == connection) {
            running.stop.cancel();
        }
    }
}

fn dispatch(services: &Services, event: SearchStateEvent) {
    services.state.dispatch(AppEvent::Search(event));
}

/// Tells the page the news of a search, when it is still the tab's current one.
fn changed(services: &Services, tab: &TabId, id: u64, run: &SearchRun, scans: Changed<'_>) {
    if !services.searches.is_current(tab, id) {
        return;
    }
    let indices = match scans {
        Changed::All => {
            let scans = Some(run.scans.iter().map(scan_json).collect());
            dispatch(services, SearchStateEvent::Run { tab: tab.clone(), run: head_of(run), scans });
            return;
        }
        Changed::Scans(indices) => indices,
    };
    for &index in indices {
        if let Some(scan) = run.scans.get(index) {
            #[allow(clippy::cast_possible_wrap)]
            let index = index as i64;
            dispatch(services, SearchStateEvent::Scan { tab: tab.clone(), index, scan: scan_json(scan) });
        }
    }
    dispatch(services, SearchStateEvent::Run { tab: tab.clone(), run: head_of(run), scans: None });
}

fn ports(services: &Arc<Services>, tab: TabId, id: u64) -> SearchRunPorts {
    let sending = Arc::downgrade(services);
    let closing = Arc::downgrade(services);
    let timing = Arc::downgrade(services);
    let telling = Arc::downgrade(services);
    SearchRunPorts {
        send: Arc::new(move |request, cancel| {
            let services = sending.upgrade();
            Box::pin(async move {
                let Some(services) = services else { return Err(Thrown::cancelled()) };
                send(&services, &request, &cancel).await
            })
        }),
        close: Arc::new(move |request| {
            let services = closing.upgrade();
            Box::pin(async move {
                if let Some(services) = services {
                    send_to_close(&services, &request).await;
                }
            })
        }),
        now: Arc::new(move || timing.upgrade().map_or(0.0, |services| services.now())),
        changed: Arc::new(move |run, scans| {
            if let Some(services) = telling.upgrade() {
                changed(&services, &tab, id, run, scans);
            }
        }),
    }
}

/// `search.run` `{ tab, connection, input, fallback }`: a search of the tab with that input, the one running stopped.
fn start_search(services: &Arc<Services>, args: &Json) -> Result<Json, Thrown> {
    let tab = TabId::from(needed_text(args, "tab")?);
    let connection = ConnectionId::from(needed_text(args, "connection")?);
    let given = super_fields(args);
    let input = input_of(given.get("input").unwrap_or(&Json::Null));
    let fallback = given.get("fallback").and_then(Json::as_str).unwrap_or("test").to_owned();
    let Some(runner) = services.runner() else { return Err(Thrown::message("Datardo is not ready yet.")) };
    services.searches.stop(&tab);
    let id = services.searches.next.fetch_add(1, Ordering::SeqCst) + 1;
    let stop = CancellationToken::new();
    lock(&services.searches.running)
        .insert(tab.clone(), Running { id, connection: connection.clone(), stop: stop.clone() });
    let name = connection_name(services, &connection);
    let mut start = WorkStart::new("search.scan".into(), progress(js_trim(&input.text), &name));
    start.connection = Some(connection.clone());
    start.cancel = Some(stop);
    let work = runner.work().begin(start);
    // What the connection excludes from searches as the search starts: a change while it runs does not reach it.
    let exclusions = services
        .state
        .get()
        .connections
        .saved
        .iter()
        .find(|each| each.saved.id == connection)
        .and_then(|each| each.saved.exclusions.clone())
        .unwrap_or_default();
    #[allow(clippy::cast_precision_loss)]
    let asked = SearchAsked { id: id as f64, connection, input, fallback, exclusions };
    let ports = ports(services, tab.clone(), id);
    let weak = Arc::downgrade(services);
    spawn(async move {
        run_search(ports, asked, work.token().clone()).await;
        work.end(None);
        if let Some(services) = weak.upgrade() {
            let mut running = lock(&services.searches.running);
            if running.get(&tab).is_some_and(|running| running.id == id) {
                running.remove(&tab);
            }
        }
    });
    Ok(Json::Null)
}

fn super_fields(args: &Json) -> &JsonObject {
    crate::actions::fields(args)
}

/// The Search documents tab of a connection, when one is open.
fn search_tab_of(services: &Services, connection: &ConnectionId) -> Option<TabId> {
    let state = services.state.get();
    state
        .tabs
        .tabs
        .iter()
        .find(|tab| {
            matches!(&tab.shows, TabShows::Page { page, connection: shown, .. }
                if page == SEARCH_PAGE && shown == connection)
        })
        .map(|tab| tab.id.clone())
}

/// Asks the page of a connection something: a scope, or an input to search with.
fn ask(services: &Services, args: &Json, asked: Json) -> Result<Json, Thrown> {
    let connection = ConnectionId::from(needed_text(args, "connection")?);
    if let Some(tab) = search_tab_of(services, &connection) {
        dispatch(services, SearchStateEvent::Asked { tab, ask: asked });
    }
    Ok(Json::Null)
}

/// `search.set-scope` `{ connection, database, collections }`: the scope of the open page set to a node of the tree.
///
/// # Errors
/// Arguments without a connection or a database.
pub fn set_scope(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let database = needed_text(args, "database")?;
    let collections = super_fields(args).get("collections").cloned().unwrap_or_else(|| Json::Array(Vec::new()));
    let scope = serde_json::json!({ "scope": { "database": database, "collections": collections } });
    ask(services, args, scope)
}

/// `search.start` `{ connection, input }`: the open page filled with the input, which it searches with.
///
/// # Errors
/// Arguments without a connection.
pub fn start_page(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let input = input_of(super_fields(args).get("input").unwrap_or(&Json::Null));
    ask(services, args, serde_json::json!({ "input": input_json(&input) }))
}

/// The actions of the search area, by name.
pub fn search_actions(services: &Arc<Services>) -> Vec<(&'static str, datardo_runner::ports::AppAction)> {
    use crate::actions::at_once;
    let running = Arc::clone(services);
    let stopping = Arc::clone(services);
    let scoping = Arc::clone(services);
    let starting = Arc::clone(services);
    vec![
        ("search.run", at_once(move |args| start_search(&running, args))),
        (
            "search.stop",
            at_once(move |args| {
                stopping.searches.stop(&TabId::from(needed_text(args, "tab")?));
                Ok(Json::Null)
            }),
        ),
        ("search.set-scope", at_once(move |args| set_scope(&scoping, args))),
        ("search.start", at_once(move |args| start_page(&starting, args))),
    ]
}

/// What follows an event of the app's state: the search of a tab that closes stops, and those of a connection that is
/// disconnected or removed.
pub fn follow_event(services: &Services, event: &AppEvent) {
    match event {
        AppEvent::Tabs(TabsEvent::Closed { tab, .. }) => {
            services.searches.stop(tab);
            dispatch(services, SearchStateEvent::Forgotten { tab: tab.clone() });
        }
        AppEvent::Connections(ConnectionsEvent::State {
            connection,
            state: ConnectionStateName::NotConnected | ConnectionStateName::Failed,
            ..
        })
        | AppEvent::Connections(ConnectionsEvent::Removed { connection }) => services.searches.stop_on(connection),
        _ => {}
    }
}

/// Stops the search of a tab that closes, and those of a connection that is disconnected or removed.
pub fn start(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let Some(services) = weak.upgrade() {
            follow_event(&services, event);
        }
    }));
}
