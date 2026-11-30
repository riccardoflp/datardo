//! Ported from `src/features/tab/title.ts`
//! Feature: tab.title
//!
//! What a tab is called in the strip, in the name of the window and in the lists that name tabs. The title never names
//! the connection: its group does.

use super::text;
use crate::nav::text::page_title;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::state::tabs::{Tab, TabShows, connection_of_shows};
use serde::Serialize;
use std::collections::HashSet;

/// How a text is cut in the middle: its first and last characters kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cut {
    /// The characters kept at the start.
    pub first: usize,
    /// The characters kept at the end.
    pub last: usize,
}

/// How an `_id` is cut in the middle: its first 4 and last 3 characters (Datardo's choice).
pub const ID_CUT: Cut = Cut { first: 4, last: 3 };

/// How the name of a key is cut in the middle: its first 20 and last 11 characters (Datardo's choice).
pub const KEY_CUT: Cut = Cut { first: 20, last: 11 };

/// A title, and what is added to it when another tab of the group has the same one.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TabTitle {
    /// The title as the strip writes it.
    pub text: String,
    /// The title alone.
    pub base: String,
    /// What tells it apart from a tab of the same title: `shop`; absent when the kind of tab has nothing to add.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
}

/// The names of the saved connections, for the title of a connection form.
pub type ConnectionNames<'a> = &'a dyn Fn(&ConnectionId) -> Option<String>;

/// No names: the title of a connection form names the connection by its identifier.
#[must_use]
pub fn no_names(_connection: &ConnectionId) -> Option<String> {
    None
}

/// A text cut in the middle, `first…last`, when it is longer than both and the `…`.
#[must_use]
pub fn cut_in_the_middle(whole: &str, cut: Cut) -> String {
    let characters: Vec<char> = whole.chars().collect();
    if characters.len() <= cut.first + cut.last + 1 {
        return whole.to_owned();
    }
    let first: String = characters.iter().take(cut.first).collect();
    let last: String = characters.iter().skip(characters.len() - cut.last).collect();
    format!("{first}…{last}")
}

/// The `_id` as the title shows it: the hexadecimal of an ObjectId, or the value as the table shows it.
fn id_shown(id: &str) -> &str {
    // `/^ObjectId\(["']([0-9a-fA-F]{24})["']\)$/u`
    let inner = id.strip_prefix("ObjectId(").and_then(|rest| rest.strip_suffix(')'));
    let quoted = |text: &str| text.starts_with(['"', '\'']) && text.ends_with(['"', '\'']);
    match inner {
        Some(inner) if inner.len() == 26 && quoted(inner) => {
            let hex = inner.get(1..25).unwrap_or_default();
            if hex.len() == 24 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) { hex } else { id }
        }
        _ => id,
    }
}

/// The parts of a path between its `\` and `/`, the empty ones left out.
fn path_parts(path: &str) -> Vec<&str> {
    path.split(['\\', '/']).filter(|part| !part.is_empty()).collect()
}

fn last_part(path: &str) -> &str {
    path_parts(path).last().copied().unwrap_or(path)
}

fn folder_of(path: &str) -> Option<&str> {
    let parts = path_parts(path);
    if parts.len() > 1 { parts.get(parts.len() - 2).copied() } else { None }
}

fn playground_parts(title: &str, file: Option<&str>) -> (String, Option<String>) {
    let Some(file) = file else {
        return (title.to_owned(), None);
    };
    (last_part(file).to_owned(), folder_of(file).map(str::to_owned))
}

/// The title of a tab of the app: its page's, or for a connection form **New connection** or the connection's.
#[must_use]
pub fn app_title(page: &str, edits: Option<&ConnectionId>, names: ConnectionNames<'_>) -> String {
    if page != "connection-form" {
        return page_title(page);
    }
    match edits {
        None => text::titles::NEW_CONNECTION.to_owned(),
        Some(edits) => text::titles::edit_connection(&names(edits).unwrap_or_else(|| edits.as_str().to_owned())),
    }
}

/// The title of what a tab shows, alone, and what is added when two of its group are alike.
fn parts(shows: &TabShows, names: ConnectionNames<'_>) -> (String, Option<String>) {
    match shows {
        TabShows::App { page, edits, .. } => (app_title(page, edits.as_ref(), names), None),
        TabShows::Collection { database, collection, .. } => (collection.clone(), Some(database.clone())),
        // A new document has no `_id` yet: its name, **New document 1**, is shown whole (`document.open`).
        TabShows::Document { database, collection, id, new_document, .. } => {
            let shown = if new_document.is_none() { cut_in_the_middle(id_shown(id), ID_CUT) } else { id.clone() };
            (format!("{collection} · {shown}"), Some(database.clone()))
        }
        TabShows::Keys { database, namespace, .. } => match namespace {
            None if *database == 0 => (text::titles::KEYS.to_owned(), None),
            None => (format!("{} · db{database}", text::titles::KEYS), None),
            Some(namespace) => (namespace.clone(), Some(format!("db{database}"))),
        },
        TabShows::Key { database, key, .. } => (cut_in_the_middle(key, KEY_CUT), Some(format!("db{database}"))),
        TabShows::Playground { title, file, .. } => playground_parts(title, file.as_deref()),
        TabShows::Console { .. } => (text::titles::CONSOLE.to_owned(), None),
        TabShows::Page { title, database, .. } => match database {
            None => (title.clone(), None),
            Some(database) => (format!("{title} · {database}"), None),
        },
    }
}

/// Feature: tab.title
///
/// The title of a tab, given the other tabs of its group: `orders`, or `orders · shop` when another tab of the group is
/// titled `orders` too. A sibling that is the tab itself (the same value, not an equal one) is not counted.
#[must_use]
pub fn tab_title(tab: &TabShows, siblings: &[TabShows], names: ConnectionNames<'_>) -> TabTitle {
    let (base, added) = parts(tab, names);
    let alike = siblings.iter().any(|sibling| !std::ptr::eq(sibling, tab) && parts(sibling, names).0 == base);
    TabTitle {
        text: match (&added, alike) {
            (Some(added), true) => format!("{base} · {added}"),
            _ => base.clone(),
        },
        base,
        added,
    }
}

/// The title of every tab, by identifier in the order of the tabs, each told apart from the others of its group.
#[must_use]
pub fn titled_tabs(tabs: &[Tab], names: ConnectionNames<'_>) -> Vec<(TabId, String)> {
    tabs.iter()
        .map(|tab| {
            let connection = connection_of_shows(&tab.shows);
            let siblings: Vec<TabShows> = tabs
                .iter()
                .filter(|other| other.id != tab.id && connection_of_shows(&other.shows) == connection)
                .map(|other| other.shows.clone())
                .collect();
            (tab.id.clone(), tab_title(&tab.shows, &siblings, names).text)
        })
        .collect()
}

/// The title of a new playground never saved: **Playground** and the lowest number free in its group.
#[must_use]
pub fn new_playground_title(siblings: &[TabShows]) -> String {
    let taken: HashSet<&str> = siblings
        .iter()
        .filter_map(|shows| match shows {
            TabShows::Playground { title, file: None, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    let mut number = 1.0;
    while taken.contains(text::titles::playground(number).as_str()) {
        number += 1.0;
    }
    text::titles::playground(number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::testing::{
        cache_local, close_tab, collection, document, harness, keys, local, open_tabs, orders, staging, tab_titled,
        titles,
    };

    fn playground(title: &str, file: Option<&str>) -> TabShows {
        TabShows::Playground { connection: local().saved.id, title: title.to_owned(), file: file.map(str::to_owned) }
    }

    fn alone(shows: &TabShows) -> String {
        tab_title(shows, &[], &no_names).text
    }

    mod tab_title {
        use super::*;

        #[test]
        fn opening_crm_orders_while_shop_orders_is_open_titles_both_with_their_database_closing_one_gives_orders_back()
        {
            let state = open_tabs(harness(), &[orders()]);
            assert_eq!(titles(&state), ["orders"]);
            let state = open_tabs(state, &[collection("orders", "crm", None)]);
            assert_eq!(titles(&state), ["orders · shop", "orders · crm"]);
            let crm = tab_titled(&state, "orders · crm").id.clone();
            let state = close_tab(state, &crm);
            assert_eq!(titles(&state), ["orders"]);
        }

        #[test]
        fn the_same_two_collections_on_two_connections_are_both_titled_orders() {
            let tabs: Vec<Tab> = [orders(), collection("orders", "shop", Some(staging().saved.id))]
                .into_iter()
                .enumerate()
                .map(|(index, shows)| Tab {
                    id: TabId(format!("tab-{index}")),
                    shows,
                    section: None,
                    memory: None,
                    last_active: 0.0,
                    loaded: true,
                    unsaved: None,
                    draft: None,
                })
                .collect();
            let titled: Vec<String> = titled_tabs(&tabs, &no_names).into_iter().map(|(_, title)| title).collect();
            assert_eq!(titled, ["orders", "orders"]);
        }

        #[test]
        fn the_document_tab_of_object_id_65f1c0de9a7b4e00012f3a2c_is_titled_orders_65f1_a2c_and_of_id_7_orders_7() {
            assert_eq!(alone(&document("ObjectId(\"65f1c0de9a7b4e00012f3a2c\")", None)), "orders · 65f1…a2c");
            assert_eq!(alone(&document("7", None)), "orders · 7");
        }

        #[test]
        fn closing_playground_1_and_opening_a_new_playground_while_playground_2_is_open_titles_it_playground_1() {
            assert_eq!(new_playground_title(&[playground("Playground 2", None)]), "Playground 1");
            assert_eq!(new_playground_title(&[playground("Playground 1", None)]), "Playground 2");
        }

        #[test]
        fn no_title_holds_the_name_of_the_connection_the_keys_of_db0_are_keys_of_db3_keys_db3_a_namespace_its_name() {
            let shown: Vec<String> =
                [orders(), keys(0, None), keys(3, None), document("7", None), playground("Playground 1", None)]
                    .iter()
                    .map(alone)
                    .collect();
            assert_eq!(shown, ["orders", "Keys", "Keys · db3", "orders · 7", "Playground 1"]);
            assert!(!shown.iter().any(|title| title.contains("Local") || title.contains("Cache local")));
            let namespace = TabShows::Keys {
                connection: cache_local().saved.id,
                database: 3,
                namespace: Some("session:".to_owned()),
                separator: ":".to_owned(),
            };
            assert_eq!(alone(&namespace), "session:");
        }

        #[test]
        fn a_key_name_of_57_characters_is_cut_in_the_middle_to_32() {
            let key = TabShows::Key {
                connection: cache_local().saved.id,
                database: 0,
                key: "cache:product:5f0c1e2a-7b6d-4c1e-9a55-0e2d7c9b1f44:detail".to_owned(),
                key_hex: None,
                separator: ":".to_owned(),
            };
            assert_eq!(alone(&key), "cache:product:5f0c1e…1f44:detail");
        }
    }

    mod tab_open {
        use super::*;

        #[test]
        fn titles_the_tab_of_a_new_document_orders_new_document_1_never_cut() {
            let new_document = [TabShows::Document {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                id: "New document 1".to_owned(),
                id_json: None,
                new_document: Some(1),
                view: None,
            }];
            assert_eq!(tab_title(&new_document[0], &new_document, &no_names).text, "orders · New document 1");
        }
    }
}
