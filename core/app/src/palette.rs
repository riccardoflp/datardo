//! Ported from `src/main/palette.ts`
//!
//! Go to and Home in the core: `home.json` (data.md), which keeps the recent places (`palette.recent`) and what Home
//! remembers (the engine of its filter, the folders collapsed), loaded at start and written after each change. The
//! places of a connection that is removed go with it (`tab.connection-gone`). Home is the tab shown when no tab is
//! restored at start and when the last tab is gone (`home.show`, D7).
//!
//! Until `datardo_features` has `palette.recent` (`src/features/palette/recent.ts`, which waits for the tab features
//! of its round), its list rules are here as they are there: [`read_recent_place`], [`with_place`],
//! [`without_places`] and [`with_saved_only`], with the key of `tab.same-target` of [`crate::tab_rules`].

use crate::services::{Services, spawn};
use crate::stores::{Flushable, Kept};
use crate::tab_rules::target_key;
use crate::tabs::{Opening, open_tab};
use datardo_features::tab::types::{read_tab_shows, tab_when_none_left};
use datardo_runner::ports::StateHolder;
use datardo_shared::feature::Platform;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::palette::{EngineChoice, HomeChoices, PaletteEvent, RecentPlace};
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::tabs::{TabSeed, TabShows, connection_of_shows};
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::{Found, StoredFile, Unreadable};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many recent places are kept, across starts (Datardo's choice).
pub const RECENT_KEPT: usize = 50;

/// Whether what a tab shows can be a recent place: never a tab of the app, nor a playground never saved.
#[must_use]
pub fn is_recent_place(shows: &TabShows) -> bool {
    !matches!(shows, TabShows::App { .. } | TabShows::Playground { file: None, .. })
}

/// The list with a place at its front, once, and no more than [`RECENT_KEPT`]; `None` when it does not change.
#[must_use]
pub fn with_place(recent: &[RecentPlace], place: RecentPlace, platform: Platform) -> Option<Vec<RecentPlace>> {
    if !is_recent_place(&place.shows) {
        return None;
    }
    let key = target_key(&place.shows, platform);
    let others = recent.iter().filter(|each| target_key(&each.shows, platform) != key).cloned();
    Some(std::iter::once(place).chain(others).take(RECENT_KEPT).collect())
}

/// The list without the places of some keys (`home.forget-recent`).
#[must_use]
pub fn without_places(recent: &[RecentPlace], keys: &[String], platform: Platform) -> Vec<RecentPlace> {
    recent.iter().filter(|each| !keys.contains(&target_key(&each.shows, platform))).cloned().collect()
}

/// The list without the places of the connections that are not saved (`tab.connection-gone`).
#[must_use]
pub fn with_saved_only(recent: &[RecentPlace], is_saved: impl Fn(&ConnectionId) -> bool) -> Vec<RecentPlace> {
    recent.iter().filter(|each| connection_of_shows(&each.shows).is_some_and(&is_saved)).cloned().collect()
}

/// A stored place, or `None` when it is not one (it is then left out, and the others are kept).
#[must_use]
pub fn read_recent_place(value: &Json) -> Option<RecentPlace> {
    let object = value.as_object()?;
    let shows = read_tab_shows(object.get("shows")?)?;
    let at = object.get("at").and_then(Json::as_f64).filter(|at| at.is_finite())?;
    if !is_recent_place(&shows) {
        return None;
    }
    Some(RecentPlace { shows, section: object.get("section").and_then(Json::as_str).map(str::to_owned), at })
}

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

    fn place(collection: &str, at: f64) -> RecentPlace {
        read_recent_place(&json!({
            "shows": { "kind": "collection", "connection": "c", "database": "shop", "collection": collection },
            "at": at
        }))
        .unwrap()
    }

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

    mod palette_recent {
        use super::*;

        #[test]
        fn puts_a_place_at_the_front_once() {
            let recent = vec![place("orders", 1.0), place("users", 2.0)];
            let after = with_place(&recent, place("users", 3.0), Platform::Linux).unwrap();
            assert_eq!(after.len(), 2);
            assert_eq!(after[0].at, 3.0);
            let app = RecentPlace {
                shows: TabShows::App { page: "home".to_owned(), edits: None, engine: None, folder: None },
                section: None,
                at: 1.0,
            };
            assert!(with_place(&recent, app, Platform::Linux).is_none());
        }

        #[test]
        fn forgets_the_places_of_some_keys_and_of_connections_not_saved() {
            let recent = vec![place("orders", 1.0), place("users", 2.0)];
            let key = target_key(&recent[0].shows, Platform::Linux);
            assert_eq!(without_places(&recent, &[key], Platform::Linux).len(), 1);
            assert!(with_saved_only(&recent, |_| false).is_empty());
        }
    }
}
