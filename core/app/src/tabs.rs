//! The tab area in the core: opening, activating and closing tabs through the one reducer, with the window following
//! the active tab (its connection becomes current, its place is visited for **Back**); and `session.json` at version 1
//! (data.md), read at start to restore the tabs (`tab.restore`), written 1 second after the last change of the tabs
//! and at quit. The tabs of a connection that is no longer saved are closed and forgotten (`tab.connection-gone`).
//! Ported from `src/main/tabs.ts` and the helpers of `src/main/actions/tab.ts`; a tab of a connection made active
//! becomes a recent place of Go to (`palette.remember-place`).

use crate::areas::tell_how_found;
use crate::services::Services;
use crate::stores::{Flushable, Kept, lock};
use datardo_features::nav::back::{visit, without_unreachable};
use datardo_features::nav::types::nav_connections;
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_features::tab::connection_gone::is_of_connection;
use datardo_features::tab::restore::{Session, restored_session, session_of};
use datardo_features::tab::same_target::target_key;
use datardo_features::tab::strip::path_of;
use datardo_features::tab::types::is_saved;
use datardo_runner::ports::StateHolder;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::nav::NavPlace;
use datardo_shared::state::nav::{NavChange, NavEvent, NavHistory};
use datardo_shared::state::settings::SettingsEvent;
use datardo_shared::state::tabs::{
    Draft, Tab, TabMemory, TabSeed, TabShows, TabsEvent, active_tab_of, connection_of_shows, tab_connection_of,
};
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::{StoredFile, Unreadable};
use std::io;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// How long after the last change the open tabs are saved (`tab.restore`, Datardo's choice).
pub const SAVE_DELAY: Duration = Duration::from_millis(1000);

/// What `session.json` holds: the saved tabs, and the fields of the file this version does not know.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SessionContent {
    /// The saved tabs.
    pub session: Session,
    /// The other fields.
    pub rest: JsonObject,
}

fn read_draft(value: Option<&Json>) -> Option<Draft> {
    let object = value?.as_object()?;
    let text = object.get("text")?.as_str()?.to_owned();
    Some(Draft { text, original: object.get("original").and_then(Json::as_str).map(str::to_owned) })
}

/// What a tab shows, from JSON; `None` when it is not something a tab shows.
#[must_use]
pub fn read_tab_shows(value: Option<&Json>) -> Option<TabShows> {
    value.and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// What a tab keeps, from JSON; `None` when it is not an object.
#[must_use]
pub fn read_memory(value: Option<&Json>) -> Option<TabMemory> {
    value.filter(|value| value.is_object()).and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// The draft given with a request (`{ text, original? }`).
#[must_use]
pub fn draft_of(value: Option<&Json>) -> Option<Draft> {
    read_draft(value)
}

/// A saved tab, or `None` when it is not one (it is then left out, and the others are kept).
#[must_use]
pub fn read_seed(value: &Json) -> Option<TabSeed> {
    let object = value.as_object()?;
    Some(TabSeed {
        shows: read_tab_shows(object.get("shows"))?,
        section: object.get("section").and_then(Json::as_str).map(str::to_owned),
        memory: read_memory(object.get("memory")),
        draft: read_draft(object.get("draft")),
    })
}

const KNOWN_FIELDS: [&str; 4] = ["version", "tabs", "active", "collapsed"];

/// The kind of `session.json`: `{ "version": 1, "tabs": [{ shows, section?, memory?, draft? }], "active"?,
/// "collapsed" }`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SessionFile;

impl StoredFile for SessionFile {
    type Value = SessionContent;

    fn path(&self) -> String {
        "session.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The open tabs"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> SessionContent {
        SessionContent::default()
    }

    fn read(&self, object: &JsonObject) -> Result<SessionContent, Unreadable> {
        let tabs =
            object.get("tabs").and_then(Json::as_array).ok_or_else(|| Unreadable::new("session.json has no tabs."))?;
        let mut seeds = Vec::new();
        let mut active = None;
        for (index, value) in tabs.iter().enumerate() {
            if let Some(seed) = read_seed(value) {
                if object.get("active").and_then(Json::as_f64) == Some(index as f64) {
                    active = i64::try_from(seeds.len()).ok();
                }
                seeds.push(seed);
            }
        }
        let collapsed = object
            .get("collapsed")
            .and_then(Json::as_array)
            .map(|all| all.iter().filter_map(Json::as_str).map(ConnectionId::from).collect())
            .unwrap_or_default();
        let rest = object
            .iter()
            .filter(|(name, _)| !KNOWN_FIELDS.contains(&name.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(SessionContent { session: Session { tabs: seeds, active, collapsed }, rest })
    }

    fn write(&self, value: &SessionContent) -> JsonObject {
        let mut object = value.rest.clone();
        object.insert(
            "tabs".to_owned(),
            serde_json::to_value(&value.session.tabs).unwrap_or_else(|_| Json::Array(Vec::new())),
        );
        if let Some(active) = value.session.active {
            object.insert("active".to_owned(), Json::from(active));
        }
        object.insert(
            "collapsed".to_owned(),
            Json::Array(value.session.collapsed.iter().map(|each| Json::from(each.as_str())).collect()),
        );
        object
    }
}

/// `session.json`, written [`SAVE_DELAY`] after the last change of the tabs, and at quit.
pub struct SessionKeeper {
    store: Kept<SessionFile>,
    state: Weak<Services>,
    due: Mutex<Option<Instant>>,
}

impl SessionKeeper {
    /// Opens nothing yet: [`SessionKeeper::load`] reads the file.
    pub fn new(store: Kept<SessionFile>, services: Weak<Services>) -> Self {
        Self { store, state: services, due: Mutex::new(None) }
    }

    /// Reads the file.
    ///
    /// # Errors
    /// When the data folder cannot be read.
    pub fn load(&self) -> io::Result<datardo_storage::Found> {
        self.store.load()
    }

    /// The saved tabs.
    #[must_use]
    pub fn session(&self) -> Session {
        self.store.read(|content| content.session.clone())
    }

    /// Saves the tabs a moment from now, once they stop changing.
    pub fn save_soon(&self) {
        *lock(&self.due) = Some(Instant::now() + SAVE_DELAY);
    }

    fn keep_tabs(&self) {
        let Some(services) = self.state.upgrade() else { return };
        let state = services.state.get();
        let session = session_of(&state.tabs, is_restore_on(&state));
        self.store.change(|content| SessionContent { session, rest: content.rest.clone() });
    }

    /// Saves the open tabs now and writes the file (`tab.restore`, at quit).
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn save_now(&self) -> io::Result<()> {
        *lock(&self.due) = None;
        self.keep_tabs();
        self.store.flush()
    }
}

impl Flushable for SessionKeeper {
    fn write_if_due(&self, now: Instant) -> io::Result<()> {
        let due = { lock(&self.due).is_some_and(|due| due <= now) };
        if due {
            *lock(&self.due) = None;
            self.keep_tabs();
        }
        Flushable::write_if_due(&self.store, now)
    }

    fn flush(&self) -> io::Result<()> {
        self.save_now()
    }

    fn failed(&self, error: &io::Error) {
        Flushable::failed(&self.store, error);
    }
}

fn is_restore_on(state: &AppState) -> bool {
    matches!(setting(&state.settings, "datardo.tab.restore"), Ok(SettingValue::Boolean(true)))
}

/// Whether a change of the active tab adds a place for **Back**: not when Back and Forward themselves move.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Visiting {
    /// It adds one.
    Visit,
    /// It does not.
    WithoutVisit,
}

/// How a tab is opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opening {
    /// In the background.
    pub background: bool,
    /// Its place in its group, for a tab reopened.
    pub place: Option<i64>,
    /// Whether it adds a place for **Back**.
    pub visiting: Visiting,
}

impl Opening {
    /// Shown at once, visited, at the end of its group.
    #[must_use]
    pub const fn shown() -> Self {
        Self { background: false, place: None, visiting: Visiting::Visit }
    }
}

fn dispatch_tabs(services: &Services, event: TabsEvent) {
    services.state.dispatch(AppEvent::Tabs(event));
}

fn dispatch_nav(services: &Services, nav: NavChange) {
    services.state.dispatch(AppEvent::Nav(NavEvent::Changed { nav }));
}

/// Makes the window follow the active tab when it changed: its connection becomes current (a tab of the app leaves the
/// current connection as it is), its place is visited, and a tab of a connection becomes a recent place
/// (`palette.remember-place`).
pub fn follow_active(services: &Services, before: Option<&TabId>, visiting: Visiting) {
    let state = services.state.get();
    let Some(active) = active_tab_of(&state.tabs) else { return };
    if Some(&active.id) == before {
        return;
    }
    let history = (visiting == Visiting::Visit).then(|| visit(&state.nav.history, place_of(&state, active)));
    dispatch_nav(services, NavChange { history, current: tab_connection_of(active).cloned(), ..NavChange::default() });
    crate::actions::palette::remember_place(services, active);
}

/// Opens a tab, or makes the tab that shows the same thing active and gives it what came with the request.
pub fn open_tab(services: &Services, seed: TabSeed, opening: Opening) {
    let state = services.state.get();
    let before = state.tabs.active.clone();
    let platform = state.app.platform;
    let key = target_key(&seed.shows, platform);
    let open = state.tabs.tabs.iter().find(|tab| target_key(&tab.shows, platform) == key);
    let at = services.now();
    match open {
        None => dispatch_tabs(
            services,
            TabsEvent::Opened { seed, key, background: opening.background, place: opening.place, at },
        ),
        Some(open) => {
            if seed.section.is_some() || seed.memory.is_some() {
                dispatch_tabs(
                    services,
                    TabsEvent::Changed {
                        tab: open.id.clone(),
                        section: seed.section,
                        memory: seed.memory,
                        unsaved: None,
                        draft: None,
                    },
                );
            }
            if !opening.background {
                dispatch_tabs(services, TabsEvent::Activated { tab: open.id.clone(), at });
            }
        }
    }
    follow_active(services, before.as_ref(), opening.visiting);
}

/// Makes a tab active.
pub fn activate_tab(services: &Services, id: TabId, visiting: Visiting) {
    let before = services.state.get().tabs.active.clone();
    dispatch_tabs(services, TabsEvent::Activated { tab: id, at: services.now() });
    follow_active(services, before.as_ref(), visiting);
}

/// Whether a closed tab is remembered for **Reopen closed tab**.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Remembered {
    /// It is, unless it is a playground never saved.
    Remember,
    /// It is not.
    Forget,
}

/// Closes a tab.
pub fn close_tab(services: &Services, tab: &Tab, remembered: Remembered) {
    let state = services.state.get();
    let before = state.tabs.active.clone();
    let never_saved = matches!(&tab.shows, TabShows::Playground { file: None, .. });
    let key = (remembered == Remembered::Remember && !never_saved).then(|| target_key(&tab.shows, state.app.platform));
    dispatch_tabs(services, TabsEvent::Closed { tab: tab.id.clone(), key, at: services.now() });
    follow_active(services, before.as_ref(), Visiting::Visit);
}

/// Opens the saved tabs, as `tab.restore` says, with the active one as the first place of **Back**.
pub fn open_saved_tabs(services: &Services) {
    let state = services.state.get();
    let saved = services.session.session();
    let is_saved = |connection: &ConnectionId| state.connections.saved.iter().any(|each| each.saved.id == *connection);
    let restored = restored_session(
        &saved,
        is_restore_on(&state),
        if state.connections.loaded { Some(&is_saved as &dyn Fn(&ConnectionId) -> bool) } else { None },
    );
    dispatch_tabs(
        services,
        TabsEvent::Restored {
            tabs: restored.tabs,
            active: restored.active,
            collapsed: restored.collapsed,
            at: services.now(),
        },
    );
    let now = services.state.get();
    if let Some(active) = now.tabs.tabs.iter().find(|tab| Some(&tab.id) == now.tabs.active.as_ref()) {
        let place = place_of(&now, active);
        let current = place.connection.clone();
        dispatch_nav(
            services,
            NavChange { history: Some(NavHistory { places: vec![place], index: 0 }), current, ..NavChange::default() },
        );
    }
}

/// The place of a tab, for **Back** and **Forward** (`placeOf`).
#[must_use]
pub fn place_of(state: &AppState, tab: &Tab) -> NavPlace {
    NavPlace {
        shows: target_key(&tab.shows, state.app.platform),
        path: path_of(state, &tab.shows),
        page: match &tab.shows {
            TabShows::App { page, .. } => Some(page.clone()),
            _ => None,
        },
        connection: connection_of_shows(&tab.shows).cloned(),
        section: tab.section.clone(),
    }
}

/// Closes the tabs of the connections that are not saved, forgets them, and takes their places out of **Back**.
fn forget_removed(services: &Services) {
    let state = services.state.get();
    if !state.connections.loaded {
        return;
    }
    let mut gone: Vec<ConnectionId> = Vec::new();
    for tab in &state.tabs.tabs {
        if let Some(connection) = tab_connection_of(tab)
            && !is_saved(&state, connection)
            && !gone.contains(connection)
        {
            gone.push(connection.clone());
        }
    }
    for connection in gone {
        let now = services.state.get();
        for tab in now.tabs.tabs.iter().filter(|tab| is_of_connection(tab, &connection)) {
            dispatch_tabs(services, TabsEvent::Closed { tab: tab.id.clone(), key: None, at: services.now() });
        }
        dispatch_tabs(services, TabsEvent::ConnectionRemoved { connection, at: services.now() });
    }
    let history = without_unreachable(&state.nav.history, &nav_connections(&state.connections));
    dispatch_nav(services, NavChange { history: Some(history), ..NavChange::default() });
}

/// Restores the tabs, then saves them after each change and at quit.
pub fn load(services: &Arc<Services>) {
    let found = services.session.load();
    tell_how_found(services, found, "the open tabs", "tab.restore");
    services.stores.add(Arc::clone(&services.session) as Arc<dyn Flushable>);
    open_saved_tabs(services);
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _state| {
        let Some(services) = weak.upgrade() else { return };
        match event {
            AppEvent::Tabs(_) | AppEvent::Settings(SettingsEvent::Changed { .. }) => services.session.save_soon(),
            AppEvent::Connections(ConnectionsEvent::Loaded { .. } | ConnectionsEvent::Removed { .. }) => {
                // Out of the listener: it dispatches, and the state holder calls listeners after each event.
                let later = Arc::clone(&services);
                tokio::spawn(async move { forget_removed(&later) });
            }
            _ => {}
        }
    }));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod the_session_file {
        use super::*;

        #[test]
        fn keeps_the_tabs_it_can_read_and_the_fields_it_does_not_know() {
            let object = json!({
                "version": 1,
                "tabs": [
                    { "shows": { "kind": "app", "page": "settings" } },
                    { "shows": { "kind": "nothing" } },
                    { "shows": { "kind": "app", "page": "log" }, "section": "all" }
                ],
                "active": 2,
                "collapsed": ["c-1"],
                "later": true
            });
            let read = SessionFile.read(object.as_object().unwrap()).unwrap();
            assert_eq!(read.session.tabs.len(), 2);
            assert_eq!(read.session.active, Some(1));
            assert_eq!(read.rest.get("later"), Some(&json!(true)));
            let written = Json::Object(SessionFile.write(&read));
            assert_eq!(written["active"], json!(1));
            assert_eq!(written["collapsed"], json!(["c-1"]));
            assert_eq!(written["tabs"][1], json!({ "shows": { "kind": "app", "page": "log" }, "section": "all" }));
        }

        #[test]
        fn refuses_a_file_without_tabs() {
            assert!(SessionFile.read(json!({ "version": 1 }).as_object().unwrap()).is_err());
        }
    }
}
