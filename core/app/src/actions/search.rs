//! Ported from `src/main/actions/search.ts`
//!
//! The actions of the search area the runner carries out for its app steps (`search.show`, `search.open-in-collection`):
//! starting and stopping the search of a tab, setting the scope of the page or filling it for the tool `open_search`,
//! and `query.open-filtered`, which opens a collection tab on its Documents section with a filter and runs it. The
//! relation area opens the documents a reference names through the same action (`relation.open-referenced`,
//! `relation.open-referencing`).

use super::{at_once, text};
use crate::app_reads::needed_text;
use crate::search::search_actions;
use crate::services::Services;
use crate::tabs::{Opening, open_tab};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::saved_query::SavedQueryEvent;
use datardo_shared::state::tabs::{Tab, TabSeed, TabShows};
use serde_json::json;
use std::sync::Arc;

/// The collection a tab is opened on.
pub struct Where {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

impl Where {
    /// The collection the arguments name.
    ///
    /// # Errors
    /// *The action needs …* for a part that is missing.
    pub fn of(args: &Json) -> Result<Self, Thrown> {
        Ok(Self {
            connection: ConnectionId::from(needed_text(args, "connection")?),
            database: needed_text(args, "database")?.to_owned(),
            collection: needed_text(args, "collection")?.to_owned(),
        })
    }

    fn shown_by(&self, tab: &Tab) -> bool {
        matches!(&tab.shows, TabShows::Collection { connection, database, collection, .. }
            if *connection == self.connection && *database == self.database && *collection == self.collection)
    }
}

/// Opens the collection tab, or makes it active, on `section`; the tab, the active one first.
///
/// # Errors
/// *The tab of … could not be opened.*
pub fn opened_collection_tab(services: &Services, at: &Where, section: Option<String>) -> Result<TabId, Thrown> {
    let shows = TabShows::Collection {
        connection: at.connection.clone(),
        database: at.database.clone(),
        collection: at.collection.clone(),
        view: None,
    };
    open_tab(services, TabSeed { shows, section, memory: None, draft: None }, Opening::shown());
    let state = services.state.get();
    let tabs = &state.tabs;
    tabs.tabs
        .iter()
        .find(|each| tabs.active.as_ref() == Some(&each.id) && at.shown_by(each))
        .or_else(|| tabs.tabs.iter().find(|each| at.shown_by(each)))
        .map(|tab| tab.id.clone())
        .ok_or_else(|| Thrown::message(format!("The tab of {}.{} could not be opened.", at.database, at.collection)))
}

/// `query.open-filtered` `{ connection, database, collection, filter, sort, projection }`: the collection tab, opened
/// or made active, with the query put in its bar; the window then shows it and runs it (`query.run`), as for a saved
/// query (`saved-query.run`). A tab of the collection already open shows the new filter in place of its own.
///
/// # Errors
/// Arguments that name no collection, or a tab that could not be opened.
pub fn open_filtered(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let at = Where::of(args)?;
    let tab = opened_collection_tab(services, &at, None)?;
    let part = |name: &str| text(args, name).unwrap_or_default().to_owned();
    let query =
        json!({ "kind": "find", "filter": part("filter"), "sort": part("sort"), "projection": part("projection") });
    services.state.dispatch(AppEvent::SavedQuery(SavedQueryEvent::Loaded { tab, query }));
    Ok(Json::Null)
}

/// The actions of the search area, and `query.open-filtered`.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let opening = Arc::clone(services);
    let mut actions = search_actions(services);
    actions.push(("query.open-filtered", at_once(move |args| open_filtered(&opening, args))));
    actions
}
