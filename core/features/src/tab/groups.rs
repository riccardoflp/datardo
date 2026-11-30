//! Ported from `src/features/tab/groups.ts`
//! Feature: tab.groups
//!
//! The tabs of one connection stay together, under its name and color: the app's group first, with no label, then one
//! group for each connection that has a tab, in the order in which the groups were first opened. Each tab may take a
//! color of its own, drawn on its icon: that of the collection or the database it was opened on, when it is their own
//! (`tree.color-of`); the connection's color alone is shown by the group.

use crate::tree::color_of::{ColorDatabase, ColorTarget, ColoredConnection, icon_color, shared_color};
use datardo_shared::color::{ColorMap, ConnectionColor};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::state::tabs::{Tab, TabShows, tab_connection_of};
use datardo_shared::state::{AppState, Record};
use serde::Serialize;

/// How long the name of a group is before it is cut with `…` (Datardo's choice).
pub const LABEL_LENGTH: usize = 24;

/// The dot of a group: filled when connected, a ring when not, in the error color when failed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Dot {
    /// Connected.
    Filled,
    /// Not connected, connecting or reconnecting.
    Ring,
    /// Failed.
    Error,
}

/// A saved connection, as a group needs it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Its color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// The own colors of its databases.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database_colors: Option<ColorMap>,
    /// The own colors of its collections, views and buckets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection_colors: Option<ColorMap>,
    /// Its state.
    pub state: ConnectionStateName,
    /// Whether it is read-only: its chip says **read-only**.
    pub read_only: bool,
}

impl ColoredConnection for GroupConnection {
    fn color(&self) -> Option<&ConnectionColor> {
        self.color.as_ref()
    }

    fn database_colors(&self) -> Option<&ColorMap> {
        self.database_colors.as_ref()
    }

    fn collection_colors(&self) -> Option<&ColorMap> {
        self.collection_colors.as_ref()
    }
}

/// What the groups are drawn with besides the tabs.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct GroupOptions {
    /// The connections whose group is collapsed.
    pub collapsed: Vec<ConnectionId>,
    /// The active tab.
    pub active: Option<TabId>,
    /// The current connection (`nav.current-connection`), whose label is in the stronger text color.
    pub current: Option<ConnectionId>,
}

/// The label of a connection's group.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupLabel {
    /// The name, cut to 24 characters.
    pub name: String,
    /// The whole name.
    pub full_name: String,
    /// The connection's color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Its dot.
    pub dot: Dot,
    /// Whether it is the current connection.
    pub current: bool,
    /// Whether the connection is read-only: the chip says **read-only** after the name.
    pub read_only: bool,
}

/// A group of the strip.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct TabGroup {
    /// The connection; absent for the app's group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// Absent for the app's group, which has no label and no color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<GroupLabel>,
    /// Every tab of the group, in its order.
    pub tabs: Vec<Tab>,
    /// The tabs drawn: all of them, or for a collapsed group only the active tab when it is one of them.
    pub shown: Vec<Tab>,
    /// Whether it is collapsed.
    pub collapsed: bool,
    /// The color of each tab that has one, by its id, drawn on its icon.
    pub colors: Record<ConnectionColor>,
}

/// The dot of a connection in a given state.
#[must_use]
pub fn dot_of(state: ConnectionStateName) -> Dot {
    match state {
        ConnectionStateName::Connected => Dot::Filled,
        ConnectionStateName::Failed => Dot::Error,
        ConnectionStateName::NotConnected | ConnectionStateName::Connecting | ConnectionStateName::Reconnecting => {
            Dot::Ring
        }
    }
}

/// A name cut to 24 characters, the last of them `…`.
#[must_use]
pub fn cut_name(name: &str) -> String {
    let characters: Vec<char> = name.chars().collect();
    if characters.len() <= LABEL_LENGTH {
        return name.to_owned();
    }
    let kept: String = characters.iter().take(LABEL_LENGTH - 1).collect();
    format!("{kept}…")
}

/// The saved connections and their states, from the app's state.
#[must_use]
pub fn group_connections(state: &AppState) -> Vec<GroupConnection> {
    state
        .connections
        .saved
        .iter()
        .map(|view| GroupConnection {
            id: view.saved.id.clone(),
            name: view.saved.name.clone(),
            color: view.saved.color.clone(),
            database_colors: view.saved.database_colors.clone(),
            collection_colors: view.saved.collection_colors.clone(),
            state: state
                .connections
                .live
                .get(view.saved.id.as_str())
                .map_or(ConnectionStateName::NotConnected, |live| live.state),
            read_only: view.saved.read_only,
        })
        .collect()
}

/// The pages of the whole connection, whose tabs take no color of their own whatever they show.
const CONNECTION_PAGES: [&str; 6] = ["overview", "monitor", "users", "search", "server", "pubsub"];

/// A collection named `<database>.<collection>`, as a comparison names its side.
fn side_of(side: &str) -> Option<ColorTarget> {
    match side.find('.') {
        Some(dot) if dot > 0 => {
            Some(ColorTarget::Collection { database: side[..dot].to_owned(), collection: side[dot + 1..].to_owned() })
        }
        _ => None,
    }
}

/// What a page was opened on, for its color: a bucket, a collection, the sides of a comparison, a database.
fn page_targets(page: &str, database: Option<&String>, of: Option<&Vec<String>>) -> Vec<ColorTarget> {
    let of: &[String] = of.map_or(&[], Vec::as_slice);
    let Some(database) = database else {
        return Vec::new();
    };
    if CONNECTION_PAGES.contains(&page) {
        return Vec::new();
    }
    let first = of.first();
    match page {
        "gridfs" => first
            .map(|bucket| ColorTarget::Bucket { database: database.clone(), bucket: bucket.clone() })
            .into_iter()
            .collect(),
        "compare" => of.iter().filter_map(|side| side_of(side)).collect(),
        _ => vec![match first {
            None => ColorTarget::Database { database: ColorDatabase::Name(database.clone()) },
            Some(collection) => ColorTarget::Collection { database: database.clone(), collection: collection.clone() },
        }],
    }
}

/// What a tab was opened on, for its color: none for a tab of the app or of the whole connection.
fn targets_of(shows: &TabShows) -> Vec<ColorTarget> {
    match shows {
        TabShows::Collection { database, collection, .. } | TabShows::Document { database, collection, .. } => {
            vec![ColorTarget::Collection { database: database.clone(), collection: collection.clone() }]
        }
        TabShows::Keys { database, .. } | TabShows::Key { database, .. } => {
            vec![ColorTarget::Database { database: ColorDatabase::Number(*database) }]
        }
        TabShows::Page { page, database, of, .. } => page_targets(page, database.as_ref(), of.as_ref()),
        TabShows::App { .. } | TabShows::Playground { .. } | TabShows::Console { .. } => Vec::new(),
    }
}

/// The color of a tab, drawn on its icon: the own color of the collection or the database it was opened on, its
/// collection's or its database's; for a comparison the color its sides share, or the only one there is; none for a
/// tab of the app or of the whole connection, and none when the color comes from the connection alone.
#[must_use]
pub fn tab_color(shows: &TabShows, connection: Option<&GroupConnection>) -> Option<ConnectionColor> {
    let connection = connection?;
    let colors: Vec<Option<ConnectionColor>> =
        targets_of(shows).iter().map(|target| icon_color(connection, target)).collect();
    shared_color(&colors)
}

fn colors_of(tabs: &[Tab], connection: Option<&GroupConnection>) -> Record<ConnectionColor> {
    tabs.iter()
        .filter_map(|tab| tab_color(&tab.shows, connection).map(|color| (tab.id.as_str().to_owned(), color)))
        .collect()
}

fn label_of(connection: &ConnectionId, connections: &[GroupConnection], current: Option<&ConnectionId>) -> GroupLabel {
    let saved = connections.iter().find(|each| &each.id == connection);
    let full_name = saved.map_or_else(|| connection.as_str().to_owned(), |saved| saved.name.clone());
    GroupLabel {
        name: cut_name(&full_name),
        full_name,
        color: saved.and_then(|saved| saved.color.clone()),
        dot: dot_of(saved.map_or(ConnectionStateName::NotConnected, |saved| saved.state)),
        current: Some(connection) == current,
        read_only: saved.is_some_and(|saved| saved.read_only),
    }
}

/// Feature: tab.groups
///
/// The groups in order, each with its label and its tabs. The tabs are given in the order of the strip, which keeps
/// the tabs of a connection together and the groups in the order they were opened.
#[must_use]
pub fn groups(tabs: &[Tab], connections: &[GroupConnection], options: &GroupOptions) -> Vec<TabGroup> {
    let mut order: Vec<Option<&ConnectionId>> = Vec::new();
    for tab in tabs {
        let connection = tab_connection_of(tab);
        if !order.contains(&connection) {
            order.push(connection);
        }
    }
    let app = order.contains(&None).then_some(None);
    app.into_iter()
        .chain(order.iter().filter(|each| each.is_some()).copied())
        .map(|connection| {
            let own: Vec<Tab> = tabs.iter().filter(|tab| tab_connection_of(tab) == connection).cloned().collect();
            let Some(connection) = connection else {
                return TabGroup {
                    connection: None,
                    label: None,
                    shown: own.clone(),
                    tabs: own,
                    collapsed: false,
                    colors: Record::new(),
                };
            };
            let collapsed = options.collapsed.contains(connection);
            let shown = if collapsed {
                own.iter().filter(|tab| Some(&tab.id) == options.active.as_ref()).cloned().collect()
            } else {
                own.clone()
            };
            TabGroup {
                connection: Some(connection.clone()),
                label: Some(label_of(connection, connections, options.current.as_ref())),
                colors: colors_of(&own, connections.iter().find(|each| &each.id == connection)),
                tabs: own,
                shown,
                collapsed,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::testing::{
        activate_tab, close_tab, collection, four_tabs, harness, harness_of, home, keys, local, open_tabs, orders,
        tab_titled, titles, users,
    };
    use serde_json::json;

    fn group_names(state: &AppState) -> Vec<Option<String>> {
        groups(&state.tabs.tabs, &group_connections(state), &GroupOptions::default())
            .into_iter()
            .map(|group| group.label.map(|label| label.name))
            .collect()
    }

    fn page(page: &str, database: Option<&str>, of: Option<&[&str]>) -> TabShows {
        TabShows::Page {
            connection: local().saved.id,
            page: page.to_owned(),
            title: page.to_owned(),
            database: database.map(str::to_owned),
            of: of.map(|sides| sides.iter().map(|side| (*side).to_owned()).collect()),
        }
    }

    mod tab_groups {
        use super::*;

        #[test]
        fn opened_as_home_orders_keys_users_settings_the_app_group_local_orders_users_cache_local_keys() {
            let settings = TabShows::App { page: "settings".to_owned(), edits: None, engine: None, folder: None };
            let state = open_tabs(harness(), &[home(), orders(), keys(0, None), users(), settings]);
            assert_eq!(titles(&state), ["Home", "Settings", "orders", "users", "Keys"]);
            assert_eq!(group_names(&state), [None, Some("Local".to_owned()), Some("Cache local".to_owned())]);
        }

        #[test]
        fn a_tab_opened_on_local_while_the_group_of_cache_local_is_the_last_goes_at_the_end_of_local_not_of_the_strip()
        {
            let state = open_tabs(four_tabs(), &[collection("products", "shop", None)]);
            assert_eq!(titles(&state), ["Home", "orders", "users", "products", "Keys"]);
        }

        #[test]
        fn making_a_tab_of_cache_local_active_does_not_move_its_group_before_local() {
            let state = four_tabs();
            let keys = tab_titled(&state, "Keys").id.clone();
            let state = activate_tab(state, &keys);
            assert_eq!(group_names(&state), [None, Some("Local".to_owned()), Some("Cache local".to_owned())]);
        }

        #[test]
        fn every_tab_of_local_closed_and_products_of_local_opened_local_comes_after_cache_local() {
            let state = four_tabs();
            let orders = tab_titled(&state, "orders").id.clone();
            let state = close_tab(state, &orders);
            let users = tab_titled(&state, "users").id.clone();
            let state = close_tab(state, &users);
            let state = open_tabs(state, &[collection("products", "shop", None)]);
            assert_eq!(group_names(&state), [None, Some("Cache local".to_owned()), Some("Local".to_owned())]);
        }

        #[test]
        fn colors_the_pages_of_one_collection_of_a_bucket_of_a_database_and_none_of_the_whole_connection() {
            let connection = GroupConnection {
                id: local().saved.id,
                name: "Local".to_owned(),
                state: ConnectionStateName::Connected,
                read_only: false,
                color: serde_json::from_value(json!("red")).ok(),
                database_colors: serde_json::from_value(json!({ "shop": "teal" })).ok(),
                collection_colors: serde_json::from_value(
                    json!({ "shop.orders": "#1e90ff", "media.fs.files": "pink" }),
                )
                .ok(),
            };
            let examples: [(TabShows, Option<&str>); 11] = [
                (page("watch", Some("shop"), Some(&["orders"])), Some("#1e90ff")),
                (page("watch", Some("shop"), None), Some("teal")),
                (page("watch", None, None), None),
                (page("advisor", Some("shop"), Some(&["users"])), Some("teal")),
                (page("history", Some("shop"), Some(&["orders", "{\"$oid\":\"65f1\"}"])), Some("#1e90ff")),
                (page("gridfs", Some("media"), Some(&["fs"])), Some("pink")),
                (page("compare", Some("shop"), Some(&["shop.orders"])), Some("#1e90ff")),
                (page("structure", Some("shop"), None), Some("teal")),
                (page("overview", None, None), None),
                (page("search", None, None), None),
                (
                    TabShows::Playground { connection: local().saved.id, title: "Playground 1".to_owned(), file: None },
                    None,
                ),
            ];
            for (shows, color) in examples {
                let found = tab_color(&shows, Some(&connection));
                assert_eq!(found.as_ref().map(ConnectionColor::as_str), color, "{shows:?}");
            }
        }

        #[test]
        fn the_group_of_a_read_only_connection_says_read_only_in_its_label() {
            let mut production = local();
            production.saved.name = "Production".to_owned();
            production.saved.read_only = true;
            let state = open_tabs(harness_of(vec![production]), &[orders()]);
            let found = groups(&state.tabs.tabs, &group_connections(&state), &GroupOptions::default());
            let label = found[0].label.as_ref().unwrap();
            assert_eq!((label.name.as_str(), label.read_only), ("Production", true));
            let state = open_tabs(harness(), &[orders()]);
            let found = groups(&state.tabs.tabs, &group_connections(&state), &GroupOptions::default());
            assert!(!found[0].label.as_ref().unwrap().read_only);
        }

        #[test]
        fn a_name_longer_than_24_characters_is_cut_with() {
            let mut long = local();
            long.saved.name = "A connection with a long name indeed".to_owned();
            let state = open_tabs(harness_of(vec![long]), &[orders()]);
            let found = groups(&state.tabs.tabs, &group_connections(&state), &GroupOptions::default());
            assert_eq!(found[0].label.as_ref().unwrap().name, "A connection with a lon…");
        }
    }
}
