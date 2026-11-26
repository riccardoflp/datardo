//! Ported from `src/features/index/show.ts`
//! Feature: index.show
//!
//! The Indexes section of a collection tab: the indexes of the collection, then its search indexes, and everything that
//! changes them. `view` says what the section shows from its state, including how often it reads the lists again;
//! `plan` is what Go to starts: the active collection tab shows its Indexes section.

use crate::index::change_plan::editable_definition;
use crate::index::create_search::search_type_of;
use crate::index::hide::ID_INDEX;
use crate::index::properties::{Badge, ago_text, badges, bytes_text, date_text};
use crate::index::search_checks::definition_type;
use crate::index::search_summary::search_summary;
use crate::index::text;
use crate::index::types::{IndexInfo, IndexList, SearchIndexInfo, SearchIndexList, SearchIndexType};
use crate::nav::types::{app_step, start_args};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::{locale_compare, math_round, serialize_opt_js_number};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;

/// The section's tab name, as `tab.activate` takes it.
pub const INDEX_SECTION: &str = "indexes";

/// How often the indexes are read again while a change runs or an index is built.
pub const BUILD_POLL_MS: u64 = 1000;

/// How often the search indexes are read again while one is built or dropped, and after a change.
pub const SEARCH_POLL_MS: u64 = 5000;

/// How long after a change to a search index its list keeps being read again.
pub const SEARCH_SETTLE_MS: f64 = 30_000.0;

const HOUR_MS: f64 = 3_600_000.0;
const DAY_MS: f64 = 86_400_000.0;

/// A column the table of indexes sorts by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortColumn {
    /// The name.
    Name,
    /// The size.
    Size,
    /// The uses.
    Usage,
}

/// The order of the table: absent for the server's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct IndexSort {
    /// The column.
    pub column: SortColumn,
    /// Whether it is descending.
    pub descending: bool,
}

/// The list of indexes as the section holds it: read, or the error of the read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum IndexesRead {
    /// The list.
    List {
        /// The list.
        list: IndexList,
    },
    /// The error.
    Error {
        /// Its message.
        message: String,
    },
}

/// Whether an index or a search index is selected.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelectedKind {
    /// An index.
    Index,
    /// A search index.
    Search,
}

/// The index selected.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Selected {
    /// Its kind.
    pub kind: SelectedKind,
    /// Its name.
    pub name: String,
}

/// What the section is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSectionState {
    /// The collection.
    pub collection: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The time, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub now: f64,
    /// Whether the section is the one shown and the window is visible: nothing is read otherwise.
    pub shown: bool,
    /// The indexes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexes: Option<IndexesRead>,
    /// The search indexes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_indexes: Option<SearchIndexList>,
    /// Whether a list is being read.
    pub loading: bool,
    /// Whether a change to an index is running.
    pub changing: bool,
    /// When a search index was last changed from here.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub search_changed_at: Option<f64>,
    /// The order of the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<IndexSort>,
    /// The index selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<Selected>,
}

/// An action of the menu of a row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RowAction {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Its element: `index.edit@row-menu`, `index.drop-search@row-menu`, …
    pub element: String,
}

fn action(label: &str, tooltip: Option<&str>, element: &str) -> RowAction {
    RowAction { label: label.to_owned(), tooltip: tooltip.map(str::to_owned), element: element.to_owned() }
}

/// The size of an index, as its row shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SizeCell {
    /// The size.
    pub text: String,
    /// The width of its bar, in percent of the largest.
    pub width: i64,
    /// Its share of the size of the indexes.
    pub tooltip: String,
}

/// The uses of an index, as its row shows them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct UsageCell {
    /// The uses.
    pub text: String,
    /// Since when they are counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A row of the table of indexes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexRow {
    /// The name.
    pub name: String,
    /// The keys.
    pub keys: String,
    /// The badges.
    pub badges: Vec<Badge>,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SizeCell>,
    /// The uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<UsageCell>,
    /// Whether it was never used.
    pub never_used: bool,
    /// Whether it is dimmed (hidden).
    pub dimmed: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// The menu.
    pub menu: Vec<RowAction>,
    /// What Enter starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<String>,
    /// What Delete starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<String>,
}

/// The tone of a badge of a status.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// Ready.
    Good,
    /// Under way.
    Busy,
    /// Broken.
    Bad,
    /// Unknown.
    Muted,
}

/// A badge of a search index's status, with its tone.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StatusBadge {
    /// Its label.
    pub label: String,
    /// Its tone.
    pub tone: Tone,
    /// Its tooltip.
    pub tooltip: String,
}

/// A label with its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Labeled {
    /// The label.
    pub label: String,
    /// The tooltip.
    pub tooltip: String,
}

fn labeled(label: &str, tooltip: &str) -> Labeled {
    Labeled { label: label.to_owned(), tooltip: tooltip.to_owned() }
}

/// A row of the table of search indexes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRow {
    /// The name.
    pub name: String,
    /// The type, in words.
    #[serde(rename = "type")]
    pub type_: String,
    /// The badges of its status.
    pub status: Vec<StatusBadge>,
    /// Whether it can be queried.
    pub queryable: Labeled,
    /// The summary of its definition.
    pub definition: String,
    /// The same lines one by one, as its tooltip shows them.
    pub definition_lines: Vec<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// The menu.
    pub menu: Vec<RowAction>,
    /// What Enter starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<String>,
    /// What Delete starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<String>,
}

/// A button of a toolbar, with its element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ToolbarButton {
    /// Its label.
    pub label: String,
    /// Its element.
    pub element: String,
}

/// **Create search index…**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CreateSearchButton {
    /// Its label.
    pub label: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// Why it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Its element.
    pub element: String,
}

/// On a server without search: the explanation and the server's own words.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Explanation {
    /// The explanation.
    pub text: String,
    /// The server's words.
    pub message: String,
}

/// The part of the section about search indexes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SearchPart {
    /// The heading.
    pub heading: String,
    /// **Create search index…**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create: Option<CreateSearchButton>,
    /// **Refresh**.
    pub refresh: Labeled,
    /// The summary.
    pub summary: String,
    /// The rows.
    pub rows: Vec<SearchRow>,
    /// On a server without search: the explanation and the server's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<Explanation>,
    /// The error of the read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The headings of the columns of the table of indexes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Columns {
    /// **Name**.
    pub name: String,
    /// **Keys**.
    pub keys: String,
    /// **Properties**.
    pub properties: String,
    /// **Size**.
    pub size: String,
    /// **Usage**.
    pub usage: String,
}

fn columns() -> Columns {
    Columns {
        name: text::show::columns::NAME.to_owned(),
        keys: text::show::columns::KEYS.to_owned(),
        properties: text::show::columns::PROPERTIES.to_owned(),
        size: text::show::columns::SIZE.to_owned(),
        usage: text::show::columns::USAGE.to_owned(),
    }
}

/// How often each list is read again, in milliseconds; absent when it is not.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Polling {
    /// The indexes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexes: Option<u64>,
    /// The search indexes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<u64>,
}

/// What the Indexes section shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSectionView {
    /// **Create index…**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create: Option<ToolbarButton>,
    /// **Refresh**.
    pub refresh: Labeled,
    /// The summary.
    pub summary: String,
    /// The headings of the columns.
    pub columns: Columns,
    /// The rows.
    pub rows: Vec<IndexRow>,
    /// The error of the read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The search indexes.
    pub search: SearchPart,
    /// Whether a list is being read.
    pub loading: bool,
    /// How often each list is read again.
    pub polling: Polling,
    /// The status line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_line: Option<String>,
}

/// Feature: index.show — the next order after a click on a column: first way, reversed, then the server's.
#[must_use]
pub fn next_sort(sort: Option<IndexSort>, column: SortColumn) -> Option<IndexSort> {
    let first = column != SortColumn::Name;
    match sort {
        Some(sort) if sort.column == column => {
            (sort.descending == first).then_some(IndexSort { column, descending: !first })
        }
        _ => Some(IndexSort { column, descending: first }),
    }
}

/// The indexes in the order of the table.
#[must_use]
pub fn sorted_indexes(indexes: &[IndexInfo], sort: Option<IndexSort>) -> Vec<IndexInfo> {
    let Some(sort) = sort else {
        return indexes.to_vec();
    };
    let value = |index: &IndexInfo| {
        if sort.column == SortColumn::Size { index.size.unwrap_or(-1.0) } else { index.uses.unwrap_or(-1.0) }
    };
    let mut sorted = indexes.to_vec();
    sorted.sort_by(|a, b| {
        if sort.column == SortColumn::Name {
            locale_compare(&a.name, &b.name)
        } else {
            (value(a) - value(b)).partial_cmp(&0.0).unwrap_or(Ordering::Equal)
        }
    });
    if sort.descending {
        sorted.reverse();
    }
    sorted
}

/// Feature: index.show — the rate of use per day: `≈ 86/day`, `< 1/day`, nothing under an hour or without uses.
#[must_use]
pub fn usage_rate(uses: f64, since: Option<f64>, now: f64) -> Option<String> {
    let since = since?;
    if uses <= 0.0 || now - since < HOUR_MS {
        return None;
    }
    let rate = uses / ((now - since) / DAY_MS).max(1.0);
    Some(if rate < 1.0 {
        text::show::UNDER_ONE_PER_DAY.to_owned()
    } else {
        text::show::per_day(&group_thousands(math_round(rate)))
    })
}

fn is_never_used(index: &IndexInfo) -> bool {
    index.uses == Some(0.0) && index.name != ID_INDEX
}

#[allow(clippy::cast_precision_loss)]
fn count(count: usize) -> f64 {
    count as f64
}

/// The summary of the toolbar: `4 indexes · 1.2 MB on disk · 1,204 documents · 2 never used · usage counted since 3d
/// ago`.
#[must_use]
pub fn index_summary(list: &IndexList, now: f64) -> String {
    let IndexList { indexes, totals } = list;
    let never = indexes.iter().filter(|index| is_never_used(index)).count();
    let latest = indexes.iter().filter_map(|index| index.since).reduce(f64::max);
    let mut parts = vec![text::show::indexes(count(indexes.len()))];
    if let Some(size) = totals.index_size {
        parts.push(text::show::on_disk(&bytes_text(size)));
    }
    if let Some(documents) = totals.documents {
        parts.push(text::show::documents(documents));
    }
    if never > 0 {
        parts.push(text::show::never_used(count(never)));
    }
    if let Some(latest) = latest {
        parts.push(text::show::counted_since(&ago_text(now - latest)));
    }
    parts.join(" · ")
}

fn row_menu(index: &IndexInfo, read_only: bool) -> Vec<RowAction> {
    if read_only || index.name == ID_INDEX {
        return vec![];
    }
    use text::show::menu;
    vec![
        action(menu::EDIT, Some(text::show::EDIT_HINT), "index.edit@row-menu"),
        action(menu::DUPLICATE, Some(text::show::DUPLICATE_HINT), "index.duplicate@row-menu"),
        if index.options.get("hidden") == Some(&Json::Bool(true)) {
            action(menu::UNHIDE, Some(text::show::UNHIDE_HINT), "index.hide@row-menu")
        } else {
            action(menu::HIDE, Some(text::show::HIDE_HINT), "index.hide@row-menu")
        },
        action(menu::DROP, None, "index.drop@row-menu"),
    ]
}

#[allow(clippy::cast_possible_truncation)]
fn whole(value: f64) -> i64 {
    math_round(value) as i64
}

fn size_of(index: &IndexInfo, list: &IndexList) -> Option<SizeCell> {
    let size = index.size?;
    let largest = list.indexes.iter().map(|each| each.size.unwrap_or(0.0)).fold(f64::NEG_INFINITY, f64::max);
    let total =
        list.totals.index_size.unwrap_or_else(|| list.indexes.iter().map(|each| each.size.unwrap_or(0.0)).sum());
    Some(SizeCell {
        text: bytes_text(size),
        width: (if largest > 0.0 { whole(size / largest * 100.0) } else { 0 }).max(2),
        tooltip: text::show::size_share(if total > 0.0 { math_round(size / total * 100.0) } else { 0.0 }),
    })
}

fn usage_of(index: &IndexInfo, now: f64) -> Result<Option<UsageCell>, Failure> {
    let Some(uses) = index.uses else {
        return Ok(None);
    };
    let rate = usage_rate(uses, index.since, now);
    let tooltip = match index.since {
        Some(since) => Some(text::show::counted_since_hint(&date_text(since)?, &ago_text(now - since))),
        None => None,
    };
    Ok(Some(UsageCell {
        text: match rate {
            None => text::show::uses(uses),
            Some(rate) => format!("{} {rate}", text::show::uses(uses)),
        },
        tooltip,
    }))
}

/// Feature: index.show — a row of the table of indexes.
///
/// # Errors
///
/// When the time its uses are counted from is one a date cannot hold.
pub fn index_row(state: &IndexSectionState, list: &IndexList, index: &IndexInfo) -> Result<IndexRow, Failure> {
    let menu = row_menu(index, state.read_only);
    let actions = !menu.is_empty();
    Ok(IndexRow {
        name: index.name.clone(),
        keys: mongosh_value(
            &Json::Object(editable_definition(&index.name, &index.key, &index.options).keys),
            WHOLE_VALUE,
        ),
        badges: badges(index),
        size: size_of(index, list),
        usage: usage_of(index, state.now)?,
        never_used: is_never_used(index),
        dimmed: index.options.get("hidden") == Some(&Json::Bool(true)),
        selected: state
            .selected
            .as_ref()
            .is_some_and(|selected| selected.kind == SelectedKind::Index && selected.name == index.name),
        menu,
        enter: actions.then(|| "index.edit@table".to_owned()),
        delete: actions.then(|| "index.drop@table".to_owned()),
    })
}

fn tone(status: &str) -> Tone {
    match status {
        "READY" => Tone::Good,
        "PENDING" | "BUILDING" | "DELETING" => Tone::Busy,
        "FAILED" | "STALE" | "DOES_NOT_EXIST" => Tone::Bad,
        _ => Tone::Muted,
    }
}

/// The status of a definition being built beside the current one, as a host reports it.
#[must_use]
pub fn staged_status(index: &SearchIndexInfo) -> Option<&str> {
    index.hosts.as_ref()?.iter().find_map(|host| host.staged.as_deref())
}

/// Feature: index.show — the badges of the status of a search index, with the new definition's when there is one.
#[must_use]
pub fn status_badges(index: &SearchIndexInfo) -> Vec<StatusBadge> {
    let status = index.status.as_deref().unwrap_or("");
    let hint = text::show::status_hint(status).unwrap_or("");
    let message = match index.message.as_deref() {
        None | Some("") => String::new(),
        Some(message) => format!("\n{message}"),
    };
    let mut badges =
        vec![StatusBadge { label: status.to_owned(), tone: tone(status), tooltip: format!("{hint}{message}") }];
    if let Some(staged) = staged_status(index) {
        badges.push(StatusBadge {
            label: text::show::staged(staged),
            tone: tone(staged),
            tooltip: text::show::STAGED_HINT.to_owned(),
        });
    }
    badges
}

fn search_row(state: &IndexSectionState, index: &SearchIndexInfo) -> SearchRow {
    let type_ = search_type_of(Some(&Json::from(index.type_.as_str())))
        .or_else(|| definition_type(&Json::Object(index.definition.clone())))
        .unwrap_or(SearchIndexType::Search);
    let actions = !(state.read_only || index.status.as_deref() == Some("DELETING"));
    let menu = if actions {
        vec![
            action(text::show::menu::EDIT, Some(text::show::EDIT_SEARCH_HINT), "index.edit-search@row-menu"),
            action(text::show::menu::DROP, None, "index.drop-search@row-menu"),
        ]
    } else {
        vec![]
    };
    let lines = search_summary(type_.as_str(), &index.definition);
    SearchRow {
        name: index.name.clone(),
        type_: match type_ {
            SearchIndexType::Search => text::search::type_names::SEARCH,
            SearchIndexType::VectorSearch => text::search::type_names::VECTOR_SEARCH,
        }
        .to_owned(),
        status: status_badges(index),
        queryable: if index.queryable == Some(true) {
            labeled(text::show::QUERYABLE, text::show::QUERYABLE_HINT)
        } else {
            labeled(text::show::NOT_QUERYABLE, text::show::NOT_QUERYABLE_HINT)
        },
        definition: lines.join(" · "),
        definition_lines: lines,
        selected: state
            .selected
            .as_ref()
            .is_some_and(|selected| selected.kind == SelectedKind::Search && selected.name == index.name),
        menu,
        enter: actions.then(|| "index.edit-search@table".to_owned()),
        delete: actions.then(|| "index.drop-search@table".to_owned()),
    }
}

const BUSY_STATUSES: [&str; 2] = ["PENDING", "BUILDING"];
const BROKEN_STATUSES: [&str; 3] = ["FAILED", "STALE", "DOES_NOT_EXIST"];

/// The summary of the search indexes: `2 search indexes · 1 being built · 1 not working`.
#[must_use]
pub fn search_index_summary(indexes: &[SearchIndexInfo]) -> String {
    if indexes.is_empty() {
        return text::show::NO_SEARCH_INDEXES.to_owned();
    }
    let counted = |statuses: &[&str]| {
        indexes.iter().filter(|index| statuses.contains(&index.status.as_deref().unwrap_or(""))).count()
    };
    let building = counted(&BUSY_STATUSES);
    let broken = counted(&BROKEN_STATUSES);
    let mut parts = vec![text::show::search_indexes(count(indexes.len()))];
    if building > 0 {
        parts.push(text::show::being_built(count(building)));
    }
    if broken > 0 {
        parts.push(text::show::not_working(count(broken)));
    }
    parts.join(" · ")
}

/// Feature: index.show — how often each list is read again: only while the section is shown.
#[must_use]
pub fn polling(state: &IndexSectionState) -> Polling {
    if !state.shown {
        return Polling::default();
    }
    let list = match &state.indexes {
        Some(IndexesRead::List { list }) => Some(list),
        _ => None,
    };
    let building = state.changing || list.is_some_and(|list| list.indexes.iter().any(|index| index.building));
    let search = match &state.search_indexes {
        Some(SearchIndexList::Indexes { indexes }) => indexes.as_slice(),
        _ => &[],
    };
    let moving = search.iter().any(|index| {
        matches!(index.status.as_deref(), Some("PENDING" | "BUILDING" | "DELETING")) || staged_status(index).is_some()
    });
    let settling = state.search_changed_at.is_some_and(|at| state.now - at < SEARCH_SETTLE_MS);
    let searchable = !matches!(state.search_indexes, Some(SearchIndexList::Unsupported { .. }));
    Polling {
        indexes: building.then_some(BUILD_POLL_MS),
        search: (searchable && (moving || settling)).then_some(SEARCH_POLL_MS),
    }
}

fn search_part(state: &IndexSectionState) -> SearchPart {
    let list = state.search_indexes.as_ref();
    let unsupported = match list {
        Some(SearchIndexList::Unsupported { message }) => Some(message),
        _ => None,
    };
    let indexes = match list {
        Some(SearchIndexList::Indexes { indexes }) => indexes.as_slice(),
        _ => &[],
    };
    SearchPart {
        heading: text::show::SEARCH_HEADING.to_owned(),
        create: (!state.read_only).then(|| CreateSearchButton {
            label: text::show::CREATE_SEARCH.to_owned(),
            enabled: unsupported.is_none(),
            tooltip: unsupported.map(|_| text::search::UNSUPPORTED_HELP.to_owned()),
            element: "index.create-search@toolbar".to_owned(),
        }),
        refresh: labeled(text::show::REFRESH, text::show::REFRESH_SEARCH_HINT),
        summary: if matches!(list, Some(SearchIndexList::Indexes { .. })) {
            search_index_summary(indexes)
        } else {
            String::new()
        },
        rows: indexes.iter().map(|index| search_row(state, index)).collect(),
        explanation: unsupported
            .map(|message| Explanation { text: text::search::UNSUPPORTED_HELP.to_owned(), message: message.clone() }),
        error: match list {
            Some(SearchIndexList::Error { message }) => Some(message.clone()),
            _ => None,
        },
    }
}

/// Feature: index.show — what the Indexes section shows.
///
/// # Errors
///
/// When the time an index's uses are counted from is one a date cannot hold.
pub fn view(state: &IndexSectionState) -> Result<IndexSectionView, Failure> {
    let list = match &state.indexes {
        Some(IndexesRead::List { list }) => Some(list),
        _ => None,
    };
    let rows = match list {
        None => vec![],
        Some(list) => sorted_indexes(&list.indexes, state.sort)
            .iter()
            .map(|index| index_row(state, list, index))
            .collect::<Result<_, _>>()?,
    };
    Ok(IndexSectionView {
        create: (!state.read_only).then(|| ToolbarButton {
            label: text::commands::CREATE.to_owned(),
            element: "index.create@toolbar".to_owned(),
        }),
        refresh: labeled(text::show::REFRESH, text::show::REFRESH_HINT),
        summary: list.map(|list| index_summary(list, state.now)).unwrap_or_default(),
        columns: columns(),
        rows,
        error: match &state.indexes {
            Some(IndexesRead::Error { message }) => Some(message.clone()),
            _ => None,
        },
        search: search_part(state),
        loading: state.loading,
        polling: polling(state),
        status_line: state.read_only.then(|| text::show::READ_ONLY.to_owned()),
    })
}

fn empty_plan(title: String, steps: Vec<datardo_shared::feature::Step>, after: Vec<After>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after,
    })
}

/// Feature: index.show — Go to's **Indexes**: the active collection tab shows its Indexes section; **Indexes** in the
/// menu of a collection of the tree (`{ connection, database, collection }`) opens its tab on that section.
///
/// # Errors
///
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let tab = active_tab_of(&context.state.tabs);
    let args = start_args(answers);
    let text_arg = |name: &str| args.get(name).and_then(Json::as_str);
    if let (Some(connection), Some(database), Some(named)) =
        (text_arg("connection"), text_arg("database"), text_arg("collection"))
    {
        let shows =
            json!({ "kind": "collection", "connection": connection, "database": database, "collection": named });
        let open = After::Start {
            feature: FeatureId::from("tab.open"),
            target: Target::Connection { connection: ConnectionId::from(connection) },
            args: Some(json!({ "shows": shows, "section": INDEX_SECTION })),
        };
        return Ok(empty_plan(text::show::plan(named), vec![], vec![open]));
    }
    let Some(tab) = tab else {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    };
    let TabShows::Collection { collection, view, .. } = &tab.shows else {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    };
    if *view == Some(true) {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    }
    let step = app_step(
        &text::show::step(collection),
        "tab.activate",
        json!({ "tab": tab.id.as_str(), "section": INDEX_SECTION }),
    );
    Ok(empty_plan(text::show::plan(collection), vec![step], vec![]))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.show", plan };

#[cfg(test)]
mod tests {
    mod index_show {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, from_json};
        use crate::index::testing::{context_on, plan_of, started};
        use crate::index::types::{IndexTotals, JsonDocument};
        use datardo_shared::js::date_parse;
        use datardo_shared::state::tabs::TabsState;
        use std::sync::Arc;

        const HOUR: f64 = 3_600_000.0;
        const DAY: f64 = 24.0 * HOUR;

        fn now() -> f64 {
            date_parse("2026-11-19T12:00:00Z")
        }

        fn index(name: &str) -> IndexInfo {
            let field = name.split('_').next().unwrap_or(name);
            let mut key = JsonDocument::new();
            key.insert(field.to_owned(), json!(1));
            let mut options = JsonDocument::new();
            options.insert("v".to_owned(), json!(2));
            IndexInfo {
                name: name.to_owned(),
                key,
                options,
                size: None,
                uses: None,
                since: None,
                members: None,
                building: false,
                progress: None,
            }
        }

        fn used(name: &str, uses: f64, size: f64) -> IndexInfo {
            IndexInfo { uses: Some(uses), since: Some(now() - 12.0 * HOUR), size: Some(size), ..index(name) }
        }

        fn three() -> IndexList {
            let mut id = used("_id_", 0.0, 4096.0);
            id.key = from_json(json!({ "_id": 1 }));
            let mut email = used("email_1", 86.0, 2048.0);
            email.options = from_json(json!({ "v": 2, "unique": true }));
            IndexList {
                indexes: vec![id, used("status_1", 0.0, 8192.0), email],
                totals: IndexTotals { documents: Some(1204.0), data_size: None, index_size: Some(14_336.0) },
            }
        }

        fn section() -> IndexSectionState {
            IndexSectionState {
                collection: "orders".to_owned(),
                read_only: false,
                now: now(),
                shown: true,
                indexes: Some(IndexesRead::List { list: three() }),
                search_indexes: Some(SearchIndexList::Indexes { indexes: vec![] }),
                loading: false,
                changing: false,
                search_changed_at: None,
                sort: None,
                selected: None,
            }
        }

        #[track_caller]
        fn shown(state: &IndexSectionState) -> IndexSectionView {
            match view(state) {
                Ok(shown) => shown,
                Err(failure) => panic!("the view failed: {}", failure.message),
            }
        }

        fn labels(badges: &[Badge]) -> Vec<String> {
            badges.iter().map(|badge| badge.label.clone()).collect()
        }

        #[test]
        fn shows_3_indexes_1_never_used_unique_on_email_1_and_86_uses_86_day() {
            let shown = shown(&section());
            assert_eq!(
                shown.summary,
                "3 indexes · 14 KB on disk · 1,204 documents · 1 never used · usage counted since 12h ago"
            );
            let email = shown.rows.iter().find(|row| row.name == "email_1").unwrap();
            assert_eq!(labels(&email.badges), ["unique"]);
            assert_eq!(email.usage.as_ref().map(|usage| usage.text.as_str()), Some("86 uses ≈ 86/day"));
            assert!(shown.rows.iter().find(|row| row.name == "status_1").unwrap().never_used);
        }

        #[test]
        fn writes_the_rate_per_day_and_none_under_an_hour() {
            assert_eq!(usage_rate(500.0, Some(now() - 10.0 * DAY), now()).as_deref(), Some("≈ 50/day"));
            assert_eq!(usage_rate(3.0, Some(now() - 10.0 * DAY), now()).as_deref(), Some("< 1/day"));
            assert_eq!(usage_rate(3.0, Some(now() - 20.0 * 60_000.0), now()), None);
        }

        #[test]
        fn does_not_count_id_in_never_used_and_gives_it_no_actions() {
            let shown = shown(&section());
            let id = shown.rows.iter().find(|row| row.name == "_id_").unwrap();
            assert!(!id.never_used);
            assert!(id.menu.is_empty());
            assert!(id.enter.is_none());
        }

        #[test]
        fn sorts_by_size_largest_first_smallest_first_then_in_the_server_order() {
            let first = next_sort(None, SortColumn::Size);
            let second = next_sort(first, SortColumn::Size);
            let third = next_sort(second, SortColumn::Size);
            let names = |sort: Option<IndexSort>| -> Vec<String> {
                shown(&IndexSectionState { sort, ..section() }).rows.into_iter().map(|row| row.name).collect()
            };
            assert_eq!(names(first), ["status_1", "_id_", "email_1"]);
            assert_eq!(names(second), ["email_1", "_id_", "status_1"]);
            assert!(third.is_none());
            assert_eq!(names(third), ["_id_", "status_1", "email_1"]);
            assert_json(&next_sort(None, SortColumn::Name), &json!({ "column": "name", "descending": false }));
        }

        #[test]
        fn reads_the_list_every_second_while_an_index_is_built_showing_building_42_and_nothing_when_not_shown() {
            let building = IndexInfo {
                building: true,
                progress: Some(crate::index::types::BuildProgress { done: 42.0, total: 100.0, phase: None }),
                ..index("total_-1")
            };
            let mut list = three();
            list.indexes.push(building);
            let indexes = Some(IndexesRead::List { list });
            let view = shown(&IndexSectionState { indexes: indexes.clone(), ..section() });
            assert_eq!(view.polling.indexes, Some(BUILD_POLL_MS));
            assert!(labels(&view.rows.last().unwrap().badges).contains(&"building 42%".to_owned()));
            assert_json(&shown(&IndexSectionState { indexes, shown: false, ..section() }).polling, &json!({}));
        }

        #[test]
        fn replaces_the_search_table_by_the_explanation_on_a_server_without_search_and_does_not_ask_again() {
            let shown = shown(&IndexSectionState {
                search_indexes: Some(SearchIndexList::Unsupported {
                    message: "requires additional configuration".to_owned(),
                }),
                ..section()
            });
            let explanation = shown.search.explanation.as_ref().unwrap();
            assert!(explanation.text.starts_with("Search indexes need MongoDB Atlas"));
            assert_eq!(explanation.message, "requires additional configuration");
            assert_match(&shown.search.create, &json!({ "enabled": false, "element": "index.create-search@toolbar" }));
            assert!(shown.polling.search.is_none());
        }

        #[test]
        fn shows_ready_and_new_definition_building_read_again_every_5_seconds_until_it_settles() {
            let shown = shown(&IndexSectionState {
                search_indexes: Some(from_json(json!({
                    "kind": "indexes",
                    "indexes": [{
                        "name": "titles",
                        "type": "search",
                        "status": "READY",
                        "queryable": true,
                        "definition": { "mappings": { "dynamic": true } },
                        "hosts": [{ "host": "mongot1:27028", "status": "READY", "staged": "BUILDING" }],
                    }],
                }))),
                ..section()
            });
            let status: Vec<&str> = shown.search.rows[0].status.iter().map(|badge| badge.label.as_str()).collect();
            assert_eq!(status, ["READY", "new definition BUILDING"]);
            assert_eq!(shown.polling.search, Some(SEARCH_POLL_MS));
            assert_eq!(shown.search.summary, "1 search index");
        }

        #[test]
        fn shows_every_index_and_no_control_that_writes_on_a_read_only_connection() {
            let shown = shown(&IndexSectionState { read_only: true, ..section() });
            assert_eq!(shown.rows.len(), 3);
            assert!(shown.create.is_none());
            assert!(shown.search.create.is_none());
            assert!(shown.rows.iter().all(|row| row.menu.is_empty()));
            assert_eq!(shown.status_line.as_deref(), Some("Read-only"));
        }

        #[test]
        fn lists_the_indexes_with_empty_usage_and_no_error_without_the_privilege_for_index_stats() {
            let bare = IndexList {
                indexes: three()
                    .indexes
                    .into_iter()
                    .map(|index| IndexInfo { uses: None, since: None, ..index })
                    .collect(),
                totals: IndexTotals::default(),
            };
            let shown = shown(&IndexSectionState { indexes: Some(IndexesRead::List { list: bare }), ..section() });
            assert!(shown.rows.iter().all(|row| row.usage.is_none()));
            assert!(shown.error.is_none());
            assert_eq!(shown.summary, "3 indexes");
        }

        #[test]
        fn shows_the_indexes_section_of_the_active_collection_tab_from_go_to() {
            let mut context = context_on(false, "index.show");
            let mut state = (*context.state).clone();
            state.tabs = from_json::<TabsState>(json!({
                "restored": true,
                "tabs": [{
                    "id": "t1",
                    "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                    "lastActive": 0,
                    "loaded": true,
                }],
                "active": "t1",
                "collapsed": [],
                "closed": [],
                "nextId": 2,
            }));
            context.state = Arc::new(state);
            let shown = plan_of(plan(&context, &Answers::new()));
            assert_json(
                &shown.steps,
                &json!([{
                    "kind": "app",
                    "text": "Show the Indexes section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "indexes" },
                }]),
            );
        }

        // From `test/unit/index/window.test.ts`.

        /// The app's state with Local connected and current, its tab of `shop.orders` active on a section (or a view).
        fn state_on(read_only: bool, section: Option<&str>, view: bool) -> datardo_shared::state::AppState {
            use crate::connection::testing::{mongo_connection, state_with};
            use datardo_shared::state::tabs::Tab;
            let local = mongo_connection(&json!({ "readOnly": read_only }));
            let mut state = state_with(std::slice::from_ref(&local), &[("c-local", "connected")], true);
            let mut shows =
                json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" });
            if view {
                shows["view"] = json!(true);
            }
            let mut tab = json!({ "id": "t1", "shows": shows, "lastActive": 0, "loaded": true });
            if let Some(section) = section {
                tab["section"] = json!(section);
            }
            let tab: Tab = from_json(tab);
            state.nav.current = Some(local.saved.id);
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        #[test]
        fn offers_indexes_on_a_collection_tab_the_writes_on_a_connection_that_is_not_read_only() {
            use crate::index::commands::is_offered;
            use crate::palette::run_command::is_offered as is_offered_in_go_to;
            let documents = state_on(false, None, false);
            assert!(is_offered(&documents, "index.show"));
            assert!(is_offered(&documents, "index.create"));
            assert!(is_offered(&documents, "index.create-search"));
            assert!(!is_offered(&documents, "index.drop"));
            let indexes = state_on(false, Some("indexes"), false);
            for id in ["index.edit", "index.hide", "index.drop", "index.edit-search", "index.drop-search"] {
                assert!(is_offered(&indexes, id), "{id}");
                assert!(is_offered_in_go_to(&indexes, id), "{id}");
            }
            let read_only = state_on(true, Some("indexes"), false);
            assert!(is_offered(&read_only, "index.show"));
            assert!(!is_offered(&read_only, "index.create"));
            assert!(!is_offered(&read_only, "index.drop"));
            assert!(!is_offered(&state_on(false, None, true), "index.show"));
        }

        #[test]
        fn opens_the_collection_s_tab_on_its_indexes_section_from_the_tree_s_menu() {
            let shown = plan_of(plan(&context_on(false, "index.show"), &started(json!({}), "orders")));
            assert!(shown.steps.is_empty());
            assert_json(
                &shown.after,
                &json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": {
                        "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                        "section": "indexes",
                    },
                }]),
            );
        }

        #[test]
        fn gives_each_line_of_the_summary_of_a_search_index_for_its_tooltip() {
            let search: SearchIndexInfo = from_json(json!({
                "name": "default",
                "type": "search",
                "status": "READY",
                "queryable": true,
                "definition": { "mappings": { "dynamic": true }, "analyzer": "lucene.english" },
            }));
            let rows = shown(&IndexSectionState {
                collection: "orders".to_owned(),
                read_only: false,
                now: 0.0,
                shown: true,
                indexes: None,
                search_indexes: Some(SearchIndexList::Indexes { indexes: vec![search] }),
                loading: false,
                changing: false,
                search_changed_at: None,
                sort: None,
                selected: None,
            })
            .search
            .rows;
            assert_eq!(
                rows[0].definition_lines,
                [text::summary::DYNAMIC.to_owned(), text::summary::analyzer("lucene.english")]
            );
            assert_eq!(rows[0].definition, rows[0].definition_lines.join(" · "));
        }
    }
}
