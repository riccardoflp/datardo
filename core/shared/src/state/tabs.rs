//! The part of the app's state about the tab strip (tab.md): the open tabs in the order of the strip, which one is
//! active, which groups are collapsed, and the tabs closed in this run for **Reopen closed tab**.
//!
//! The tabs are kept in the order the strip shows them: the tabs of the app first, then the tabs of each connection
//! together, the groups in the order in which they were first opened (`tab.groups`). Every change keeps that order,
//! so the groups are read from the list as it is. Ported from `src/shared/state/tabs.ts`.

use super::js::nullable;
use super::record::Record;
use super::watch::WatchMemory;
use crate::engine_request::EngineName;
use crate::ids::{ConnectionId, TabId};
use crate::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// What a tab shows (`tab.same-target`); the kinds of tabs of the product page, "What a tab is".
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TabShows {
    /// A page of the app.
    App {
        /// The page.
        page: String,
        /// For the form of a saved connection: the connection it edits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edits: Option<ConnectionId>,
        /// For the form of a new connection: its engine, which tells the two forms of new connections apart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        engine: Option<EngineName>,
        /// For the form of a new connection: the folder it was started on, which is not part of what the tab shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
    },
    /// A collection.
    Collection {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// Whether it is a view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<bool>,
    },
    /// A document.
    Document {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The `_id` as the table shows it: `ObjectId("65f1c0de9a7b4e00012f3a2c")`, `7`.
        id: String,
        /// The `_id` as canonical Extended JSON, which tells two `_id` apart by type and value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id_json: Option<String>,
        /// `n` of **New document n**, for the tab of a new document, which has no `_id` yet (`document.open`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_document: Option<u64>,
        /// The collection is a view: the tab is read-only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<bool>,
    },
    /// The keys of a database, or of a namespace.
    Keys {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: u32,
        /// The namespace, with its separator at the end (`orders:2026:`); absent for the keys of the database.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        namespace: Option<String>,
        /// The separator of namespaces.
        separator: String,
    },
    /// A key.
    Key {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: u32,
        /// The name of the key, as text (`value.format` writes the bytes of a name that is not text).
        key: String,
        /// The bytes of the name in hexadecimal; absent when the name is the text above.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key_hex: Option<String>,
        /// The separator of namespaces.
        separator: String,
    },
    /// A page of a connection.
    Page {
        /// The connection.
        connection: ConnectionId,
        /// Its title.
        title: String,
        /// The page.
        page: String,
        /// The database.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database: Option<String>,
        /// What the page is of, when more than a database: a bucket, or the two sides of a comparison in their order.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<Vec<String>>,
    },
    /// A playground.
    Playground {
        /// The connection.
        connection: ConnectionId,
        /// **Playground 1** for one never saved; the name of its file otherwise.
        title: String,
        /// The full path of its file; absent while it was never saved.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
    },
    /// The console of a Redis connection.
    Console {
        /// The connection.
        connection: ConnectionId,
    },
}

/// What a tab keeps of what was typed in it, saved with the tabs (`tab.restore`) and given back by `tab.reopen`.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabMemory {
    /// The text of the query bar of a collection tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The text of the pipeline of a collection tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<String>,
    /// The pattern of a keys tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// The type filter of a keys tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_filter: Option<String>,
    /// What a page of sections keeps of its controls, by name: **Auto**, the filters, the sorts (`server.show`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Record<String>>,
    /// The **Filter**, **Current document on update**, the types hidden and the search of a Watch changes page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<WatchMemory>,
}

/// The unsaved text of a document tab or a playground tab, kept aside so that a crash does not lose it (D33).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Draft {
    /// The text.
    pub text: String,
    /// The document as it was read, for a document tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
}

/// An open tab.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    /// Its identifier.
    pub id: TabId,
    /// What it shows.
    pub shows: TabShows,
    /// The section shown, for a page that has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// What it keeps of what was typed in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<TabMemory>,
    /// When it was last made active, in milliseconds since 1970; 0 when it never was in this run.
    #[serde(serialize_with = "serialize_js_number")]
    pub last_active: f64,
    /// Whether its page has loaded: a tab opened in the background or restored loads when first made active.
    pub loaded: bool,
    /// Whether it has unsaved changes (glossary, "unsaved changes").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaved: Option<bool>,
    /// Its unsaved text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
}

/// A tab closed in this run, for **Reopen closed tab** (`tab.reopen`) and for **Back** (`nav.back`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedTab {
    /// What it showed, as `tab.same-target` compares it.
    pub key: String,
    /// What it showed.
    pub shows: TabShows,
    /// The section it showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// What it kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<TabMemory>,
    /// Its place in its group when it was closed, from 0.
    pub place: i64,
    /// False once 20 tabs were closed after it: **Reopen closed tab** no longer offers it, **Back** still can.
    pub reopenable: bool,
}

/// The tab strip.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsState {
    /// Whether the tabs of the last run were restored, or the start went on without them.
    pub restored: bool,
    /// In the order of the strip.
    pub tabs: Vec<Tab>,
    /// The active tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<TabId>,
    /// The connections whose group is collapsed (`tab.collapse-group`).
    pub collapsed: Vec<ConnectionId>,
    /// The tabs closed in this run, the last closed first.
    pub closed: Vec<ClosedTab>,
    /// The number of the next tab opened, which makes its identifier.
    pub next_id: u64,
}

/// A tab as it is restored or opened: what it shows and what it keeps.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSeed {
    /// What it shows.
    pub shows: TabShows,
    /// The section it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// What it keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<TabMemory>,
    /// Its unsaved text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
}

/// How many closed tabs are kept: **Back** can open those it names.
pub const CLOSED_KEPT: usize = 100;

/// How many of the last closed tabs **Reopen closed tab** offers (Datardo's choice).
pub const REOPEN_LIMIT: usize = 20;

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TabsEvent {
    /// The tabs of the last run were restored.
    Restored {
        /// The tabs, in their order.
        tabs: Vec<TabSeed>,
        /// The index of the active tab in `tabs`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<i64>,
        /// The connections whose group is collapsed.
        collapsed: Vec<ConnectionId>,
        /// When, in milliseconds since 1970.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// A tab was opened.
    Opened {
        /// What it shows and keeps.
        seed: TabSeed,
        /// What it shows, as `tab.same-target` compares it: a closed tab of the same key is forgotten.
        key: String,
        /// Whether it opened in the background.
        background: bool,
        /// Its place in its group, for a tab reopened; at the end of its group otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<i64>,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// A tab was made active.
    Activated {
        /// The tab.
        tab: TabId,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// A tab was closed.
    Closed {
        /// The tab.
        tab: TabId,
        /// What it showed, kept for **Reopen closed tab**; absent when it is not to be reopened.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
    /// A tab was moved in its group.
    Moved {
        /// The tab.
        tab: TabId,
        /// Its place in its group.
        to: i64,
    },
    /// The group of a connection was collapsed or expanded.
    Collapsed {
        /// The connection.
        connection: ConnectionId,
        /// Whether it is collapsed.
        collapsed: bool,
    },
    /// What a tab keeps changed.
    Changed {
        /// The tab.
        tab: TabId,
        /// The section shown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
        /// What it keeps.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memory: Option<TabMemory>,
        /// Whether it has unsaved changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unsaved: Option<bool>,
        /// The draft; `Some(None)` (`null`) removes it.
        #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Option::is_none")]
        draft: Option<Option<Draft>>,
    },
    /// What a tab shows changed: a playground saved under a new name, or given another connection
    /// (playground.target).
    ShowsChanged {
        /// The tab.
        tab: TabId,
        /// What it shows now.
        shows: TabShows,
    },
    /// A connection was removed: its tabs close.
    ConnectionRemoved {
        /// The connection.
        connection: ConnectionId,
        /// When.
        #[serde(serialize_with = "serialize_js_number")]
        at: f64,
    },
}

/// No tab yet: the tabs of the last run are restored when Datardo starts (`tab.restore`).
#[must_use]
pub fn initial_tabs_state() -> TabsState {
    TabsState { restored: false, tabs: Vec::new(), active: None, collapsed: Vec::new(), closed: Vec::new(), next_id: 1 }
}

impl Default for TabsState {
    fn default() -> Self {
        initial_tabs_state()
    }
}

/// The connection a tab belongs to, or none for a tab of the app.
#[must_use]
pub fn connection_of_shows(shows: &TabShows) -> Option<&ConnectionId> {
    match shows {
        TabShows::App { .. } => None,
        TabShows::Collection { connection, .. }
        | TabShows::Document { connection, .. }
        | TabShows::Keys { connection, .. }
        | TabShows::Key { connection, .. }
        | TabShows::Page { connection, .. }
        | TabShows::Playground { connection, .. }
        | TabShows::Console { connection } => Some(connection),
    }
}

/// The connection of a tab.
#[must_use]
pub fn tab_connection_of(tab: &Tab) -> Option<&ConnectionId> {
    connection_of_shows(&tab.shows)
}

/// The active tab, when there is one.
#[must_use]
pub fn active_tab_of(state: &TabsState) -> Option<&Tab> {
    let active = state.active.as_ref()?;
    state.tabs.iter().find(|tab| &tab.id == active)
}

/// The tabs of one group, in their order: a connection's, or the app's for none.
#[must_use]
pub fn tabs_of_group<'a>(tabs: &'a [Tab], connection: Option<&ConnectionId>) -> Vec<&'a Tab> {
    tabs.iter().filter(|tab| tab_connection_of(tab) == connection).collect()
}

/// The tabs with a tab added to its group: at its place, or at the end of the group; a new group goes at the end.
#[must_use]
pub fn with_tab_added(mut tabs: Vec<Tab>, tab: Tab, place: Option<i64>) -> Vec<Tab> {
    let at = {
        let connection = tab_connection_of(&tab);
        let indexes: Vec<usize> = tabs
            .iter()
            .enumerate()
            .filter(|(_, each)| tab_connection_of(each) == connection)
            .map(|(index, _)| index)
            .collect();
        match (indexes.first(), indexes.last()) {
            (Some(&first), Some(&last)) => match place {
                None => last + 1,
                Some(place) => {
                    let count = i64::try_from(indexes.len()).unwrap_or(i64::MAX);
                    first + usize::try_from(place.min(count).max(0)).unwrap_or(0)
                }
            },
            _ => {
                if connection.is_none() {
                    0
                } else {
                    tabs.len()
                }
            }
        }
    };
    tabs.insert(at.min(tabs.len()), tab);
    tabs
}

/// The identifier of the tab of a number: `tab-3`.
fn tab_id_of(number: i64) -> TabId {
    TabId(format!("tab-{number}"))
}

fn make_tab(seed: &TabSeed, id: u64, last_active: f64, loaded: bool) -> Tab {
    Tab {
        id: tab_id_of(i64::try_from(id).unwrap_or(i64::MAX)),
        shows: seed.shows.clone(),
        section: seed.section.clone(),
        memory: seed.memory.clone(),
        last_active,
        loaded,
        unsaved: seed.draft.as_ref().map(|_| true),
        draft: seed.draft.clone(),
    }
}

/// A time later than every tab's, so that the tab made active last is always the latest.
fn later_than_all(tabs: &[Tab], at: f64) -> f64 {
    tabs.iter().map(|tab| tab.last_active + 1.0).fold(at, f64::max)
}

/// The state with a tab made active: its page loads and its group is expanded.
fn activated(state: TabsState, id: &TabId, at: f64) -> TabsState {
    let Some(tab) = state.tabs.iter().find(|each| &each.id == id) else {
        return state;
    };
    let time = later_than_all(&state.tabs, at);
    let connection = tab_connection_of(tab).cloned();
    let collapsed = state.collapsed.into_iter().filter(|each| Some(each) != connection.as_ref()).collect();
    let tabs = state
        .tabs
        .into_iter()
        .map(|each| if &each.id == id { Tab { last_active: time, loaded: true, ..each } } else { each })
        .collect();
    TabsState { active: Some(id.clone()), tabs, collapsed, ..state }
}

/// The tab that becomes active when the active one goes: the one active last, or its neighbor when none was.
#[must_use]
pub fn next_active(before: &[Tab], left: &[Tab], gone: &TabId) -> Option<TabId> {
    // The first of those active last, as a stable sort puts it first.
    let latest = left.iter().fold(None, |best: Option<&Tab>, tab| match best {
        Some(best) if best.last_active >= tab.last_active => Some(best),
        _ => Some(tab),
    });
    if let Some(latest) = latest
        && latest.last_active > 0.0
    {
        return Some(latest.id.clone());
    }
    let last = left.len().checked_sub(1)?;
    let index = before.iter().position(|tab| &tab.id == gone);
    // `left[Math.min(index, left.length - 1)] ?? left[0]`, an index of -1 when the tab is not there.
    let at = index.map_or(0, |index| index.min(last));
    left.get(at).map(|tab| tab.id.clone())
}

/// The state without some tabs; when the active one is among them, the next one is made active.
fn without_tabs(state: TabsState, gone: impl Fn(&Tab) -> bool, at: f64) -> TabsState {
    let removed = state
        .active
        .as_ref()
        .and_then(|active| state.tabs.iter().find(|tab| &tab.id == active && gone(tab)))
        .map(|tab| tab.id.clone());
    let left: Vec<Tab> = state.tabs.iter().filter(|tab| !gone(tab)).cloned().collect();
    let Some(removed) = removed else {
        return TabsState { tabs: left, ..state };
    };
    let next = next_active(&state.tabs, &left, &removed);
    let kept = TabsState { tabs: left, ..state };
    match next {
        None => TabsState { active: None, ..kept },
        Some(next) => activated(kept, &next, at),
    }
}

fn closed(state: TabsState, id: &TabId, key: Option<&String>, at: f64) -> TabsState {
    let Some(tab) = state.tabs.iter().find(|each| &each.id == id).cloned() else {
        return state;
    };
    let place = tabs_of_group(&state.tabs, tab_connection_of(&tab))
        .iter()
        .position(|each| each.id == tab.id)
        .and_then(|place| i64::try_from(place).ok())
        .unwrap_or(-1);
    let after = without_tabs(state, |each| &each.id == id, at);
    let Some(key) = key else {
        return after;
    };
    let entry = ClosedTab {
        key: key.clone(),
        shows: tab.shows,
        section: tab.section,
        memory: tab.memory,
        place,
        reopenable: true,
    };
    let closed = std::iter::once(entry)
        .chain(after.closed.into_iter().filter(|each| &each.key != key))
        .take(CLOSED_KEPT)
        .enumerate()
        .map(|(index, each)| if index < REOPEN_LIMIT { each } else { ClosedTab { reopenable: false, ..each } })
        .collect();
    TabsState { closed, ..after }
}

fn opened(state: TabsState, seed: &TabSeed, key: &str, background: bool, place: Option<i64>, at: f64) -> TabsState {
    let tab = make_tab(seed, state.next_id, 0.0, !background);
    let id = tab.id.clone();
    let added = TabsState {
        tabs: with_tab_added(state.tabs, tab, place),
        next_id: state.next_id + 1,
        closed: state.closed.into_iter().filter(|each| each.key != key).collect(),
        ..state
    };
    if background { added } else { activated(added, &id, at) }
}

fn restored(
    state: TabsState,
    seeds: &[TabSeed],
    active: Option<i64>,
    collapsed: &[ConnectionId],
    at: f64,
) -> TabsState {
    let next_id = i64::try_from(state.next_id).unwrap_or(i64::MAX);
    let tabs = seeds.iter().enumerate().fold(Vec::new(), |list, (index, seed)| {
        let number = state.next_id + index as u64;
        with_tab_added(list, make_tab(seed, number, 0.0, false), None)
    });
    let chosen = active.map(|active| tab_id_of(next_id + active));
    let first =
        tabs.iter().find(|tab| Some(&tab.id) == chosen.as_ref()).or_else(|| tabs.first()).map(|tab| tab.id.clone());
    let next = TabsState {
        restored: true,
        tabs,
        collapsed: collapsed.to_vec(),
        next_id: state.next_id + seeds.len() as u64,
        active: None,
        ..state
    };
    match first {
        None => next,
        Some(first) => activated(next, &first, at),
    }
}

fn moved(state: TabsState, id: &TabId, to: i64) -> TabsState {
    let Some(tab) = state.tabs.iter().find(|each| &each.id == id).cloned() else {
        return state;
    };
    let without = state.tabs.into_iter().filter(|each| &each.id != id).collect();
    TabsState { tabs: with_tab_added(without, tab, Some(to)), ..state }
}

fn changed(
    state: TabsState,
    id: &TabId,
    section: Option<&String>,
    memory: Option<&TabMemory>,
    unsaved: Option<bool>,
    draft: Option<&Option<Draft>>,
) -> TabsState {
    let change = |tab: Tab| -> Tab {
        let mut tab = tab;
        if let Some(section) = section {
            tab.section = Some(section.clone());
        }
        if let Some(memory) = memory {
            tab.memory = Some(memory.clone());
        }
        if let Some(unsaved) = unsaved {
            tab.unsaved = Some(unsaved);
        }
        match draft {
            Some(None) => tab.draft = None,
            Some(Some(draft)) => tab.draft = Some(draft.clone()),
            None => {}
        }
        tab
    };
    let tabs = state.tabs.into_iter().map(|tab| if &tab.id == id { change(tab) } else { tab }).collect();
    TabsState { tabs, ..state }
}

/// A tab that shows something else: in the group of its connection, at the end of it when the connection changed.
fn shows_changed(state: TabsState, id: &TabId, shows: &TabShows) -> TabsState {
    let Some(tab) = state.tabs.iter().find(|each| &each.id == id) else {
        return state;
    };
    let same_group = connection_of_shows(shows) == tab_connection_of(tab);
    let changed_tab = Tab { shows: shows.clone(), ..tab.clone() };
    if same_group {
        let tabs = state.tabs.into_iter().map(|each| if &each.id == id { changed_tab.clone() } else { each }).collect();
        return TabsState { tabs, ..state };
    }
    let without = state.tabs.into_iter().filter(|each| &each.id != id).collect();
    TabsState { tabs: with_tab_added(without, changed_tab, None), ..state }
}

fn connection_removed(state: TabsState, connection: &ConnectionId, at: f64) -> TabsState {
    let after = without_tabs(state, |tab| tab_connection_of(tab) == Some(connection), at);
    TabsState {
        closed: after.closed.into_iter().filter(|each| connection_of_shows(&each.shows) != Some(connection)).collect(),
        collapsed: after.collapsed.into_iter().filter(|each| each != connection).collect(),
        ..after
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_tabs(state: TabsState, event: &TabsEvent) -> TabsState {
    match event {
        TabsEvent::Restored { tabs, active, collapsed, at } => restored(state, tabs, *active, collapsed, *at),
        TabsEvent::Opened { seed, key, background, place, at } => opened(state, seed, key, *background, *place, *at),
        TabsEvent::Activated { tab, at } => activated(state, tab, *at),
        TabsEvent::Closed { tab, key, at } => closed(state, tab, key.as_ref(), *at),
        TabsEvent::Moved { tab, to } => moved(state, tab, *to),
        TabsEvent::Collapsed { connection, collapsed } => {
            let mut others: Vec<ConnectionId> = state.collapsed.into_iter().filter(|each| each != connection).collect();
            if *collapsed {
                others.push(connection.clone());
            }
            TabsState { collapsed: others, ..state }
        }
        TabsEvent::Changed { tab, section, memory, unsaved, draft } => {
            changed(state, tab, section.as_ref(), memory.as_ref(), *unsaved, draft.as_ref())
        }
        TabsEvent::ShowsChanged { tab, shows } => shows_changed(state, tab, shows),
        TabsEvent::ConnectionRemoved { connection, at } => connection_removed(state, connection, *at),
    }
}
