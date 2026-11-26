//! Ported from `src/features/key/show.ts`
//! Feature: key.show
//!
//! The page of a keys tab: the keys of one database, or of one namespace of it, in a table that fills a page of the
//! scan at a time, with the pattern field, the type filter, **Scan more**, **Refresh**, **New key** and **More**.

use super::format_expiry::expiry_cell_text;
use super::pattern::{KeyPattern, PatternInput, pattern};
use super::scan::{MOST_KEYS, ScanEnded, ScanState, scanned_about};
use super::select::{KeySelection, selected_in_order};
use super::sort::{KeySort, SortColumn, SortableRow, header_sorts, sort_notice, sorted_keys};
use super::text;
use super::types::{
    KeyName, KeyType, KnownType, TypeFilter, args_of, database_at, database_name, hex_of, name_text, needs, place_of,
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

/// A control of the page, the feature it starts and its identifier; none for a control of another area's feature
/// whose card does not list the place yet (**Pin** in the menu of a row, **Connect** on the page).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PageControl {
    /// Its text.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// The identifier of its control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// Whether it can be clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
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

/// What the table shows in place of rows, or `rows`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TableState {
    /// The connection is not connected.
    NotConnected {
        /// **Connect**.
        connect: PageControl,
    },
    /// The first page is read.
    Loading,
    /// The rows.
    Rows,
    /// The database has no keys.
    EmptyDatabase {
        /// What it says.
        text: String,
        /// **New key** and **Import keys…**, when the connection may write.
        actions: Vec<PageControl>,
    },
    /// No key matches.
    NoMatch {
        /// What it says.
        text: String,
    },
    /// No key found yet.
    NoneYet {
        /// What it says.
        text: String,
        /// **Scan more**.
        #[serde(rename = "scanMore")]
        scan_more: PageControl,
    },
    /// The scan failed.
    Error {
        /// The server's message.
        text: String,
        /// **Retry**.
        retry: PageControl,
    },
}

/// The pattern field of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FieldView {
    /// Its placeholder.
    pub placeholder: String,
    /// What it holds.
    pub value: String,
    /// The pattern sent, shown at its right end, when the text was plain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<String>,
    /// The identifier of its control.
    pub element: String,
}

/// A choice of the type filter.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TypeOption {
    /// The filter.
    pub value: TypeFilter,
    /// Its label.
    pub label: String,
}

/// The type filter of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TypeView {
    /// The filter.
    pub value: TypeFilter,
    /// Its choices.
    pub options: Vec<TypeOption>,
    /// The identifier of its control.
    pub element: String,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolbarView {
    /// The pattern field.
    pub field: FieldView,
    /// The type filter.
    #[serde(rename = "type")]
    pub type_: TypeView,
    /// **Scan more**.
    pub scan_more: PageControl,
    /// **Refresh**.
    pub refresh: PageControl,
    /// **New key**, on a connection that may write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_key: Option<PageControl>,
    /// The entries of **More**.
    pub more: Vec<PageControl>,
    /// What it says of a sort among the keys loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// A column of the table.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ColumnView {
    /// The column.
    pub column: SortColumn,
    /// Its head.
    pub label: String,
    /// The sort, when the rows are sorted by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sorted: Option<KeySort>,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// The page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysPageView {
    /// The toolbar.
    pub toolbar: ToolbarView,
    /// The columns.
    pub columns: Vec<ColumnView>,
    /// The rows.
    pub rows: Vec<KeyRow>,
    /// What the table shows.
    pub table: TableState,
    /// A new scan has not given its first page yet: the table still shows the scan before.
    pub busy: bool,
    /// What the status line counts.
    pub count: String,
    /// The entries of the context menu of a row, for one key.
    pub row_menu: Vec<PageControl>,
}

fn control(label: &str, feature: &str, element: Option<&str>) -> PageControl {
    PageControl {
        label: label.to_owned(),
        feature: feature.to_owned(),
        element: element.map(str::to_owned),
        enabled: None,
        tooltip: None,
    }
}

/// The scan and what it was asked with, as the table and the count are drawn: while a new scan has not given its
/// first page, the scan before with what it was asked; the toolbar shows what is asked now.
struct Drawn<'a> {
    scan: Option<&'a ScanState>,
    last: &'a LastScan,
}

fn drawn_of(state: &KeysPageState) -> Drawn<'_> {
    match (&state.scan, &state.previous) {
        (None, Some(previous)) => Drawn { scan: Some(&previous.scan), last: &previous.last },
        _ => Drawn { scan: state.scan.as_ref(), last: &state.last },
    }
}

/// Whether a new scan has not given its first page yet, and the table still shows the scan before.
fn busy_of(state: &KeysPageState) -> bool {
    state.scan.is_none() && state.previous.is_some() && state.error.is_none()
}

fn scan_more_control(scan: Option<&ScanState>, element: &str) -> PageControl {
    let ended = scan.and_then(|scan| scan.ended);
    let complete = ended == Some(ScanEnded::Complete);
    let full = scan.map_or(0, |scan| scan.rows.len()) >= MOST_KEYS;
    let tooltip = if complete {
        Some(text::show::EVERY_KEY.to_owned())
    } else if full {
        Some(text::show::MOST_LOADED.to_owned())
    } else {
        None
    };
    PageControl {
        enabled: Some(ended == Some(ScanEnded::Stopped) && !full),
        tooltip,
        ..control(text::show::SCAN_MORE, "key.scan", Some(element))
    }
}

fn more_controls(read_only: bool) -> Vec<PageControl> {
    let export_keys = control(text::show::EXPORT_KEYS, "key.export", Some("key.export@toolbar"));
    if read_only {
        vec![export_keys]
    } else {
        vec![
            control(text::show::DELETE_BY_PATTERN, "key.delete-by-pattern", Some("key.delete-by-pattern@toolbar")),
            export_keys,
            control(text::show::IMPORT_KEYS, "key.import", Some("key.import@toolbar")),
        ]
    }
}

/// The context menu of a row, in order; without the entries of a write on a read-only connection.
#[must_use]
pub fn row_menu(read_only: bool, has_expiry: bool) -> Vec<PageControl> {
    use text::show::menu;
    let entries = [
        Some(control(menu::OPEN, "key.open", Some("key.open@row-menu"))),
        (!read_only).then(|| control(menu::RENAME, "key.rename", Some("key.rename@row-menu"))),
        (!read_only).then(|| control(menu::COPY, "key.copy", Some("key.copy@row-menu"))),
        (!read_only).then(|| control(menu::SET_EXPIRY, "key.set-expiry", Some("key.set-expiry@row-menu"))),
        (!read_only && has_expiry).then(|| control(menu::PERSIST, "key.persist", Some("key.persist@row-menu"))),
        Some(control(menu::COPY_NAME, "key.copy-name", Some("key.copy-name@row-menu"))),
        Some(control(menu::EXPORT, "key.export", Some("key.export@row-menu"))),
        Some(control(menu::PIN, "nav.pin", None)),
        (!read_only).then(|| control(menu::DELETE, "key.delete", Some("key.delete@row-menu"))),
    ];
    entries.into_iter().flatten().collect()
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

fn table_state(state: &KeysPageState, drawn: &Drawn<'_>, rows: usize, busy: bool) -> TableState {
    if !state.connection.connected {
        return TableState::NotConnected { connect: control(text::show::CONNECT, "connection.connect", None) };
    }
    if let Some(error) = &state.error {
        return TableState::Error {
            text: error.clone(),
            retry: control(text::show::RETRY, "key.scan", Some("key.scan@empty-state")),
        };
    }
    let Some(scan) = drawn.scan else {
        return TableState::Loading;
    };
    if rows > 0 {
        return TableState::Rows;
    }
    if scan.total == Some(0.0) {
        let actions = if state.connection.read_only {
            vec![]
        } else {
            vec![
                control(text::show::NEW_KEY, "key.new", Some("key.new@empty-state")),
                control(text::show::IMPORT_KEYS, "key.import", Some("key.import@empty-state")),
            ]
        };
        return TableState::EmptyDatabase { text: text::show::empty_database(&database_name(state.database)), actions };
    }
    if scan.ended == Some(ScanEnded::Complete) {
        let shown = &drawn.last.pattern.pattern;
        return TableState::NoMatch {
            text: match drawn.last.type_ {
                TypeFilter::All => text::show::no_match(shown),
                TypeFilter::Of(type_) => text::show::no_match_of_type(&type_label(type_.as_str()), shown),
            },
        };
    }
    let scan_more = scan_more_control(Some(scan), "key.scan@empty-state");
    TableState::NoneYet {
        text: text::show::none_yet(scanned_about(scan), scan.total.unwrap_or(0.0)),
        scan_more: if busy { PageControl { enabled: Some(false), ..scan_more } } else { scan_more },
    }
}

/// What the status line counts: **500 of 1,204,331 keys**, **1,204 keys**, **37 keys found · about …**, **37 of …**.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn count_text(asked: &KeysPageState) -> String {
    let drawn = drawn_of(asked);
    let Some(scan) = drawn.scan else {
        return String::new();
    };
    let loaded = scan.rows.len() as f64;
    let total = scan.total.unwrap_or(loaded);
    let complete = scan.ended == Some(ScanEnded::Complete);
    let filtered = drawn.last.pattern.pattern != "*" || drawn.last.type_ != TypeFilter::All;
    match (filtered, complete) {
        (false, true) => text::show::count_complete(loaded),
        (false, false) => text::show::count_incomplete(loaded, total),
        (true, true) => text::show::found_complete(loaded, total),
        (true, false) => text::show::found_incomplete(loaded, scanned_about(scan), total),
    }
}

fn column_label(column: SortColumn) -> &'static str {
    match column {
        SortColumn::Key => text::show::columns::KEY,
        SortColumn::Type => text::show::columns::TYPE,
        SortColumn::Expiry => text::show::columns::EXPIRY,
        SortColumn::Size => text::show::columns::SIZE,
    }
}

/// Feature: key.show — the toolbar, the table and what the status line counts, in each state of the page.
#[must_use]
pub fn view(state: &KeysPageState) -> KeysPageView {
    let read_only = state.connection.read_only;
    let drawn = drawn_of(state);
    let busy = busy_of(state);
    let rows = sorted_rows(state, drawn.scan);
    let loaded = drawn.scan.map_or(0, |scan| scan.rows.len());
    let notice = sort_notice(state.sort, loaded, drawn.scan.and_then(|scan| scan.ended) == Some(ScanEnded::Complete));
    let sent =
        (state.last.pattern.plain && state.field == state.last.typed).then(|| state.last.pattern.pattern.clone());
    let mut options = vec![TypeOption { value: TypeFilter::All, label: text::ALL_TYPES.to_owned() }];
    options.extend(
        KnownType::ALL
            .into_iter()
            .map(|type_| TypeOption { value: TypeFilter::Of(type_), label: type_label(type_.as_str()) }),
    );
    let columns = [SortColumn::Key, SortColumn::Type, SortColumn::Expiry, SortColumn::Size]
        .into_iter()
        .map(|column| {
            let sorts = header_sorts(column, loaded);
            ColumnView {
                column,
                label: column_label(column).to_owned(),
                sorted: state.sort.filter(|sort| sort.column == column),
                tooltip: match sorts.tooltip {
                    Some(tooltip) => Some(tooltip),
                    None if column == SortColumn::Size && state.sizes_refused => {
                        Some(text::details::NO_SIZE.to_owned())
                    }
                    None => None,
                },
            }
        })
        .collect();
    let table = table_state(state, &drawn, rows.len(), busy);
    KeysPageView {
        toolbar: ToolbarView {
            field: FieldView {
                placeholder: text::show::PLACEHOLDER.to_owned(),
                value: state.field.clone(),
                sent,
                element: "key.scan@toolbar".to_owned(),
            },
            type_: TypeView { value: state.last.type_, options, element: "key.scan@toolbar".to_owned() },
            scan_more: scan_more_control(state.scan.as_ref(), "key.scan@toolbar"),
            refresh: control(text::show::REFRESH, "key.refresh", Some("key.refresh@toolbar")),
            new_key: (!read_only).then(|| control(text::show::NEW_KEY, "key.new", Some("key.new@toolbar"))),
            more: more_controls(read_only),
            notice,
        },
        columns,
        rows,
        table,
        busy,
        count: count_text(state),
        row_menu: row_menu(read_only, true),
    }
}

/// The selected keys of the page, in the order of the table.
#[must_use]
pub fn selected_keys(state: &KeysPageState) -> Vec<KeyName> {
    let rows: Vec<KeyName> = sorted_rows(state, drawn_of(state).scan).into_iter().map(|row| row.name).collect();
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
    use crate::key::scan::{ScanRow, ScanRun, request};
    use crate::key::select::no_selection;
    use crate::key::testing::{
        answers, cache, connected, key_context, key_context_in, name, on_database, plan_of, sent,
    };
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

    fn scan_of(names: &[String], ended: Option<ScanEnded>, total: Option<usize>) -> ScanState {
        #[allow(clippy::cast_precision_loss)]
        let total = total.unwrap_or(names.len()) as f64;
        ScanState {
            rows: names
                .iter()
                .map(|each| ScanRow { name: name(each), type_: Some("string".to_owned()), gone: None })
                .collect(),
            cursor: if ended == Some(ScanEnded::Complete) { "0" } else { "99" }.to_owned(),
            total: Some(total),
            calls: 1,
            run: ScanRun { calls: 1, found: names.len() },
            ended,
        }
    }

    fn names(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("k{index}")).collect()
    }

    fn texts(names: &[&str]) -> Vec<String> {
        names.iter().map(|each| (*each).to_owned()).collect()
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
        fn opens_db0_with_an_empty_pattern_field_and_all_types_and_first_sends_scan_0_count_500() {
            let state = page();
            assert_eq!(view(&state).toolbar.field.value, "");
            assert_eq!(view(&state).toolbar.type_.value, TypeFilter::All);
            assert_eq!(first_command(&state), "SCAN 0 COUNT 500");
        }

        #[test]
        fn opens_the_namespace_orders_with_the_pattern_field_orders() {
            assert_eq!(starting_field(Some("orders:")), "orders:*");
            let state = KeysPageState {
                namespace: Some("orders:".to_owned()),
                field: "orders:*".to_owned(),
                last: starting_scan(Some("orders:"), TypeFilter::All),
                ..page()
            };
            assert_eq!(view(&state).toolbar.field.value, "orders:*");
            assert_eq!(first_command(&state), "SCAN 0 MATCH orders:* COUNT 500");
        }

        #[test]
        fn shows_orders_at_the_right_end_of_the_field_after_orders_and_enter_and_scans_with_match_orders() {
            let state = KeysPageState { field: "orders".to_owned(), last: typed("orders"), ..page() };
            assert_eq!(view(&state).toolbar.field.sent.as_deref(), Some("*orders*"));
            assert_eq!(first_command(&state), "SCAN 0 MATCH *orders* COUNT 500");
        }

        #[test]
        fn sends_nothing_while_typing_the_scan_is_that_of_the_last_enter() {
            let state = KeysPageState { field: "ord".to_owned(), ..page() };
            assert_match(&scan_args_of(&state, "0"), &json!({ "pattern": "*" }));
            assert_eq!(view(&state).toolbar.field.sent, None);
        }

        #[test]
        fn scans_again_from_cursor_0_with_type_hash_when_hash_is_chosen() {
            let state = KeysPageState {
                last: LastScan { type_: TypeFilter::Of(KnownType::Hash), ..starting_scan(None, TypeFilter::All) },
                ..page()
            };
            assert_eq!(first_command(&state), "SCAN 0 TYPE hash COUNT 500");
            assert_eq!(
                view(&state).toolbar.type_.options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>(),
                ["All types", "String", "Hash", "List", "Set", "Sorted set", "Stream"]
            );
        }

        #[test]
        fn shows_120_rows_of_a_database_of_120_keys_120_keys_on_the_status_line_and_scan_more_disabled() {
            let shown =
                view(&KeysPageState { scan: Some(scan_of(&names(120), Some(ScanEnded::Complete), None)), ..page() });
            assert_eq!(shown.rows.len(), 120);
            assert_eq!(shown.count, "120 keys");
            assert_match(&shown.toolbar.scan_more, &json!({ "enabled": false, "tooltip": "Every key was scanned." }));
        }

        #[test]
        fn shows_the_type_rejson_rl_as_it_is() {
            let scan = ScanState {
                rows: vec![ScanRow { name: name("doc"), type_: Some("ReJSON-RL".to_owned()), gone: None }],
                ..scan_of(&[], Some(ScanEnded::Complete), Some(1))
            };
            assert_eq!(view(&KeysPageState { scan: Some(scan), ..page() }).rows[0].type_, "ReJSON-RL");
        }

        #[test]
        fn says_db0_has_no_keys_on_an_empty_database_and_offers_new_key() {
            let table =
                view(&KeysPageState { scan: Some(scan_of(&[], Some(ScanEnded::Complete), Some(0))), ..page() }).table;
            assert_match(&table, &json!({ "kind": "empty-database", "text": "db0 has no keys." }));
            let TableState::EmptyDatabase { actions, .. } = table else { panic!("Expected an empty database.") };
            assert_eq!(
                actions.iter().map(|each| each.element.as_deref()).collect::<Vec<_>>(),
                [Some("key.new@empty-state"), Some("key.import@empty-state")]
            );
        }

        #[test]
        fn has_no_new_key_on_a_read_only_connection_nor_rename_and_delete_key_in_the_menu_of_a_row() {
            let read_only =
                KeysPageState { connection: PageConnection { read_only: true, ..page().connection }, ..page() };
            let shown = view(&read_only);
            assert_eq!(shown.toolbar.new_key, None);
            assert_eq!(shown.toolbar.more.iter().map(|each| each.label.as_str()).collect::<Vec<_>>(), ["Export keys…"]);
            assert_eq!(
                shown.row_menu.iter().map(|each| each.label.as_str()).collect::<Vec<_>>(),
                ["Open", "Copy name", "Export…", "Pin"]
            );
            assert_eq!(
                view(&page()).row_menu.iter().map(|each| each.label.as_str()).collect::<Vec<_>>(),
                [
                    "Open",
                    "Rename…",
                    "Copy to…",
                    "Set expiry…",
                    "Make persistent",
                    "Copy name",
                    "Export…",
                    "Pin",
                    "Delete key…"
                ]
            );
        }

        #[test]
        fn disables_scan_more_with_100_000_keys_loaded() {
            let shown = view(&KeysPageState {
                scan: Some(scan_of(&names(100_000), Some(ScanEnded::Stopped), Some(1_204_331))),
                ..page()
            });
            assert_match(
                &shown.toolbar.scan_more,
                &json!({ "enabled": false, "tooltip": "100,000 keys loaded: narrow the pattern to see others." }),
            );
        }

        #[test]
        fn counts_on_the_status_line_as_the_scan_goes() {
            let stopped = scan_of(&names(500), Some(ScanEnded::Stopped), Some(1_204_331));
            assert_eq!(view(&KeysPageState { scan: Some(stopped), ..page() }).count, "500 of 1,204,331 keys");
            let filtered = KeysPageState {
                last: starting_scan(Some("orders:"), TypeFilter::All),
                scan: Some(ScanState {
                    calls: 200,
                    ..scan_of(&texts(&["a"]), Some(ScanEnded::Stopped), Some(1_204_331))
                }),
                ..page()
            };
            assert_eq!(view(&filtered).count, "1 key found · about 100,000 of 1,204,331 scanned");
            let complete = KeysPageState {
                scan: Some(scan_of(&texts(&["a"]), Some(ScanEnded::Complete), Some(1_204_331))),
                ..filtered
            };
            assert_eq!(view(&complete).count, "1 of 1,204,331 keys");
        }

        #[test]
        fn says_what_was_not_found_nothing_matches_or_nothing_found_yet() {
            let last = starting_scan(Some("orders:"), TypeFilter::All);
            let nothing = KeysPageState {
                last: last.clone(),
                scan: Some(scan_of(&[], Some(ScanEnded::Complete), Some(10))),
                ..page()
            };
            assert_json(&view(&nothing).table, &json!({ "kind": "no-match", "text": "No keys match `orders:*`." }));
            let hashes = KeysPageState {
                last: LastScan { type_: TypeFilter::Of(KnownType::Hash), ..last.clone() },
                scan: Some(scan_of(&[], Some(ScanEnded::Complete), Some(10))),
                ..page()
            };
            assert_match(&view(&hashes).table, &json!({ "text": "No keys of type Hash match `orders:*`." }));
            let not_yet = KeysPageState {
                last,
                scan: Some(ScanState { calls: 200, ..scan_of(&[], Some(ScanEnded::Stopped), Some(1_204_331)) }),
                ..page()
            };
            assert_match(
                &view(&not_yet).table,
                &json!({
                    "kind": "none-yet",
                    "text": "No keys found among the about 100,000 scanned of 1,204,331.",
                    "scanMore": { "enabled": true, "element": "key.scan@empty-state" },
                }),
            );
        }

        #[test]
        fn offers_connect_while_not_connected_and_retry_with_the_server_message() {
            let offline =
                KeysPageState { connection: PageConnection { connected: false, ..page().connection }, ..page() };
            assert_match(
                &view(&offline).table,
                &json!({ "kind": "not-connected", "connect": { "feature": "connection.connect" } }),
            );
            assert_match(
                &view(&KeysPageState { error: Some("NOPERM".to_owned()), ..page() }).table,
                &json!({ "kind": "error", "text": "NOPERM" }),
            );
            assert_json(&view(&page()).table, &json!({ "kind": "loading" }));
        }

        #[test]
        fn keeps_the_rows_of_the_last_scan_drawn_marked_busy_until_a_new_pattern_gives_its_first_page() {
            let before = scan_of(&texts(&["user:1", "user:2"]), Some(ScanEnded::Complete), Some(10));
            let details = BTreeMap::from([(
                hex_of(b"user:1"),
                ReadDetails { expires_at: None, size: Some(64.0), gone: None, stale: Some(true) },
            )]);
            let asked = typed("orders");
            let scanning = KeysPageState {
                last: asked.clone(),
                field: "orders".to_owned(),
                previous: Some(ShownScan { scan: before, last: starting_scan(None, TypeFilter::All) }),
                ..page()
            };
            let drawn = view(&KeysPageState { details, ..scanning.clone() });
            assert!(drawn.busy);
            assert_eq!(drawn.table, TableState::Rows);
            assert_eq!(drawn.rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["user:1", "user:2"]);
            assert_match(&drawn.rows[0], &json!({ "size": "64 B", "read": false }));
            assert_eq!(drawn.count, "2 keys");
            assert_eq!(drawn.toolbar.field.sent.as_deref(), Some("*orders*"));
            assert_eq!(drawn.toolbar.scan_more.enabled, Some(false));
            let found = view(&KeysPageState { scan: Some(scan_of(&texts(&["orders:1"]), None, Some(10))), ..scanning });
            assert!(!found.busy);
            assert_eq!(found.rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), ["orders:1"]);
            let nothing_before = KeysPageState {
                previous: Some(ShownScan { scan: scan_of(&[], Some(ScanEnded::Complete), Some(10)), last: asked }),
                ..page()
            };
            assert_match(
                &view(&nothing_before).table,
                &json!({ "kind": "no-match", "text": "No keys match `*orders*`." }),
            );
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

    /// The views TypeScript draws for the states of `scripts/fixtures/key-views.ts`.
    const VIEWS: &str = include_str!("../../tests/fixtures/key/views.json");

    mod key_views {
        use super::*;
        use crate::key::inspect::{self, InspectRead, InspectSize, InspectState, InspectedKey};
        use crate::key::select::KeySelection;
        use crate::key::sort::SortDirection;
        use std::collections::BTreeSet;

        #[test]
        fn draws_each_state_as_typescript_does() {
            let expected: Json = serde_json::from_str(VIEWS).unwrap();
            let rows = ["b", "a", "gone:1", "c"]
                .into_iter()
                .enumerate()
                .map(|(index, each)| ScanRow {
                    name: name(each),
                    type_: (index != 3).then(|| if index == 1 { "hash" } else { "string" }.to_owned()),
                    gone: (each == "gone:1").then_some(true),
                })
                .collect();
            let scan = ScanState {
                rows,
                cursor: "7".to_owned(),
                total: Some(40.0),
                calls: 3,
                run: ScanRun { calls: 1, found: 4 },
                ended: Some(ScanEnded::Stopped),
            };
            let state = KeysPageState {
                database: 2,
                field: "ord".to_owned(),
                last: LastScan { type_: TypeFilter::Of(KnownType::Hash), ..typed("ord") },
                scan: Some(scan.clone()),
                details: BTreeMap::from([
                    (
                        hex_of(b"a"),
                        ReadDetails {
                            expires_at: Some(1_763_400_090_000.0),
                            size: Some(2048.0),
                            gone: None,
                            stale: None,
                        },
                    ),
                    (hex_of(b"b"), ReadDetails { expires_at: None, size: Some(12.0), gone: None, stale: Some(true) }),
                    (hex_of(b"c"), ReadDetails { expires_at: None, size: None, gone: Some(true), stale: None }),
                ]),
                sort: Some(KeySort { column: SortColumn::Size, direction: SortDirection::Descending }),
                selection: KeySelection { keys: BTreeSet::from([hex_of(b"a"), hex_of(b"gone:1")]), anchor: None },
                ..page()
            };
            assert_json(&view(&state), &expected["show"]);
            let read_only = KeysPageState {
                connection: PageConnection { read_only: true, ..state.connection.clone() },
                last: starting_scan(None, TypeFilter::All),
                sort: None,
                sizes_refused: true,
                scan: None,
                previous: Some(ShownScan {
                    scan: ScanState { rows: vec![], ..scan },
                    last: starting_scan(None, TypeFilter::All),
                }),
                ..state
            };
            assert_json(&view(&read_only), &expected["readOnly"]);
            let island = InspectState {
                name: name("user:7"),
                read_only: false,
                read: InspectRead::Loaded {
                    key: InspectedKey {
                        type_: "list".to_owned(),
                        time_left: Some(5000.0),
                        size: InspectSize::Refused,
                        encoding: Some("quicklist".to_owned()),
                    },
                    read_at: 0.0,
                },
                now: 1000.0,
                zone: datardo_shared::zone::LocalZone::UTC,
            };
            assert_json(&inspect::view(&island), &expected["inspect"]);
        }
    }
}
