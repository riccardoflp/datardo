//! Ported from `src/features/key/show.ts`
//! Feature: key.show
//!
//! The page of a keys tab: the keys of one database, or of one namespace of it, in a table that fills a page of the
//! scan at a time, with the pattern field, the type filter, **Scan more**, **Refresh**, **New key** and **More**.

use super::format_expiry::expiry_cell_text;
use super::pattern::{KeyPattern, PatternInput, pattern};
use super::scan::ScanState;
use super::select::{KeySelection, selected_in_order};
use super::sort::{KeySort, SortableRow, sorted_keys};
use super::text;
use super::types::{
    KeyName, KeyType, TypeFilter, args_of, database_at, database_name, hex_of, name_text, needs, place_of,
    separator_of, type_label,
};
use crate::connection::overview::size_text;
use crate::nav::types::app_plan;
use crate::tab::open::same_tab;
use datardo_shared::feature::{Answers, AppStep, Context, Decided, OperationFeature, Outcome, Step, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::tabs::TabShows;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;

/// What `key.details` read of a key, kept for the tab until **Refresh**.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ReadDetails {
    /// The date of expiry; `None` for a persistent key.
    pub expires_at: Option<f64>,
    /// The bytes `MEMORY USAGE` answered.
    pub size: Option<f64>,
    /// Whether the key is gone.
    pub gone: Option<bool>,
    /// Read before the scan started again: still shown, and read again once its row is on screen.
    pub stale: Option<bool>,
}

/// The last scan: what was typed, the pattern it gave, and the type.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LastScan {
    /// What was typed.
    pub typed: String,
    /// The pattern it gave.
    pub pattern: KeyPattern,
    /// The type.
    pub type_: TypeFilter,
}

/// A scan as the table draws it: its rows and what it was asked with.
#[derive(Clone, PartialEq, Debug)]
pub struct ShownScan {
    /// The scan.
    pub scan: ScanState,
    /// What it was asked with.
    pub last: LastScan,
}

/// The connection of the page, and how it is now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PageConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Whether it is connected.
    pub connected: bool,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct KeysPageState {
    /// The connection.
    pub connection: PageConnection,
    /// The database.
    pub database: u32,
    /// The namespace, with its separator.
    pub namespace: Option<String>,
    /// What the pattern field holds now: nothing is sent until `Enter`.
    pub field: String,
    /// The last scan.
    pub last: LastScan,
    /// The scan so far; absent until the first reply.
    pub scan: Option<ScanState>,
    /// The scan before, still drawn while the new one has not given its first page: nothing blanks meanwhile.
    pub previous: Option<ShownScan>,
    /// The server's message when the scan failed.
    pub error: Option<String>,
    /// What `key.details` read, by name in hexadecimal.
    pub details: BTreeMap<String, ReadDetails>,
    /// The server refused `MEMORY USAGE`: every size is `—`.
    pub sizes_refused: bool,
    /// The sort; scan order when `None`.
    pub sort: Option<KeySort>,
    /// The keys selected.
    pub selection: KeySelection,
    /// The time, in milliseconds since 1970.
    pub now: f64,
}

/// The pattern a tab starts with: the namespace's (`orders:*`), or an empty field for a database.
#[must_use]
pub fn starting_field(namespace: Option<&str>) -> String {
    namespace.map_or_else(String::new, |namespace| {
        pattern(&PatternInput::Namespace { namespace: namespace.to_owned() }).pattern
    })
}

/// The last scan of a tab that starts: its field as the pattern, **All types** unless the tab kept another.
#[must_use]
pub fn starting_scan(namespace: Option<&str>, type_: TypeFilter) -> LastScan {
    let typed = starting_field(namespace);
    LastScan { pattern: pattern(&PatternInput::Typed { text: typed.clone() }), typed, type_ }
}

/// The arguments of `key.scan` for the scan of the page from a cursor: `0` for a new scan.
#[must_use]
pub fn scan_args_of(state: &KeysPageState, cursor: &str) -> Json {
    let mut args = json!({
        "connection": state.connection.id.as_str(),
        "database": state.database,
        "pattern": state.last.pattern.pattern,
        "type": state.last.type_.as_str(),
        "cursor": cursor,
    });
    if state.last.pattern.plain
        && cursor == "0"
        && let Some(fields) = args.as_object_mut()
    {
        fields.insert("plain".to_owned(), Json::String(state.last.typed.clone()));
    }
    args
}

/// A row of the table, as it is drawn.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct KeyRow {
    /// The name in hexadecimal.
    pub id: String,
    /// The name.
    pub name: KeyName,
    /// The name as text.
    pub key: String,
    /// The type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The expiry.
    pub expiry: String,
    /// The size.
    pub size: String,
    /// Whether it is gone.
    pub gone: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether `key.details` read it since the scan started: a row not read is read once it is on screen.
    pub read: bool,
}

/// The scan the table is drawn from: while a new scan has not given its first page, the scan before.
fn drawn_of(state: &KeysPageState) -> Option<&ScanState> {
    match (&state.scan, &state.previous) {
        (None, Some(previous)) => Some(&previous.scan),
        _ => state.scan.as_ref(),
    }
}

fn row_of(state: &KeysPageState, name: &KeyName, type_: Option<&KeyType>, row_gone: bool) -> KeyRow {
    let id = hex_of(name.as_slice());
    let read = state.details.get(&id);
    let gone = row_gone || read.is_some_and(|read| read.gone == Some(true));
    let dash = text::expiry::NONE;
    KeyRow {
        name: name.clone(),
        key: name_text(name.as_slice()),
        type_: if gone { dash.to_owned() } else { type_.map_or_else(String::new, |type_| type_label(type_)) },
        expiry: if gone {
            dash.to_owned()
        } else {
            read.map_or_else(String::new, |read| expiry_cell_text(read.expires_at, state.now))
        },
        size: if gone || state.sizes_refused {
            dash.to_owned()
        } else {
            read.and_then(|read| read.size).map_or_else(String::new, size_text)
        },
        gone,
        selected: !gone && state.selection.keys.contains(&id),
        read: read.is_some_and(|read| read.stale != Some(true)),
        id,
    }
}

fn sorted_rows(state: &KeysPageState, scan: Option<&ScanState>) -> Vec<KeyRow> {
    let loaded: Vec<SortableRow> = scan
        .map(|scan| scan.rows.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|row| {
            let read = state.details.get(&hex_of(row.name.as_slice()));
            SortableRow {
                name: row.name.clone(),
                type_: row.type_.clone(),
                expires_at: read.map(|read| read.expires_at),
                size: read.and_then(|read| read.size),
                gone: Some(row.gone == Some(true) || read.is_some_and(|read| read.gone == Some(true))),
            }
        })
        .collect();
    let sorted = match state.sort {
        None => loaded,
        Some(sort) => sorted_keys(&loaded, Some(sort.column), sort.direction),
    };
    sorted.iter().map(|row| row_of(state, &row.name, row.type_.as_ref(), row.gone == Some(true))).collect()
}

/// The selected keys of the page, in the order of the table.
#[must_use]
pub fn selected_keys(state: &KeysPageState) -> Vec<KeyName> {
    let rows: Vec<KeyName> = sorted_rows(state, drawn_of(state)).into_iter().map(|row| row.name).collect();
    selected_in_order(&state.selection, &rows)
}

/// The step that opens the keys tab of a database or a namespace, or makes the one open active as it is.
fn open_step(context: &Context, shows: &TabShows, database: u32, connection: &str) -> AppStep {
    let open = same_tab(&context.state, shows);
    let database = database_name(database);
    match open {
        None => AppStep {
            text: text::show::step(&database, connection),
            on_failure: None,
            group: None,
            action: "tab.open".to_owned(),
            args: json!({ "shows": to_json(shows), "background": false }),
        },
        Some(open) => AppStep {
            text: text::show::activate(&database, connection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": open.id }),
        },
    }
}

/// Feature: key.show. Opening the keys tab of `args.database` (or of the database of the target, `db0` for a
/// connection), of `args.namespace` when one is given; no step on the deployment. While the connection is not
/// connected the page offers **Connect**.
///
/// # Errors
/// When it was not started on a Redis connection, or the setting of the separator is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(needs("key.show needs a Redis connection."));
    };
    let args: &JsonObject = args_of(answers);
    let database = database_at(args, "database").unwrap_or(place.database);
    let shows = TabShows::Keys {
        connection: place.connection_id().clone(),
        database,
        namespace: place.namespace.clone(),
        separator: separator_of(context)?,
    };
    let step = open_step(context, &shows, database, &place.connection.saved.name);
    Ok(run(app_plan(text::show::TITLE, vec![Step::App(step)], vec![])))
}

/// `key.show`, as the runner starts it: from the rail, Go to, a database of the scope bar.
pub const OPEN: OperationFeature = OperationFeature { id: "key.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::scan::request;
    use crate::key::select::no_selection;
    use crate::key::testing::{answers, cache, connected, key_context, key_context_in, on_database, plan_of, sent};
    use crate::key::types::KnownType;
    use datardo_shared::target::Target;

    const NOW: f64 = 1_763_400_000_000.0;

    /// A keys page of db0 of Cache local, connected, with nothing scanned yet.
    fn page() -> KeysPageState {
        let cache = cache();
        KeysPageState {
            connection: PageConnection {
                id: cache.saved.id.clone(),
                name: cache.saved.name.clone(),
                read_only: false,
                connected: true,
            },
            database: 0,
            namespace: None,
            field: String::new(),
            last: starting_scan(None, TypeFilter::All),
            scan: None,
            previous: None,
            error: None,
            details: BTreeMap::new(),
            sizes_refused: false,
            sort: None,
            selection: no_selection(),
            now: NOW,
        }
    }

    fn first_command(state: &KeysPageState) -> String {
        let read = request(&key_context("key.scan", on_database(0)), &scan_args_of(state, "0")).unwrap();
        sent(&read).remove(0)
    }

    fn typed(text: &str) -> LastScan {
        LastScan {
            typed: text.to_owned(),
            pattern: pattern(&PatternInput::Typed { text: text.to_owned() }),
            type_: TypeFilter::All,
        }
    }

    mod key_show {
        use super::*;

        #[test]
        fn opens_db0_with_all_types_and_first_sends_scan_0_count_500() {
            let state = page();
            assert_eq!(first_command(&state), "SCAN 0 COUNT 500");
        }

        #[test]
        fn opens_the_namespace_orders_with_the_pattern_orders() {
            assert_eq!(starting_field(Some("orders:")), "orders:*");
            let state = KeysPageState {
                namespace: Some("orders:".to_owned()),
                field: "orders:*".to_owned(),
                last: starting_scan(Some("orders:"), TypeFilter::All),
                ..page()
            };
            assert_eq!(first_command(&state), "SCAN 0 MATCH orders:* COUNT 500");
        }

        #[test]
        fn scans_with_match_orders_after_orders_and_enter() {
            let state = KeysPageState { field: "orders".to_owned(), last: typed("orders"), ..page() };
            assert_eq!(first_command(&state), "SCAN 0 MATCH *orders* COUNT 500");
        }

        #[test]
        fn sends_nothing_while_typing_the_scan_is_that_of_the_last_enter() {
            let state = KeysPageState { field: "ord".to_owned(), ..page() };
            assert_match(&scan_args_of(&state, "0"), &json!({ "pattern": "*" }));
        }

        #[test]
        fn scans_again_from_cursor_0_with_type_hash_when_hash_is_chosen() {
            let state = KeysPageState {
                last: LastScan { type_: TypeFilter::Of(KnownType::Hash), ..starting_scan(None, TypeFilter::All) },
                ..page()
            };
            assert_eq!(first_command(&state), "SCAN 0 TYPE hash COUNT 500");
        }

        #[test]
        fn search_in_the_rail_opens_the_keys_tab_of_the_database_it_names_and_makes_it_active_when_it_is_open() {
            let from_rail = key_context("key.show", Target::Connection { connection: cache().saved.id });
            let outcome = plan(
                &from_rail,
                &answers(json!({ "args": { "connection": "c-cache", "database": 3, "focus": "pattern" } })),
            )
            .unwrap();
            assert_json(
                &plan_of(&outcome).steps,
                &json!([{
                    "kind": "app",
                    "action": "tab.open",
                    "args": {
                        "shows": { "kind": "keys", "connection": "c-cache", "database": 3, "separator": ":" },
                        "background": false,
                    },
                    "text": "open the keys tab of db3 on Cache local",
                }]),
            );
            let shown = TabShows::Keys {
                connection: cache().saved.id,
                database: 3,
                namespace: None,
                separator: ":".to_owned(),
            };
            let with_tab = key_context_in("key.show", on_database(3), connected(&cache(), "7.4.1", vec![shown]));
            let steps = plan_of(&plan(&with_tab, &Answers::new()).unwrap()).steps;
            assert_eq!(steps.len(), 1);
            assert_match(&steps[0], &json!({ "kind": "app", "action": "tab.activate", "args": { "tab": "t1" } }));
        }

        #[test]
        fn a_level_of_the_path_opens_the_keys_tab_of_that_namespace() {
            let outcome =
                plan(&key_context("key.show", on_database(0)), &answers(json!({ "args": { "namespace": "orders:" } })))
                    .unwrap();
            let steps = plan_of(&outcome).steps;
            assert_eq!(steps.len(), 1);
            assert_match(
                &steps[0],
                &json!({
                    "action": "tab.open",
                    "args": {
                        "shows": {
                            "kind": "keys", "connection": "c-cache", "database": 0, "separator": ":", "namespace": "orders:",
                        },
                        "background": false,
                    },
                }),
            );
        }
    }
}
