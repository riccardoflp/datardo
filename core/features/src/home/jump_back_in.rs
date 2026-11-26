//! Ported from `src/features/home/jump-back-in.ts`
//! Feature: home.jump-back-in
//!
//! The things used last, to go on from where the work stopped: the first 8 recent places, most recent first, each with
//! the icon of its kind, its title, the dot and the name of its connection, and its path without the connection.
//! Opening one opens it on the section it had and connects its connection if needed; the filter of the cards does not
//! change this part.

use super::text;
use crate::palette::recent::recent_entries;
use crate::palette::types::OpenTarget;
use crate::tab::same_target::target_key;
use datardo_shared::color::ConnectionColor;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::TabShows;
use serde::Serialize;

/// How many recent places are shown (Datardo's choice).
pub const PLACES_SHOWN: usize = 8;

/// The element of the controls that forget recent places.
pub const FORGET_ELEMENT: &str = "home.forget-recent@home";

/// The element that opens a playground's file from Home.
pub const OPEN_FILE_ELEMENT: &str = "playground.open-file@home";

/// A playground's file that is not open: opened by `playground.open-file` with its path, and no dialog.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct JumpFile {
    /// The full path of the file.
    pub path: String,
    /// `playground.open-file@home`.
    pub element: &'static str,
}

/// One item of **Jump back in**.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JumpItem {
    /// What it shows, as `tab.same-target` compares it.
    pub key: String,
    /// A playground's file that is not open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<JumpFile>,
    /// The icon of its kind.
    pub icon: String,
    /// Its title.
    pub title: String,
    /// The name of its connection.
    pub connection: String,
    /// The color of its connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Its path without the connection: `shop / orders`.
    pub path: String,
    /// What a click or `Enter` opens: `tab.open` on the section it had (its tab, when it is open).
    pub opens: OpenTarget,
    /// What a screen reader says of it.
    pub spoken: String,
    /// The label of its menu.
    pub menu_label: String,
}

/// A control of the part: its label and its element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct JumpControl {
    /// Its label.
    pub label: &'static str,
    /// `home.forget-recent@home`.
    pub element: &'static str,
}

/// **Jump back in**, shown when there is at least one recent place.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct JumpBackIn {
    /// *Jump back in*.
    pub heading: &'static str,
    /// **Clear**.
    pub clear: JumpControl,
    /// **Remove from Jump back in**.
    pub remove: JumpControl,
    /// The items, most recent first.
    pub items: Vec<JumpItem>,
}

/// **Jump back in** as Home shows it, when there is at least one recent place.
#[must_use]
pub fn view(state: &AppState) -> Option<JumpBackIn> {
    let entries: Vec<_> = recent_entries(state).into_iter().take(PLACES_SHOWN).collect();
    if entries.is_empty() {
        return None;
    }
    let platform = state.app.platform;
    // `new Map(…)`: of two tabs that show the same, the last one is kept.
    let open = |key: &str| {
        state.tabs.tabs.iter().rev().find(|tab| target_key(&tab.shows, platform) == key).map(|tab| tab.id.clone())
    };
    let items = entries
        .into_iter()
        .map(|entry| {
            let tab = open(&entry.key);
            let shows = &entry.place.shows;
            let file = match (&tab, shows) {
                (None, TabShows::Playground { file: Some(path), .. }) => {
                    Some(JumpFile { path: path.clone(), element: OPEN_FILE_ELEMENT })
                }
                _ => None,
            };
            let opens = match tab {
                None => OpenTarget::Show { shows: shows.clone(), section: entry.place.section.clone() },
                Some(tab) => OpenTarget::Tab { tab },
            };
            JumpItem {
                spoken: format!("{}, {}, {}", entry.title, entry.connection.name, entry.path_in_connection),
                menu_label: text::jump_back_in::menu(&entry.title),
                key: entry.key,
                file,
                icon: entry.icon,
                title: entry.title,
                connection: entry.connection.name,
                color: entry.connection.color,
                path: entry.path_in_connection,
                opens,
            }
        })
        .collect();
    Some(JumpBackIn {
        heading: text::jump_back_in::HEADING,
        clear: JumpControl { label: text::jump_back_in::CLEAR, element: FORGET_ELEMENT },
        remove: JumpControl { label: text::jump_back_in::REMOVE, element: FORGET_ELEMENT },
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::home::show::{HomeInput, HomeView, view as home_view};
    use crate::home::testing::{cards, harness, start};
    use crate::palette::open_result::OPEN_RESULT;
    use crate::palette::testing::{collection, home, orders, users};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::TabsEvent;
    use serde_json::json;

    mod home_jump_back_in {
        use super::*;

        #[test]
        fn after_orders_then_users_were_active_starts_with_users_then_orders_with_local_and_their_paths() {
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&users());
            let items: Vec<(String, String, String)> = view(&h.tabs.state)
                .map(|part| part.items)
                .unwrap_or_default()
                .into_iter()
                .map(|item| (item.title, item.connection, item.path))
                .collect();
            let expected = [("users", "Local", "shop / users"), ("orders", "Local", "shop / orders")]
                .map(|(title, connection, path)| (title.to_owned(), connection.to_owned(), path.to_owned()));
            assert_eq!(items, expected);
        }

        #[test]
        fn a_click_on_orders_opens_its_collection_tab() {
            let mut h = harness(cards());
            h.open(&orders());
            let on = h.tabs.on("orders");
            start(&mut h, crate::tab::activate::FEATURE, on);
            let closed_tab = h.tabs.tab("orders").id.clone();
            h.tabs.dispatch(TabsEvent::Closed { tab: closed_tab, key: None, at: 0.0 });
            let item = view(&h.tabs.state).and_then(|part| part.items.into_iter().next()).unwrap();
            assert_json(&item.opens, &json!({ "kind": "show", "shows": to_json(&orders()) }));
            start(&mut h, OPEN_RESULT, json!({ "opens": to_json(&item.opens), "background": false }));
            assert_eq!(h.tabs.active().as_deref(), Some("orders"));
        }

        #[test]
        fn with_12_recent_places_8_are_shown_on_a_first_run_there_is_no_jump_back_in() {
            let mut h = harness(cards());
            assert_eq!(view(&h.tabs.state), None);
            for index in 1..=12 {
                h.open(&collection(&format!("c{index}"), "shop", None));
            }
            assert_eq!(view(&h.tabs.state).map(|part| part.items.len()), Some(8));
        }

        #[test]
        fn typing_prod_in_the_filter_leaves_jump_back_in_as_it_was() {
            let mut h = harness(cards());
            h.open(&orders());
            let part = |typed: &str| match home_view(&HomeInput { state: &h.tabs.state, typed }) {
                HomeView::Connections { jump_back_in, .. } => jump_back_in,
                HomeView::Welcome { .. } => None,
            };
            let before = part("");
            assert!(before.is_some());
            assert_eq!(part("prod"), before);
        }

        #[test]
        fn a_click_with_the_middle_button_on_an_item_adds_its_tab_and_leaves_home_active() {
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&home());
            let tab = h.tabs.tab("orders").id.clone();
            h.tabs.dispatch(TabsEvent::Closed { tab, key: None, at: 0.0 });
            let args = json!({ "opens": { "kind": "show", "shows": to_json(&orders()) }, "background": true });
            start(&mut h, OPEN_RESULT, args);
            assert!(h.tabs.titles().iter().any(|title| title == "orders"));
            assert_eq!(h.tabs.active().as_deref(), Some("Home"));
        }
    }
}
