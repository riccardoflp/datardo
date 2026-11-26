//! Ported from `src/features/palette/sources.ts`
//! Feature: palette.sources
//!
//! Turns the text typed into the sources to look in, the terms to look for, and the candidates of each source. A text
//! that starts with a prefix looks in that source only; any other text looks in every source. A connection that is not
//! connected gives its name and nothing else: Go to never connects in order to look.

use super::recent::recent_entries;
use super::text;
use super::types::{
    Candidate, CandidateKind, CollectionName, CollectionNameKind, EVERY_SOURCE, OpenTarget, PaletteKnowledge,
    SourceName, source_of_prefix,
};
use crate::saved_query::types::{SavedQuery, query_json};
use crate::tab::same_target::target_key;
use crate::tab::strip::icon_of;
use crate::tab::title::titled_tabs;
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{encode_uri_component, js_trim, utf16_cmp};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::tabs::{TabShows, connection_of_shows};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// How many rows a prefix with nothing after it lists at most (Datardo's choice).
pub const MOST_LISTED: usize = 50;

/// What the text typed asks for.
#[derive(Clone, PartialEq, Debug)]
pub enum Looked {
    /// Nothing typed.
    NothingTyped,
    /// Something typed.
    Look {
        /// The sources to look in.
        sources: Vec<SourceName>,
        /// The text split at spaces.
        terms: Vec<String>,
        /// The candidates of those sources.
        candidates: Vec<Candidate>,
        /// A prefix with nothing after it: the whole source is listed, in its own order.
        whole: bool,
    },
}

/// What `sources` looks at: the app's state and what the window knows besides.
#[derive(Clone, Copy, Debug)]
pub struct SourcesInput<'a> {
    /// The app's state.
    pub state: &'a AppState,
    /// What the window knows besides.
    pub knowledge: &'a PaletteKnowledge,
}

/// The pages of the app Go to finds, in this order.
pub const APP_PAGES: [&str; 5] = ["home", "settings", "undo", "tasks", "log"];

/// The pages of a connection of MongoDB, as **Pages of** lists them (`tree.pages`).
pub const MONGODB_PAGES: [&str; 8] =
    ["overview", "monitor", "users", "advisor", "search", "watch", "playground", "tasks"];

/// The pages of a connection of Redis, as **Pages of** lists them (`tree.pages`).
pub const REDIS_PAGES: [&str; 4] = ["overview", "server", "console", "pubsub"];

/// The pages of a connection of an engine (`connectionPages`).
#[must_use]
pub fn connection_pages(engine: EngineName) -> &'static [&'static str] {
    match engine {
        EngineName::Mongodb => &MONGODB_PAGES,
        EngineName::Redis => &REDIS_PAGES,
    }
}

/// The name of a page, as `text.pages` writes it; `None` for a page it does not name.
#[must_use]
pub fn page_text(page: &str) -> Option<&'static str> {
    Some(match page {
        "home" => text::pages::HOME,
        "settings" => text::pages::SETTINGS,
        "undo" => text::pages::UNDO,
        "tasks" => text::pages::TASKS,
        "log" => text::pages::LOG,
        "overview" => text::pages::OVERVIEW,
        "monitor" => text::pages::MONITOR,
        "users" => text::pages::USERS,
        "advisor" => text::pages::ADVISOR,
        "search" => text::pages::SEARCH,
        "watch" => text::pages::WATCH,
        "playground" => text::pages::PLAYGROUND,
        "server" => text::pages::SERVER,
        "console" => text::pages::CONSOLE,
        "pubsub" => text::pages::PUBSUB,
        _ => return None,
    })
}

/// The name of an engine, as `text.engines` writes it.
fn engine_text(engine: EngineName) -> &'static str {
    match engine {
        EngineName::Mongodb => text::engines::MONGODB,
        EngineName::Redis => text::engines::REDIS,
    }
}

/// The prefix and the terms of a text: `> zoom` is the commands and `zoom`.
#[must_use]
pub fn read_text(typed: &str) -> (Option<SourceName>, Vec<String>) {
    let trimmed = js_trim(typed);
    let mut characters = trimmed.chars();
    // A prefix is one ASCII character, so the first UTF-16 code unit is the first character.
    let first: String = characters.next().map(String::from).unwrap_or_default();
    let prefix = source_of_prefix(&first);
    let rest = if prefix.is_some() { characters.as_str() } else { trimmed };
    let terms = rest.split(' ').filter(|term| !term.is_empty()).map(str::to_owned).collect();
    (prefix, terms)
}

/// Whether a connection is connected now.
fn is_connected(state: &AppState, connection: &ConnectionId) -> bool {
    connection_state(&state.connections, connection) == ConnectionStateName::Connected
}

/// The facts a candidate of what a tab would show has: open, recent, of the current connection.
struct Facts {
    open_keys: BTreeSet<String>,
    recent_keys: BTreeSet<String>,
    current: Option<ConnectionId>,
}

fn facts_of(state: &AppState) -> Facts {
    let platform = state.app.platform;
    Facts {
        open_keys: state.tabs.tabs.iter().map(|tab| target_key(&tab.shows, platform)).collect(),
        recent_keys: recent_entries(state).into_iter().map(|entry| entry.key).collect(),
        current: state.nav.current.clone(),
    }
}

/// What a candidate of something a tab shows is made from.
struct Shown {
    source: SourceName,
    kind: CandidateKind,
    name: String,
    context: String,
    shows: TabShows,
}

/// A candidate of something a tab shows.
fn shown_candidate(input: SourcesInput<'_>, facts: &Facts, shown: Shown) -> Candidate {
    let key = target_key(&shown.shows, input.state.app.platform);
    let current =
        connection_of_shows(&shown.shows).is_some_and(|connection| Some(connection) == facts.current.as_ref());
    Candidate {
        id: format!("{}:{key}", source_word(shown.source)),
        source: shown.source,
        kind: shown.kind,
        name: shown.name,
        context: shown.context,
        icon: icon_of(&shown.shows).to_owned(),
        opens: OpenTarget::Show { shows: shown.shows, section: None },
        open: facts.open_keys.contains(&key),
        recent: facts.recent_keys.contains(&key),
        same_key: Some(key),
        key: None,
        current,
    }
}

/// The word of a source, as its JSON writes it.
fn source_word(source: SourceName) -> &'static str {
    match source {
        SourceName::Tabs => "tabs",
        SourceName::Collections => "collections",
        SourceName::Keys => "keys",
        SourceName::Pages => "pages",
        SourceName::Connections => "connections",
        SourceName::SavedQueries => "saved-queries",
        SourceName::Commands => "commands",
    }
}

/// The name of a saved connection, by its identifier.
fn name_of(state: &AppState, id: &ConnectionId) -> Option<String> {
    state.connections.saved.iter().find(|each| &each.saved.id == id).map(|each| each.saved.name.clone())
}

fn tab_candidates(input: SourcesInput<'_>, facts: &Facts) -> Vec<Candidate> {
    let state = input.state;
    let names = |id: &ConnectionId| name_of(state, id);
    let titles = titled_tabs(&state.tabs.tabs, &names);
    state
        .tabs
        .tabs
        .iter()
        .map(|tab| {
            let connection = connection_of_shows(&tab.shows);
            let key = target_key(&tab.shows, state.app.platform);
            Candidate {
                id: format!("tabs:{}", tab.id.as_str()),
                source: SourceName::Tabs,
                kind: CandidateKind::Tab,
                name: titles.iter().find(|(id, _)| id == &tab.id).map(|(_, title)| title.clone()).unwrap_or_default(),
                context: connection
                    .map(|connection| name_of(state, connection).unwrap_or_else(|| connection.as_str().to_owned()))
                    .unwrap_or_default(),
                icon: icon_of(&tab.shows).to_owned(),
                opens: OpenTarget::Tab { tab: tab.id.clone() },
                open: true,
                recent: facts.recent_keys.contains(&key),
                same_key: Some(key),
                key: None,
                current: connection.is_some_and(|connection| Some(connection) == facts.current.as_ref()),
            }
        })
        .collect()
}

fn collection_shows(connection: &ConnectionId, name: &CollectionName) -> TabShows {
    match name.kind {
        CollectionNameKind::Bucket => TabShows::Page {
            connection: connection.clone(),
            page: "gridfs".to_owned(),
            title: name.name.clone(),
            database: Some(name.database.clone()),
            of: Some(vec![name.name.clone()]),
        },
        kind => TabShows::Collection {
            connection: connection.clone(),
            database: name.database.clone(),
            collection: name.name.clone(),
            view: (kind == CollectionNameKind::View).then_some(true),
        },
    }
}

/// Two texts in the order of JavaScript's `<`.
fn compare(one: &str, other: &str) -> Ordering {
    utf16_cmp(one, other)
}

/// The names of a connection by database and name.
fn sorted_names(names: &[CollectionName]) -> Vec<&CollectionName> {
    let mut sorted: Vec<&CollectionName> = names.iter().collect();
    sorted.sort_by(|one, other| compare(&one.database, &other.database).then_with(|| compare(&one.name, &other.name)));
    sorted
}

/// The connected connections of an engine, or of every engine (`None`), in the order they were saved.
fn connected_of(state: &AppState, engine: Option<EngineName>) -> Vec<&ConnectionView> {
    state
        .connections
        .saved
        .iter()
        .filter(|saved| {
            engine.is_none_or(|engine| saved.saved.engine == engine) && is_connected(state, &saved.saved.id)
        })
        .collect()
}

fn collection_candidates(input: SourcesInput<'_>, facts: &Facts, whole: bool) -> Vec<Candidate> {
    connected_of(input.state, Some(EngineName::Mongodb))
        .into_iter()
        .filter(|saved| !whole || Some(&saved.saved.id) == facts.current.as_ref())
        .flat_map(|saved| {
            let names = input.knowledge.collections.get(saved.saved.id.as_str()).map(|known| known.names.as_slice());
            sorted_names(names.unwrap_or_default())
                .into_iter()
                .map(|name| {
                    shown_candidate(
                        input,
                        facts,
                        Shown {
                            source: SourceName::Collections,
                            kind: match name.kind {
                                CollectionNameKind::Collection => CandidateKind::Collection,
                                CollectionNameKind::View => CandidateKind::View,
                                CollectionNameKind::Bucket => CandidateKind::Bucket,
                            },
                            name: name.name.clone(),
                            context: format!("{} / {}", saved.saved.name, name.database),
                            shows: collection_shows(&saved.saved.id, name),
                        },
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What a page of a connection shows in its tab.
#[must_use]
pub fn connection_page_shows(connection: &ConnectionId, page: &str) -> TabShows {
    match page {
        "playground" => TabShows::Playground { connection: connection.clone(), title: String::new(), file: None },
        "console" => TabShows::Console { connection: connection.clone() },
        _ => TabShows::Page {
            connection: connection.clone(),
            page: page.to_owned(),
            title: page_text(page).unwrap_or_default().to_owned(),
            database: None,
            of: None,
        },
    }
}

fn page_candidates(input: SourcesInput<'_>, facts: &Facts, whole: bool) -> Vec<Candidate> {
    let of_connections = connected_of(input.state, None)
        .into_iter()
        .filter(|saved| !whole || Some(&saved.saved.id) == facts.current.as_ref())
        .flat_map(|saved| {
            connection_pages(saved.saved.engine)
                .iter()
                .map(|page| {
                    let mut candidate = shown_candidate(
                        input,
                        facts,
                        Shown {
                            source: SourceName::Pages,
                            kind: CandidateKind::Page,
                            name: page_text(page).unwrap_or_default().to_owned(),
                            context: saved.saved.name.clone(),
                            shows: connection_page_shows(&saved.saved.id, page),
                        },
                    );
                    // A playground opens a new tab each time: it is never the same as one open.
                    if *page == "playground" {
                        candidate.id = format!("pages:playground:{}", saved.saved.id.as_str());
                        candidate.open = false;
                        candidate.recent = false;
                    }
                    candidate
                })
                .collect::<Vec<_>>()
        });
    let of_the_app = APP_PAGES.iter().map(|page| {
        shown_candidate(
            input,
            facts,
            Shown {
                source: SourceName::Pages,
                kind: CandidateKind::Page,
                name: page_text(page).unwrap_or_default().to_owned(),
                context: text::APP_CONTEXT.to_owned(),
                shows: TabShows::App { page: (*page).to_owned(), edits: None, engine: None, folder: None },
            },
        )
    });
    of_connections.chain(of_the_app).collect()
}

/// The saved connections as the connection switcher orders them: those in no folder, then the folders by name.
#[must_use]
pub fn switcher_order(saved: &[ConnectionView]) -> Vec<&ConnectionView> {
    let loose = saved.iter().filter(|connection| connection.saved.folder.is_none());
    let mut folders: Vec<&str> = Vec::new();
    for folder in saved.iter().filter_map(|connection| connection.saved.folder.as_deref()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders.sort_by(|one, other| compare(one, other));
    let in_folders = folders
        .into_iter()
        .flat_map(|folder| saved.iter().filter(move |connection| connection.saved.folder.as_deref() == Some(folder)));
    loose.chain(in_folders).collect()
}

fn connection_candidates(input: SourcesInput<'_>, facts: &Facts) -> Vec<Candidate> {
    switcher_order(&input.state.connections.saved)
        .into_iter()
        .map(|saved| {
            let engine = engine_text(saved.saved.engine);
            Candidate {
                id: format!("connections:{}", saved.saved.id.as_str()),
                source: SourceName::Connections,
                kind: CandidateKind::Connection,
                name: saved.saved.name.clone(),
                context: match &saved.saved.folder {
                    None => engine.to_owned(),
                    Some(folder) => format!("{folder} · {engine}"),
                },
                icon: "plug".to_owned(),
                opens: OpenTarget::Connection { connection: saved.saved.id.clone() },
                same_key: None,
                key: None,
                open: false,
                recent: false,
                current: Some(&saved.saved.id) == facts.current.as_ref(),
            }
        })
        .collect()
}

fn command_candidates(input: SourcesInput<'_>) -> Vec<Candidate> {
    input
        .knowledge
        .commands
        .iter()
        .map(|command| Candidate {
            id: format!("commands:{}", command.id),
            source: SourceName::Commands,
            kind: CandidateKind::Command,
            name: command.title.clone(),
            context: String::new(),
            icon: "symbol-event".to_owned(),
            opens: OpenTarget::Command { command: command.id.clone() },
            same_key: None,
            key: command.key.clone(),
            open: false,
            recent: false,
            current: false,
        })
        .collect()
}

/// What a saved query is, among those of its connection: its file, or its place, collection and name.
fn saved_query_key(query: &SavedQuery) -> String {
    match query {
        SavedQuery::Folder(query) => format!("folder:{}", query.file),
        SavedQuery::Me(query) => format!("me:{}.{}:{}", query.database, query.collection, query.name),
    }
}

/// What choosing a saved query starts `saved-query.run` with (`saved-query.connection-list › runArgs`).
///
/// Until `src/features/saved-query/connection-list.ts` is ported (it is not of this round's piece), it is written here
/// as it is there; once it is, this calls that module's.
#[must_use]
pub fn run_args(connection: &ConnectionId, query: &SavedQuery) -> Json {
    json!({
        "connection": connection.as_str(),
        "database": query.database(),
        "collection": query.collection(),
        "query": query_json(query.query()),
        "name": query.name(),
    })
}

/// The saved queries of every saved MongoDB connection, connected or not, by name (`saved-query.connection-list`): the
/// context is *shop.orders · Folder*, with the connection's name first for another connection than the current one.
fn saved_query_candidates(input: SourcesInput<'_>, facts: &Facts) -> Vec<Candidate> {
    let known = input.knowledge.saved_queries.as_ref();
    let mut candidates: Vec<Candidate> = input
        .state
        .connections
        .saved
        .iter()
        .filter(|saved| saved.saved.engine == EngineName::Mongodb)
        .flat_map(|saved| {
            let items = known.and_then(|known| known.get(saved.saved.id.as_str())).map(|known| known.items.as_slice());
            let is_current = Some(&saved.saved.id) == facts.current.as_ref();
            items
                .unwrap_or_default()
                .iter()
                .map(|item| Candidate {
                    id: format!(
                        "saved-queries:{}:{}",
                        saved.saved.id.as_str(),
                        encode_uri_component(&saved_query_key(&item.query))
                    ),
                    source: SourceName::SavedQueries,
                    kind: CandidateKind::SavedQuery,
                    name: item.title.clone(),
                    context: if is_current {
                        item.context.clone()
                    } else {
                        format!("{} / {}", saved.saved.name, item.context)
                    },
                    icon: "bookmark".to_owned(),
                    opens: OpenTarget::SavedQuery { args: run_args(&saved.saved.id, &item.query) },
                    same_key: None,
                    key: None,
                    open: false,
                    recent: false,
                    current: is_current,
                })
                .collect::<Vec<_>>()
        })
        .collect();
    candidates.sort_by(|one, other| compare(&one.name, &other.name));
    candidates
}

fn candidates_of(input: SourcesInput<'_>, facts: &Facts, source: SourceName, whole: bool) -> Vec<Candidate> {
    match source {
        SourceName::Tabs => tab_candidates(input, facts),
        SourceName::Collections => collection_candidates(input, facts, whole),
        SourceName::Pages => page_candidates(input, facts, whole),
        SourceName::Connections => connection_candidates(input, facts),
        SourceName::Commands => {
            let mut commands = command_candidates(input);
            commands.sort_by(|one, other| compare(&one.name, &other.name));
            commands
        }
        SourceName::SavedQueries => saved_query_candidates(input, facts),
        // Keys come from their own scan (`palette.find-keys`).
        SourceName::Keys => Vec::new(),
    }
}

/// Two candidates that show the same thing are one row, which keeps the kind of the tab when a tab is open.
fn one_row_each(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let tab_keys: BTreeSet<String> = candidates
        .iter()
        .filter(|each| each.kind == CandidateKind::Tab)
        .filter_map(|each| each.same_key.clone())
        .collect();
    let mut seen = BTreeSet::new();
    candidates
        .into_iter()
        .filter(|each| {
            if each.kind != CandidateKind::Tab && each.same_key.as_ref().is_some_and(|key| tab_keys.contains(key)) {
                return false;
            }
            seen.insert(each.id.clone())
        })
        .collect()
}

/// The sources to look in, the terms, and the candidates of each source, for the text typed.
#[must_use]
pub fn sources(typed: &str, input: SourcesInput<'_>) -> Looked {
    if js_trim(typed).is_empty() {
        return Looked::NothingTyped;
    }
    let (prefix, terms) = read_text(typed);
    let looked: Vec<SourceName> = prefix.map_or_else(|| EVERY_SOURCE.to_vec(), |prefix| vec![prefix]);
    let whole = prefix.is_some() && terms.is_empty();
    let facts = facts_of(input.state);
    let candidates =
        one_row_each(looked.iter().flat_map(|source| candidates_of(input, &facts, *source, whole)).collect());
    Looked::Look {
        sources: looked,
        terms,
        candidates: if whole { candidates.into_iter().take(MOST_LISTED).collect() } else { candidates },
        whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::open::{GoToInput, view};
    use crate::palette::testing::{
        PaletteHarness, cache_local, keys, knowledge_of, local, named, orders, staging, users,
    };

    fn shop_names() -> Vec<CollectionName> {
        vec![
            named("shop", "orders", CollectionNameKind::Collection),
            named("shop", "order_items", CollectionNameKind::Collection),
            named("shop", "users", CollectionNameKind::Collection),
            named("crm", "orders", CollectionNameKind::Collection),
        ]
    }

    /// Local connected and current, Staging not connected.
    fn with_local() -> PaletteHarness {
        let mut h = PaletteHarness::new();
        h.connect(&local().saved.id);
        h.make_current(&local().saved.id);
        h
    }

    /// The candidates of the text, with the names of Local and of Staging known.
    fn look(h: &PaletteHarness, typed: &str) -> Vec<Candidate> {
        let state = &h.tabs.state;
        let knowledge = knowledge_of(
            state,
            &[
                (local().saved.id, shop_names()),
                (staging().saved.id, vec![named("shop", "orders", CollectionNameKind::Collection)]),
            ],
        );
        match sources(typed, SourcesInput { state, knowledge: &knowledge }) {
            Looked::Look { candidates, .. } => candidates,
            Looked::NothingTyped => panic!("Something was typed."),
        }
    }

    mod palette_sources {
        use super::*;

        #[test]
        fn lists_every_saved_connection_by_folder_and_nothing_else() {
            let listed: Vec<(CandidateKind, String, String)> =
                look(&with_local(), "@").into_iter().map(|each| (each.kind, each.name, each.context)).collect();
            let expected = [("Local", "MongoDB"), ("Cache local", "Redis"), ("Staging", "Dev · MongoDB")]
                .map(|(name, context)| (CandidateKind::Connection, name.to_owned(), context.to_owned()));
            assert_eq!(listed, expected);
        }

        #[test]
        fn zoom_lists_zoom_in_zoom_out_and_reset_zoom_and_no_collection_named_zoom() {
            let mut h = with_local();
            // At 100% Reset zoom is not offered (window.zoom): the window is zoomed first.
            let settings = &mut h.tabs.state.settings;
            settings.stored = std::mem::take(&mut settings.stored).with("datardo.window.zoom", serde_json::json!(110));
            let state = &h.tabs.state;
            let knowledge =
                knowledge_of(state, &[(local().saved.id, vec![named("shop", "zoom", CollectionNameKind::Collection)])]);
            let shown = view(GoToInput { state, knowledge: &knowledge, typed: ">zoom", keys: None });
            let rows: Vec<(CandidateKind, &str)> = shown
                .sections
                .iter()
                .flat_map(|section| &section.rows)
                .map(|row| (row.kind, row.name.as_str()))
                .collect();
            assert_eq!(
                rows,
                [
                    (CandidateKind::Command, "Zoom in"),
                    (CandidateKind::Command, "Zoom out"),
                    (CandidateKind::Command, "Reset zoom"),
                ]
            );
        }

        #[test]
        fn ord_lists_orders_of_local_which_is_connected_and_nothing_of_staging_which_is_not() {
            let contexts: Vec<String> = look(&with_local(), "ord")
                .into_iter()
                .filter(|each| each.source == SourceName::Collections)
                .map(|each| each.context)
                .collect();
            assert!(contexts.iter().any(|context| context == "Local / shop"));
            assert!(!contexts.iter().any(|context| context.starts_with("Staging")));
        }

        #[test]
        fn with_orders_of_local_open_in_a_tab_ord_lists_orders_of_local_once_as_a_tab() {
            let mut h = with_local();
            h.open(&orders());
            let state = &h.tabs.state;
            let knowledge = knowledge_of(state, &[(local().saved.id, shop_names())]);
            let shown = view(GoToInput { state, knowledge: &knowledge, typed: "ord", keys: None });
            let of_shop: Vec<(CandidateKind, &str)> = shown
                .sections
                .iter()
                .flat_map(|section| &section.rows)
                .filter(|row| row.name.starts_with("orders") && !row.context.contains("crm"))
                .map(|row| (row.kind, row.right.as_str()))
                .collect();
            assert_eq!(of_shop, [(CandidateKind::Tab, "tab")]);
        }

        #[test]
        fn mon_lists_the_monitor_page_of_each_connected_mongodb_connection() {
            let mut h = with_local();
            h.connect(&staging().saved.id);
            h.connect(&cache_local().saved.id);
            let contexts: Vec<String> =
                look(&h, "/mon").into_iter().filter(|each| each.name == "Monitor").map(|each| each.context).collect();
            assert_eq!(contexts, ["Local", "Staging"]);
        }

        #[test]
        fn alone_shows_type_part_of_a_key_s_name_and_asks_for_no_key() {
            let h = with_local();
            let state = &h.tabs.state;
            let shown = view(GoToInput { state, knowledge: &knowledge_of(state, &[]), typed: ":", keys: None });
            assert_eq!(shown.message.as_deref(), Some("Type part of a key's name."));
            assert_eq!(shown.keys, None);
        }

        #[test]
        fn lists_the_open_tabs_in_the_order_of_the_strip_with_the_name_of_each_one_s_connection() {
            let mut h = with_local();
            h.open(&orders());
            h.open(&keys(0, None));
            h.open(&users());
            let listed: Vec<(String, String)> =
                look(&h, "=").into_iter().map(|each| (each.name, each.context)).collect();
            let expected = [("orders", "Local"), ("users", "Local"), ("Keys", "Cache local")]
                .map(|(name, context)| (name.to_owned(), context.to_owned()));
            assert_eq!(listed, expected);
        }
    }
}
