//! Ported from `src/features/tab/strip.ts`
//! Feature: tab.strip. The open tabs, in groups, one group for each connection, in the first row of the main island. A
//! click makes a tab active, a click with the middle button closes it, a right click opens its menu, a drag reorders
//! it.

use super::close::is_offered as is_close_offered;
use super::groups::{Dot, GroupLabel, GroupOptions, group_connections, groups};
use super::text;
use super::title::titled_tabs;
use super::types::connection_name;
use crate::nav::path::path_segments;
use crate::nav::types::{ConnectionStatus, SavedConnection};
use datardo_shared::color::ConnectionColor;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, TabShows};
use serde::Serialize;

/// A tab as the strip draws it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct StripTab {
    /// Its identifier.
    pub id: TabId,
    /// Its title.
    pub title: String,
    /// The Codicon of its kind, or of its page.
    pub icon: String,
    /// The color its icon is drawn in (`tab.groups`): that of its collection or database; absent for its usual color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Whether it is the active tab.
    pub active: bool,
    /// Whether it has unsaved changes.
    pub unsaved: bool,
    /// Whether it has a close button: every tab but Home while it is the only tab.
    pub closable: bool,
    /// Its whole path, as the scope bar writes it: `Local / shop / orders`.
    pub path: String,
    /// What a screen reader says: `orders, collection tab, Local`, and `unsaved changes` when it has them.
    pub spoken: String,
}

/// The label of a group as the strip draws it: the label, and what a screen reader says.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct StripLabel {
    /// The label of the group.
    #[serde(flatten)]
    pub label: GroupLabel,
    /// What a screen reader says: `Local, connected`, or `Local, 4 tabs` for a collapsed group.
    pub spoken: String,
}

/// A group as the strip draws it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct StripGroup {
    /// The connection's identifier; absent for the app's group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// Its label; absent for the app's group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<StripLabel>,
    /// Whether it is collapsed.
    pub collapsed: bool,
    /// How many tabs it has, shown beside the label of a collapsed group.
    pub count: usize,
    /// The tabs drawn.
    pub tabs: Vec<StripTab>,
}

/// **All tabs**, shown while the strip scrolls: Go to on the open tabs (`palette.open` with the prefix `=`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct AllTabs {
    /// Its text.
    pub label: String,
    /// Its element.
    pub element: String,
    /// The feature it starts.
    pub feature: String,
    /// The prefix of Go to.
    pub prefix: String,
}

/// The strip.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StripView {
    /// What a screen reader calls it.
    pub label: String,
    /// The groups, in their order.
    pub groups: Vec<StripGroup>,
    /// **All tabs**.
    pub all_tabs: AllTabs,
}

/// The Codicon of a page, when it has its own.
fn page_icon(page: &str) -> Option<&'static str> {
    Some(match page {
        "home" => "home",
        "settings" => "settings-gear",
        "undo" => "history",
        "tasks" => "watch",
        "log" => "output",
        "connection-form" => "plug",
        "overview" => "info",
        "monitor" => "pulse",
        "server" => "server",
        "pubsub" => "broadcast",
        "users" => "person",
        "advisor" => "lightbulb",
        "search" => "search",
        "watch" => "eye",
        "diagram" => "type-hierarchy",
        "gridfs" => "files",
        "compare" | "structure" => "diff",
        _ => return None,
    })
}

/// The icon of what a tab shows.
#[must_use]
pub fn icon_of(shows: &TabShows) -> &'static str {
    match shows {
        TabShows::App { page, .. } | TabShows::Page { page, .. } => page_icon(page).unwrap_or("window"),
        TabShows::Collection { view, .. } => {
            if *view == Some(true) {
                "eye"
            } else {
                "table"
            }
        }
        TabShows::Document { .. } => "json",
        TabShows::Keys { .. } => "key",
        TabShows::Key { .. } => "symbol-key",
        TabShows::Playground { .. } => "code",
        TabShows::Console { .. } => "terminal",
    }
}

/// What a screen reader calls the kind of a tab.
fn kind_text(shows: &TabShows) -> &'static str {
    match shows {
        TabShows::App { .. } => text::kinds::APP,
        TabShows::Collection { .. } => text::kinds::COLLECTION,
        TabShows::Document { .. } => text::kinds::DOCUMENT,
        TabShows::Keys { .. } => text::kinds::KEYS,
        TabShows::Key { .. } => text::kinds::KEY,
        TabShows::Page { .. } => text::kinds::PAGE,
        TabShows::Playground { .. } => text::kinds::PLAYGROUND,
        TabShows::Console { .. } => text::kinds::CONSOLE,
    }
}

/// What a screen reader says of the dot of a group.
fn dot_text(dot: Dot) -> &'static str {
    match dot {
        Dot::Filled => text::strip::states::FILLED,
        Dot::Ring => text::strip::states::RING,
        Dot::Error => text::strip::states::ERROR,
    }
}

/// The saved connections as the path needs them.
fn path_connections(state: &AppState) -> Vec<SavedConnection> {
    state
        .connections
        .saved
        .iter()
        .map(|saved| SavedConnection {
            id: saved.saved.id.clone(),
            name: saved.saved.name.clone(),
            engine: saved.saved.engine,
            read_only: saved.saved.read_only,
            status: ConnectionStatus::NotConnected,
            folder: None,
            color: None,
            publishes_to: None,
            keeps_undo: None,
        })
        .collect()
}

/// The whole path of what a tab shows, as the scope bar writes it: `Local / shop / orders`, `Settings`.
#[must_use]
pub fn path_of(state: &AppState, shows: &TabShows) -> String {
    path_segments(shows, &path_connections(state))
        .into_iter()
        .map(|segment| segment.label)
        .collect::<Vec<_>>()
        .join(" / ")
}

fn strip_tab(state: &AppState, tab: &Tab, title: String, color: Option<ConnectionColor>) -> StripTab {
    let mut spoken = vec![title.clone(), kind_text(&tab.shows).to_owned()];
    if let Some(connection) = datardo_shared::state::tabs::tab_connection_of(tab) {
        spoken.push(connection_name(state, connection));
    }
    let unsaved = tab.unsaved == Some(true);
    if unsaved {
        spoken.push(text::strip::UNSAVED.to_owned());
    }
    StripTab {
        id: tab.id.clone(),
        title,
        icon: icon_of(&tab.shows).to_owned(),
        color,
        active: Some(&tab.id) == state.tabs.active.as_ref(),
        unsaved,
        closable: is_close_offered(state, tab),
        path: path_of(state, &tab.shows),
        spoken: spoken.join(", "),
    }
}

/// Feature: tab.strip. The groups in their order, and in each its tabs in theirs, with the one that is active.
#[must_use]
pub fn view(state: &AppState) -> StripView {
    let names = |id: &ConnectionId| Some(connection_name(state, id));
    let titles = titled_tabs(&state.tabs.tabs, &names);
    let title_of =
        |id: &TabId| titles.iter().find(|(each, _)| each == id).map(|(_, title)| title.clone()).unwrap_or_default();
    let options = GroupOptions {
        collapsed: state.tabs.collapsed.clone(),
        active: state.tabs.active.clone(),
        current: state.nav.current.clone(),
    };
    let found = groups(&state.tabs.tabs, &group_connections(state), &options);
    StripView {
        label: text::strip::LABEL.to_owned(),
        groups: found
            .into_iter()
            .map(|group| {
                let count = group.tabs.len();
                let label = group.label.map(|label| {
                    let spoken = if group.collapsed {
                        text::strip::collapsed_label(&label.full_name, count as f64)
                    } else {
                        format!("{}, {}", label.full_name, dot_text(label.dot))
                    };
                    StripLabel { label, spoken }
                });
                let tabs = group
                    .shown
                    .iter()
                    .map(|tab| strip_tab(state, tab, title_of(&tab.id), group.colors.get(tab.id.as_str()).cloned()))
                    .collect();
                StripGroup { connection: group.connection, label, collapsed: group.collapsed, count, tabs }
            })
            .collect(),
        all_tabs: AllTabs {
            label: text::strip::ALL_TABS.to_owned(),
            element: "palette.open@tab-strip".to_owned(),
            feature: "palette.open".to_owned(),
            prefix: "=".to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::close::FEATURE as CLOSE;
    use crate::tab::testing::{
        Harness, cache_local, collection, document, four_tabs, home, keys, local, saved, set_state, users,
    };
    use datardo_shared::connection::{ConnectionStateName, ConnectionView};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::json::Json;
    use datardo_shared::state::tabs::TabsEvent;
    use serde_json::json;
    use std::collections::BTreeMap;

    /// A saved connection with its colors, from their JSON.
    fn colored(mut connection: ConnectionView, colors: &Json) -> ConnectionView {
        if let Some(color) = colors.get("color") {
            connection.saved.color = serde_json::from_value(color.clone()).ok();
        }
        if let Some(databases) = colors.get("databaseColors") {
            connection.saved.database_colors = serde_json::from_value(databases.clone()).ok();
        }
        if let Some(collections) = colors.get("collectionColors") {
            connection.saved.collection_colors = serde_json::from_value(collections.clone()).ok();
        }
        connection
    }

    /// Local of the worked example of the colors: red, `shop` teal, `shop.orders` of no color.
    fn red_local() -> ConnectionView {
        let colors = json!({
            "color": "red", "databaseColors": { "shop": "teal" }, "collectionColors": { "shop.orders": "none" },
        });
        colored(saved("local", "Local", EngineName::Mongodb), &colors)
    }

    /// Cache local with db3 pink.
    fn pink_cache() -> ConnectionView {
        colored(saved("cache-local", "Cache local", EngineName::Redis), &json!({ "databaseColors": { "3": "pink" } }))
    }

    fn page(page: &str, database: Option<&str>, title: &str) -> TabShows {
        TabShows::Page {
            connection: local().saved.id,
            page: page.to_owned(),
            title: title.to_owned(),
            database: database.map(str::to_owned),
            of: None,
        }
    }

    fn color_name(color: Option<&ConnectionColor>) -> String {
        color.map_or_else(|| "plain".to_owned(), |color| color.as_str().to_owned())
    }

    /// The color of each tab of the strip, by its title, `plain` for none.
    fn colors_of(h: &Harness) -> BTreeMap<String, String> {
        view(&h.state)
            .groups
            .into_iter()
            .flat_map(|group| group.tabs)
            .map(|tab| (tab.title, color_name(tab.color.as_ref())))
            .collect()
    }

    fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(title, color)| ((*title).to_owned(), (*color).to_owned())).collect()
    }

    fn label_of(view: &StripView, index: usize) -> Option<&GroupLabel> {
        view.groups.get(index).and_then(|group| group.label.as_ref()).map(|label| &label.label)
    }

    fn group_of_local(view: &StripView) -> &StripGroup {
        view.groups.iter().find(|group| group.connection.as_ref() == Some(&local().saved.id)).unwrap()
    }

    /// The state with a saved connection changed, as the event `saved` of the connections does.
    fn resaved(h: &mut Harness, connection: ConnectionView) {
        let saved = &mut h.state.connections.saved;
        if let Some(found) = saved.iter_mut().find(|each| each.saved.id == connection.saved.id) {
            *found = connection;
        }
    }

    mod tab_groups {
        use super::*;

        #[test]
        fn setting_the_color_of_local_to_red_turns_its_group_red_with_no_restart() {
            let mut h = Harness::four_tabs();
            resaved(&mut h, colored(local(), &json!({ "color": "red" })));
            assert_eq!(color_name(label_of(&view(&h.state), 1).and_then(|label| label.color.as_ref())), "red");
        }

        #[test]
        fn the_app_group_shows_no_name_with_no_tab_of_the_app_the_strip_starts_with_the_first_connection() {
            let mut h = Harness::four_tabs();
            assert!(label_of(&view(&h.state), 0).is_none());
            h.start(CLOSE, h.on("Home"));
            assert_eq!(label_of(&view(&h.state), 0).map(|label| label.name.clone()).as_deref(), Some("Local"));
        }

        #[test]
        fn disconnecting_local_turns_the_dot_of_its_group_into_a_ring_and_its_tabs_stay() {
            let mut h = Harness::four_tabs();
            h.state = set_state(h.state, &local().saved.id, ConnectionStateName::Connected);
            assert_eq!(label_of(&view(&h.state), 1).map(|label| label.dot), Some(Dot::Filled));
            h.state = set_state(h.state, &local().saved.id, ConnectionStateName::NotConnected);
            assert_eq!(label_of(&view(&h.state), 1).map(|label| label.dot), Some(Dot::Ring));
            assert_eq!(h.titles(), ["Home", "orders", "users", "Keys"]);
        }

        #[test]
        fn gives_the_tabs_of_local_the_colors_of_the_worked_example_and_its_group_stays_red() {
            let mut h = Harness::of(vec![red_local(), pink_cache()]);
            h.open(&collection("orders", "shop", None), false);
            h.open(&collection("users", "shop", None), false);
            h.open(&collection("users", "crm", None), false);
            h.open(&page("diagram", Some("shop"), "Diagram of shop"), false);
            h.open(&page("monitor", None, "Monitor"), false);
            let colors = expected(&[
                ("orders", "plain"),
                ("users · shop", "teal"),
                ("users · crm", "plain"),
                ("Diagram of shop · shop", "teal"),
                ("Monitor", "plain"),
            ]);
            assert_eq!(colors_of(&h), colors);
            let view = view(&h.state);
            let label = group_of_local(&view).label.as_ref().and_then(|label| label.label.color.as_ref());
            assert_eq!(color_name(label), "red");
        }

        #[test]
        fn gives_the_keys_tab_and_a_key_tab_of_db3_pink_and_the_keys_tab_of_db0_and_the_console_none() {
            let mut h = Harness::of(vec![red_local(), pink_cache()]);
            h.open(&keys(3, None), false);
            let key = TabShows::Key {
                connection: cache_local().saved.id,
                database: 3,
                key: "session:42".to_owned(),
                key_hex: None,
                separator: ":".to_owned(),
            };
            h.open(&key, false);
            h.open(&keys(0, None), false);
            h.open(&TabShows::Console { connection: cache_local().saved.id }, false);
            let colors: Vec<String> = view(&h.state)
                .groups
                .into_iter()
                .flat_map(|group| group.tabs)
                .map(|tab| color_name(tab.color.as_ref()))
                .collect();
            assert_eq!(colors, ["pink", "pink", "plain", "plain"]);
        }

        #[test]
        fn turns_the_collection_tab_and_the_document_tab_of_shop_orders_pink_at_once_and_leaves_the_group_red() {
            let mut h = Harness::of(vec![red_local(), pink_cache()]);
            h.open(&home(), false);
            h.open(&collection("orders", "shop", None), false);
            h.open(&document("7", None), false);
            let mut pink = red_local();
            pink.saved.collection_colors = serde_json::from_value(json!({ "shop.orders": "pink" })).ok();
            resaved(&mut h, pink);
            let view = view(&h.state);
            let group = group_of_local(&view);
            let colors: Vec<String> = group.tabs.iter().map(|tab| color_name(tab.color.as_ref())).collect();
            assert_eq!(colors, ["pink", "pink"]);
            assert_eq!(color_name(group.label.as_ref().and_then(|label| label.label.color.as_ref())), "red");
            assert_eq!(view.groups[0].tabs[0].color, None);
        }
    }

    mod tab_connection_gone {
        use super::*;

        #[test]
        fn renaming_local_to_dev_changes_the_label_of_its_group_and_leaves_its_tabs_open() {
            let mut h = Harness::four_tabs();
            let mut dev = local();
            dev.saved.name = "Dev".to_owned();
            resaved(&mut h, dev);
            assert_eq!(label_of(&view(&h.state), 1).map(|label| label.name.clone()).as_deref(), Some("Dev"));
            assert_eq!(h.titles(), ["Home", "orders", "users", "Keys"]);
        }
    }

    mod tab_strip {
        use super::*;

        #[test]
        fn home_orders_and_users_of_local_and_the_keys_of_cache_local_three_groups_the_app_local_cache_local() {
            let titles: Vec<Vec<String>> = view(&four_tabs())
                .groups
                .into_iter()
                .map(|group| group.tabs.into_iter().map(|tab| tab.title).collect())
                .collect();
            assert_eq!(titles, [vec!["Home"], vec!["orders", "users"], vec!["Keys"]]);
        }

        #[test]
        fn a_click_on_users_makes_it_active_a_click_with_the_middle_button_on_orders_closes_it_and_leaves_users_active()
        {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("Home"));
            h.start(ACTIVATE, h.on("users"));
            h.start(CLOSE, h.on("orders"));
            assert_eq!(h.active().as_deref(), Some("users"));
            assert_eq!(h.titles(), ["Home", "users", "Keys"]);
        }

        #[test]
        fn a_tab_with_unsaved_changes_is_drawn_with_its_dot_and_says_so_to_a_screen_reader() {
            let mut h = Harness::four_tabs();
            let tab = h.tab("orders").id.clone();
            h.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved: Some(true), draft: None });
            let tab = &view(&h.state).groups[1].tabs[0];
            assert!(tab.unsaved);
            assert_eq!(tab.spoken, "orders, collection tab, Local, unsaved changes");
        }

        #[test]
        fn resting_the_pointer_on_orders_shows_local_shop_orders() {
            assert_eq!(view(&four_tabs()).groups[1].tabs[0].path, "Local / shop / orders");
        }

        #[test]
        fn the_close_button_of_home_is_not_shown_while_home_is_the_only_tab() {
            let mut h = Harness::new();
            h.open(&home(), false);
            assert!(!view(&h.state).groups[0].tabs[0].closable);
        }

        #[test]
        fn draws_the_icon_of_orders_teal_and_those_of_users_and_home_in_their_usual_color() {
            let colors = json!({ "color": "red", "collectionColors": { "shop.orders": "teal" } });
            let teal = colored(saved("local", "Local", EngineName::Mongodb), &colors);
            let mut h = Harness::of(vec![teal, pink_cache()]);
            h.open(&home(), false);
            h.open(&collection("orders", "shop", None), false);
            h.open(&users(), false);
            assert_eq!(colors_of(&h), expected(&[("Home", "plain"), ("orders", "teal"), ("users", "plain")]));
        }
    }
}
