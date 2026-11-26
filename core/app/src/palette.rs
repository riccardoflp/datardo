//! Ported from `src/main/palette.ts`
//!
//! Go to and Home in the core: `home.json` (data.md), which keeps the recent places (`palette.recent`) and what Home
//! remembers (the engine of its filter, the folders collapsed), loaded at start and written after each change. The
//! places of a connection that is removed go with it (`tab.connection-gone`). Home is the tab shown when no tab is
//! restored at start and when the last tab is gone (`home.show`, D7).
//!
//! The rules of the list are `palette.recent`'s (`datardo_features::palette::recent`).

use crate::services::{Services, spawn};
use crate::stores::{Flushable, Kept};
use crate::tabs::{Opening, open_tab};
use datardo_features::palette::recent::{RECENT_KEPT, read_recent_place, with_saved_only};
use datardo_features::tab::types::tab_when_none_left;
use datardo_runner::ports::StateHolder;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::palette::{EngineChoice, HomeChoices, PaletteEvent, RecentPlace};
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::tabs::TabSeed;
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::{Found, StoredFile, Unreadable};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What `home.json` holds.
#[derive(Clone, PartialEq, Debug)]
pub struct HomeFileContent {
    /// The recent places.
    pub places: Vec<RecentPlace>,
    /// What Home remembers.
    pub home: HomeChoices,
}

/// The kind of `home.json`: `{ "version": 1, "places": [{ shows, section?, at }], "engine", "collapsed": [] }`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HomeFile;

impl StoredFile for HomeFile {
    type Value = HomeFileContent;

    fn path(&self) -> String {
        "home.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The recent places and the choices of Home"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> HomeFileContent {
        HomeFileContent { places: Vec::new(), home: HomeChoices { engine: EngineChoice::All, collapsed: Vec::new() } }
    }

    fn read(&self, object: &JsonObject) -> Result<HomeFileContent, Unreadable> {
        let list = |name: &str| object.get(name).and_then(Json::as_array).cloned().unwrap_or_default();
        let engine = match object.get("engine").and_then(Json::as_str) {
            Some("mongodb") => EngineChoice::Mongodb,
            Some("redis") => EngineChoice::Redis,
            _ => EngineChoice::All,
        };
        Ok(HomeFileContent {
            places: list("places").iter().filter_map(read_recent_place).take(RECENT_KEPT).collect(),
            home: HomeChoices {
                engine,
                collapsed: list("collapsed").iter().filter_map(Json::as_str).map(str::to_owned).collect(),
            },
        })
    }

    fn write(&self, value: &HomeFileContent) -> JsonObject {
        let mut object = JsonObject::new();
        object.insert("places".to_owned(), to_json(&value.places));
        object.insert("engine".to_owned(), to_json(&value.home.engine));
        object.insert("collapsed".to_owned(), Json::from(value.home.collapsed.clone()));
        object
    }
}

/// Takes the places of the connections no longer saved out of the list.
fn forget_removed(services: &Services) {
    let state = services.state.get();
    if !state.connections.loaded {
        return;
    }
    let is_saved = |connection: &ConnectionId| state.connections.saved.iter().any(|each| each.saved.id == *connection);
    let recent = with_saved_only(&state.palette.recent, is_saved);
    if recent.len() != state.palette.recent.len() {
        services.state.dispatch(AppEvent::Palette(PaletteEvent::RecentChanged { recent }));
    }
}

/// Opens the Home tab when the strip has no tab left (D7): at start with nothing restored, and after the last is gone.
pub fn open_home_when_none_left(services: &Services) {
    if let Some(shows) = tab_when_none_left()
        && services.state.get().tabs.tabs.is_empty()
    {
        open_tab(services, TabSeed { shows, section: None, memory: None, draft: None }, Opening::shown());
    }
}

fn file_of(state: &AppState) -> HomeFileContent {
    HomeFileContent { places: state.palette.recent.clone(), home: state.palette.home.clone() }
}

fn log_line(services: &Services, text: &str) {
    services.log("palette.recent", LogKind::Info, text);
}

/// Loads `home.json` into the state, writes it after each change, and keeps a tab in the strip.
pub fn start(services: &Arc<Services>) {
    let store = Arc::clone(&services.home);
    match store.load() {
        Ok(Found::Damaged { set_aside_as }) => log_line(
            services,
            &format!("The recent places could not be read and were set aside as {}.", set_aside_as.display()),
        ),
        Err(error) => log_line(services, &format!("The recent places could not be read: {error}")),
        Ok(_) => {}
    }
    let loaded = store.get();
    services.state.dispatch(AppEvent::Palette(PaletteEvent::Loaded { recent: loaded.places, home: loaded.home }));
    forget_removed(services);
    open_home_when_none_left(services);
    services.stores.add(Arc::clone(&store) as Arc<dyn Flushable>);
    let weak = Arc::downgrade(services);
    let home_asked = Arc::new(AtomicBool::new(false));
    services.state.listen(Arc::new(move |event, state| {
        let Some(services) = weak.upgrade() else { return };
        match event {
            AppEvent::Palette(PaletteEvent::GoToAsked { .. }) => {}
            AppEvent::Palette(_) => {
                services.home.set(file_of(state));
            }
            AppEvent::Connections(ConnectionsEvent::Loaded { .. } | ConnectionsEvent::Removed { .. }) => {
                // Out of the listener: it dispatches, and the state holder calls listeners after each event.
                spawn(async move { forget_removed(&services) });
            }
            // The last tab gone by any way (closed, its connection removed): Home comes back once the change is done.
            AppEvent::Tabs(_) if state.tabs.tabs.is_empty() && !home_asked.swap(true, Ordering::SeqCst) => {
                let asked = Arc::clone(&home_asked);
                spawn(async move {
                    asked.store(false, Ordering::SeqCst);
                    open_home_when_none_left(&services);
                });
            }
            _ => {}
        }
    }));
}

/// Keeps `home.json` in memory: what [`Services`] holds before [`start`] reads it.
#[must_use]
pub fn home_store(folder: &std::path::Path, on_failure: crate::stores::WriteFailed) -> Kept<HomeFile> {
    Kept::new(folder, HomeFile, on_failure)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod home_json {
        use super::*;

        #[test]
        fn keeps_the_places_it_can_read_and_the_choices_of_home() {
            let object = json!({
                "version": 1,
                "places": [
                    { "shows": { "kind": "collection", "connection": "c", "database": "shop", "collection": "orders" }, "at": 5 },
                    { "shows": { "kind": "app", "page": "settings" }, "at": 4 },
                    { "shows": { "kind": "nothing" }, "at": 3 }
                ],
                "engine": "redis",
                "collapsed": ["Work", 3]
            });
            let read = HomeFile.read(object.as_object().unwrap()).unwrap();
            assert_eq!(read.places.len(), 1);
            assert_eq!(read.home.engine, EngineChoice::Redis);
            assert_eq!(read.home.collapsed, vec!["Work".to_owned()]);
            let written = Json::Object(HomeFile.write(&read));
            assert_eq!(written["engine"], json!("redis"));
            assert_eq!(written["places"][0]["at"], json!(5));
        }
    }
}
