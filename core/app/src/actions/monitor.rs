//! Ported from `src/main/actions/monitor.ts`
//!
//! The actions of the Monitor page the runner carries out for its app steps: `monitor.open-query`, the step of
//! `monitor.open-slow-query` (which **Open** and **Explain** of the Index advisor start too), which opens the
//! collection tab of a slow operation, or makes it active, with its query in the query bar or its stages in the
//! pipeline editor, on the Documents section or on the Explain section; the window then runs it, as for a saved query
//! (`saved-query.run`).

use super::{at_once, fields};
use crate::app_reads::needed_text;
use crate::services::Services;
use crate::tabs::{Opening, open_tab};
use datardo_features::explain::show::EXPLAIN_SECTION;
use datardo_features::monitor::open_slow_query::opened_query_text;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::saved_query::SavedQueryEvent;
use datardo_shared::state::tabs::{Tab, TabSeed, TabShows};
use std::sync::Arc;

/// The section the tab opens on: Explain with **Explain**, else Documents.
const DOCUMENTS_SECTION: &str = "documents";

/// `monitor.open-query` `{ connection, database, collection, filter?, sort?, projection?, pipeline?, explain }`.
///
/// # Errors
/// *The action needs `name`.* without the place, or when the tab could not be opened.
pub fn open_query(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let connection = ConnectionId::from(needed_text(args, "connection")?);
    let database = needed_text(args, "database")?.to_owned();
    let collection = needed_text(args, "collection")?.to_owned();
    let section =
        if fields(args).get("explain") == Some(&Json::Bool(true)) { EXPLAIN_SECTION } else { DOCUMENTS_SECTION };
    let shows = |tab: &Tab| {
        matches!(&tab.shows, TabShows::Collection { connection: on, database: of, collection: named, .. }
            if *on == connection && *of == database && *named == collection)
    };
    let seed = TabSeed {
        shows: TabShows::Collection {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: None,
        },
        section: Some(section.to_owned()),
        memory: None,
        draft: None,
    };
    open_tab(services, seed, Opening::shown());
    let state = services.state.get();
    let tab = state
        .tabs
        .tabs
        .iter()
        .find(|each| Some(&each.id) == state.tabs.active.as_ref() && shows(each))
        .or_else(|| state.tabs.tabs.iter().find(|each| shows(each)));
    let Some(tab) = tab else {
        return Err(Thrown::message(format!("The tab of {database}.{collection} could not be opened.")));
    };
    let query = opened_query_text(args);
    services.state.dispatch(AppEvent::SavedQuery(SavedQueryEvent::Loaded { tab: tab.id.clone(), query }));
    Ok(Json::Null)
}

/// The actions of the Monitor page.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let opening = Arc::clone(services);
    vec![("monitor.open-query", at_once(move |args| open_query(&opening, args)))]
}
