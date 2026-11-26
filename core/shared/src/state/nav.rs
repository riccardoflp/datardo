//! The part of the app's state about getting around (the cards of nav.md): which islands the user hid and how wide
//! they are, the connection made current last, the page the main island shows until tabs exist, the places visited
//! for Back and Forward, the pins of each connection and the latency of the current connection. Ported from
//! `src/shared/state/nav.ts`.

use super::js::present_json;
use crate::js::serialize_opt_js_number;
use super::record::Record;
use crate::ids::ConnectionId;
use crate::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// The widths the user gave the explorer and the inspector island, in px (`nav.resize`).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct IslandWidths {
    /// The explorer's.
    #[serde(serialize_with = "serialize_js_number")]
    pub explorer: f64,
    /// The inspector island's.
    #[serde(serialize_with = "serialize_js_number")]
    pub inspector: f64,
}

/// The widths before the user changes them: 280 and 360 px (`nav.resize`, Datardo's choice).
pub const DEFAULT_ISLAND_WIDTHS: IslandWidths = IslandWidths { explorer: 280.0, inspector: 360.0 };

/// The width of the query pane before the user changes it, in px (`query.position`, Mongoster's).
pub const DEFAULT_QUERY_PANE_WIDTH: f64 = 380.0;

/// A place visited (`nav.back`): what a tab shows and which of its sections, not the tab itself. Until tabs exist
/// (M4) the places are the pages of the app shown in the main island.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct NavPlace {
    /// What the tab shows, as `tab.same-target` compares it: `page:settings`.
    pub shows: String,
    /// The path of the place, as the plan's step writes it: `Settings`, `Local / shop / orders`.
    pub path: String,
    /// The page of the app the place shows, for a place of the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// The connection the place belongs to, when it belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// The section shown, for a tab that has several (`Documents`, `Indexes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// The places visited in this run, and which one is shown (`nav.back`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct NavHistory {
    /// The places, oldest first.
    pub places: Vec<NavPlace>,
    /// The one shown.
    pub index: i64,
}

/// Where a pinned saved query is kept: for me, or in the queries folder.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SavedQueryPlace {
    Me,
    Folder,
}

/// Something of a connection the user pinned (`nav.pin`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Pin {
    /// A collection.
    Collection {
        /// Its database.
        database: String,
        /// Its name.
        collection: String,
        /// Whether it is a view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<bool>,
    },
    /// A namespace of keys.
    Namespace {
        /// Its database.
        database: u32,
        /// The namespace.
        namespace: String,
    },
    /// A key: its name as the hexadecimal of its bytes, so that a name that is not text survives.
    Key {
        /// Its database.
        database: u32,
        /// The bytes of its name in hexadecimal.
        key_hex: String,
    },
    /// A page of the connection.
    Page {
        /// The page.
        page: String,
        /// Its title.
        title: String,
        /// Its database.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database: Option<String>,
    },
    /// A saved query (`saved-query.connection-list`): for one for me, its name and the query itself; for one in the
    /// folder, the path of its file inside the queries folder, so that the pin follows the file and goes with it.
    SavedQuery {
        /// Its database.
        database: String,
        /// Its collection.
        collection: String,
        /// Its name.
        name: String,
        /// Where it is kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<SavedQueryPlace>,
        /// The path of its file, for one in the folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        /// The query, for one for me.
        #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
        query: Option<Json>,
    },
}

/// The last latency read for a connection (`nav.ping`): in milliseconds, or no answer.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Latency {
    /// The connection.
    pub connection: ConnectionId,
    /// The round trip, in milliseconds; none when no answer came.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub milliseconds: Option<f64>,
}

/// The two views of the inspector island (`nav.inspector`): the thing selected, or the formatting rules.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum InspectorView {
    Selection,
    Formatting,
}

/// What the nav area keeps.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavState {
    /// The connection made current last (`nav.current-connection`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<ConnectionId>,
    /// Whether the user hid the explorer (`nav.toggle-explorer`), not whether a narrow window hides it.
    pub explorer_hidden: bool,
    /// Whether the user hid the inspector island (`nav.toggle-inspector`).
    pub inspector_hidden: bool,
    /// The view of the inspector island the user chose last, one for every tab (`nav.toggle-inspector`).
    pub inspector_view: InspectorView,
    /// The widths of the islands.
    pub widths: IslandWidths,
    /// The width the user gave the query pane at the right of the table, in px (`query.position`).
    #[serde(serialize_with = "serialize_js_number")]
    pub query_pane_width: f64,
    /// The page of the app the main island shows, until the tabs of M4 take its place: `home`, `settings`, `log`.
    pub page: String,
    /// The places visited.
    pub history: NavHistory,
    /// The pins of each connection, in the user's order, by connection id.
    pub pins: Record<Vec<Pin>>,
    /// The last latency read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency: Option<Latency>,
}

/// What a `changed` event sets: the fields given replace those of the state (`Partial<NavState>`). A field cannot be
/// cleared, as JSON cannot carry `undefined`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct NavChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<ConnectionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explorer_hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector_hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspector_view: Option<InspectorView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widths: Option<IslandWidths>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub query_pane_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<NavHistory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<Record<Vec<Pin>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency: Option<Latency>,
}

/// The events of this part of the state: the fields given replace those of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum NavEvent {
    /// Some fields changed.
    Changed {
        /// What changed.
        nav: NavChange,
    },
}

/// The place of the Home page, the first of every run.
#[must_use]
pub fn home_place() -> NavPlace {
    NavPlace {
        shows: "page:home".to_owned(),
        path: "Home".to_owned(),
        page: Some("home".to_owned()),
        connection: None,
        section: None,
    }
}

/// Every island shown at its default width, no connection current, Home in the main island.
#[must_use]
pub fn initial_nav_state() -> NavState {
    NavState {
        current: None,
        explorer_hidden: false,
        inspector_hidden: false,
        inspector_view: InspectorView::Selection,
        widths: DEFAULT_ISLAND_WIDTHS,
        query_pane_width: DEFAULT_QUERY_PANE_WIDTH,
        page: "home".to_owned(),
        history: NavHistory { places: vec![home_place()], index: 0 },
        pins: Record::new(),
        latency: None,
    }
}

impl Default for NavState {
    fn default() -> Self {
        initial_nav_state()
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_nav(state: NavState, event: &NavEvent) -> NavState {
    let NavEvent::Changed { nav } = event;
    let change = nav.clone();
    NavState {
        current: change.current.or(state.current),
        explorer_hidden: change.explorer_hidden.unwrap_or(state.explorer_hidden),
        inspector_hidden: change.inspector_hidden.unwrap_or(state.inspector_hidden),
        inspector_view: change.inspector_view.unwrap_or(state.inspector_view),
        widths: change.widths.unwrap_or(state.widths),
        query_pane_width: change.query_pane_width.unwrap_or(state.query_pane_width),
        page: change.page.unwrap_or(state.page),
        history: change.history.unwrap_or(state.history),
        pins: change.pins.unwrap_or(state.pins),
        latency: change.latency.or(state.latency),
    }
}
