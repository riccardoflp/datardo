//! Ported from `src/features/history/show.ts`
//! Feature: history.show
//!
//! The document history page: the writes to one document that are still in the oplog, newest first, with the version
//! after each. `view` says what the page shows from what was read (`history.oplog-window`, `history.read-writes`,
//! `history.versions`, `history.own-writes`); `plan` is what **History** and Go to start: it opens the page in a tab of
//! the connection's group, one per document, titled **History: `<_id>`**.
//!
//! Started on a collection with `{ id, idText }`: the `_id` as canonical Extended JSON and as the table shows it. From
//! Go to with no such arguments, the active document tab gives them; with neither, it is refused.

use super::oplog_window::OplogEnds;
use super::read_writes::ReadStop;
use super::text::{changes_text, command_text, copy_text, show_text};
use super::time::time_text::{duration_text, iso_time, local_date_time};
use super::types::{
    CollectionCommand, DocumentHistory, DocumentVersion, VersionState, WriteGroup, WriteKind, object_of,
};
use super::update_changes::update_changes_text;
use super::version_detail::{DetailControl, timestamp_text, write_time};
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, args_of, refuse, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::json_text;
use datardo_shared::js::to_fixed;
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// The page of a document history, as its tab shows it.
pub const HISTORY_PAGE: &str = "history";

/// Where the page is: loading, loaded, without an oplog to read, or failed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum HistoryStatus {
    /// Loading; `older` when it is **Load older**.
    Loading {
        /// Whether it reads older entries.
        older: bool,
    },
    /// Loaded.
    Loaded,
    /// There is no oplog to read.
    NoOplog {
        /// Why.
        message: String,
    },
    /// Failed.
    Error {
        /// Why.
        message: String,
    },
}

/// Where the reads so far stopped, with the writes they found and how long they took.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSummary {
    /// Where they stopped.
    pub stop: ReadStop,
    /// The writes found.
    pub writes: usize,
    /// How long they took.
    #[serde(serialize_with = "serialize_js_number")]
    pub duration_ms: f64,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPageInput {
    /// The name of the connection.
    pub connection_name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id` as the table shows it.
    pub id_text: String,
    /// The time zone, in minutes east of UTC.
    pub offset_minutes: f64,
    /// Where the page is.
    pub status: HistoryStatus,
    /// The oplog's first and last oplog entry (`history.oplog-window`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oplog: Option<OplogEnds>,
    /// Where the reads so far stopped, with the writes they found and how long they took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<ReadSummary>,
    /// The versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<DocumentHistory>,
    /// Whether the document exists now.
    pub exists: bool,
    /// The titles in the undo history of the writes made from Datardo, by the key of their version.
    pub own: BTreeMap<String, String>,
    /// The message of the last restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_message: Option<String>,
    /// The key of the selected write; the newest when none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
}

/// A mark under **by**: its text and tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ByMark {
    /// Its text.
    pub text: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// The **version** of a write.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct VersionMark {
    /// Its text.
    pub text: String,
    /// Its tooltip.
    pub tooltip: String,
}

/// One line of the list of writes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteRow {
    /// The key of its version.
    pub key: String,
    /// Its time.
    pub time: String,
    /// The tooltip of its time.
    pub time_tip: String,
    /// What it did.
    pub write: String,
    /// What it changed.
    pub changes: String,
    /// Who made it.
    pub by: Vec<ByMark>,
    /// The mark of its version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionMark>,
    /// Its button that restores the version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<DetailControl>,
    /// Whether it is selected.
    pub selected: bool,
    /// Selecting the line shows its version in the inspector.
    pub select: String,
}

/// What is shown in place of the list, or the list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum HistoryBody {
    /// The oplog is being read.
    Loading {
        /// What is said.
        text: String,
    },
    /// Why there is nothing to show.
    Message {
        /// What is said.
        text: String,
    },
    /// No write was found.
    Empty {
        /// What is said.
        text: String,
    },
    /// The writes.
    List {
        /// The headers of the columns.
        columns: Vec<String>,
        /// The lines.
        rows: Vec<WriteRow>,
    },
}

/// The button that opens the document.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpenDocument {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
    /// The feature it starts.
    pub feature: String,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryToolbar {
    /// `<database>.<collection>`.
    pub place: String,
    /// `_id: <id>`.
    pub id: String,
    /// **Open document**.
    pub open_document: OpenDocument,
    /// **Refresh**.
    pub refresh: DetailControl,
}

/// Where the read stopped, with **Load older**.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadMore {
    /// What is said.
    pub text: String,
    /// **Load older**.
    pub load_older: DetailControl,
}

/// What the page shows, from the top.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPageView {
    /// The toolbar.
    pub toolbar: HistoryToolbar,
    /// The line on the oplog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oplog_line: Option<String>,
    /// The message of the last restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_message: Option<String>,
    /// The conflict of the versions rebuilt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<String>,
    /// That older entries are being read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading_older: Option<String>,
    /// The list, or what is shown in its place.
    pub body: HistoryBody,
    /// That older versions are gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_note: Option<String>,
    /// Where the read stopped, with **Load older**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<LoadMore>,
    /// The key of the write whose version the inspector shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
}

fn command_change(command: Option<&CollectionCommand>) -> String {
    match command {
        Some(CollectionCommand::CollectionDropped) => command_text::COLLECTION_DROPPED.to_owned(),
        Some(CollectionCommand::DatabaseDropped) => command_text::DATABASE_DROPPED.to_owned(),
        Some(CollectionCommand::RenamedTo { to }) => command_text::renamed_to(to),
        Some(CollectionCommand::RenamedFrom { from }) => command_text::renamed_from(from),
        None => String::new(),
    }
}

/// The **changes** of a write.
#[must_use]
pub fn changes_of(version: &DocumentVersion) -> String {
    let fields = version.write.o.len();
    match version.kind {
        WriteKind::Insert => changes_text::inserted(fields),
        WriteKind::Replace => changes_text::replaced(fields),
        WriteKind::Delete => changes_text::DELETED.to_owned(),
        WriteKind::Update => {
            version.changes.as_ref().map_or_else(|| changes_text::NO_CHANGE.to_owned(), update_changes_text)
        }
        WriteKind::Drop | WriteKind::Renamed => command_change(version.write.command.as_ref()),
    }
}

fn transaction_tip(version: &DocumentVersion) -> Option<String> {
    let write = &version.write;
    let mut parts = Vec::new();
    if let Some(session) = &write.session {
        parts.push(show_text::session(session));
    }
    if let Some(number) = &write.transaction_number {
        parts.push(show_text::transaction_number(number));
    }
    if write.partial == Some(true) {
        parts.push(show_text::LARGE_TRANSACTION.to_owned());
    }
    if write.prepared == Some(true) {
        parts.push(show_text::PREPARED_TRANSACTION.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The **by** of a write: Datardo, a transaction, a batch, a retryable write, a chunk migration.
#[must_use]
pub fn by_of(version: &DocumentVersion, own_title: Option<&str>) -> Vec<ByMark> {
    let write = &version.write;
    let mut marks = Vec::new();
    if let Some(title) = own_title {
        marks.push(ByMark { text: show_text::DATARDO.to_owned(), tooltip: Some(show_text::datardo_tip(title)) });
    }
    match (write.group, &write.session, &write.transaction_number) {
        (Some(WriteGroup::Transaction), _, _) => {
            marks.push(ByMark { text: show_text::TRANSACTION.to_owned(), tooltip: transaction_tip(version) });
        }
        (Some(WriteGroup::Batch), _, _) => {
            marks.push(ByMark { text: show_text::BATCH.to_owned(), tooltip: Some(show_text::BATCH_TIP.to_owned()) });
        }
        (None, Some(session), Some(_)) => {
            marks.push(ByMark {
                text: show_text::RETRYABLE_WRITE.to_owned(),
                tooltip: Some(show_text::session(session)),
            });
        }
        (None, _, _) => {}
    }
    if write.migration == Some(true) {
        marks.push(ByMark {
            text: show_text::CHUNK_MIGRATION.to_owned(),
            tooltip: Some(show_text::CHUNK_MIGRATION_TIP.to_owned()),
        });
    }
    marks
}

/// The **version** of a write: current, partial, unknown, no document, or nothing for an exact version.
#[must_use]
pub fn version_mark(version: &DocumentVersion, current: bool) -> Option<VersionMark> {
    let mark = |text: &str, tooltip: String| Some(VersionMark { text: text.to_owned(), tooltip });
    if current {
        return mark(show_text::CURRENT, show_text::CURRENT_TIP.to_owned());
    }
    match version.state {
        VersionState::Partial => {
            mark(show_text::PARTIAL, show_text::partial_tip(&version.unknown.clone().unwrap_or_default().join(", ")))
        }
        VersionState::Unknown => mark(show_text::UNKNOWN, show_text::UNKNOWN_TIP.to_owned()),
        VersionState::Absent => mark(show_text::ABSENT, show_text::ABSENT_TIP.to_owned()),
        VersionState::Exact => None,
    }
}

fn restore_of(input: &HistoryPageInput, version: &DocumentVersion, current: bool) -> Option<DetailControl> {
    if version.state != VersionState::Exact || current {
        return None;
    }
    let writable = if input.exists { show_text::RESTORE_TIP } else { show_text::INSERT_AGAIN_TIP };
    let loading = matches!(input.status, HistoryStatus::Loading { .. });
    Some(DetailControl {
        label: (if input.exists { show_text::RESTORE } else { show_text::INSERT_AGAIN }).to_owned(),
        element: "document.restore-version@list".to_owned(),
        feature: "document.restore-version".to_owned(),
        args: json!({ "key": version.key }),
        tooltip: Some(if input.read_only { show_text::read_only(&input.connection_name) } else { writable.to_owned() }),
        disabled: (loading || input.read_only).then_some(true),
    })
}

/// The versions newest first, with the key of the current one.
fn newest_first(input: &HistoryPageInput) -> (Vec<&DocumentVersion>, Option<String>) {
    let versions: Vec<&DocumentVersion> =
        input.history.as_ref().map(|history| history.versions.iter().rev().collect()).unwrap_or_default();
    let current = versions.first().filter(|_| input.exists).map(|newest| newest.key.clone());
    (versions, current)
}

fn row_of(
    input: &HistoryPageInput,
    version: &DocumentVersion,
    current: bool,
    selected: Option<&str>,
) -> Decided<WriteRow> {
    let time = write_time(version);
    Ok(WriteRow {
        key: version.key.clone(),
        time: local_date_time(time, input.offset_minutes),
        time_tip: format!("{} · {}", iso_time(time)?, timestamp_text(version.write.t, version.write.i)),
        write: show_text::kinds(version.kind).to_owned(),
        changes: changes_of(version),
        by: by_of(version, input.own.get(&version.key).map(String::as_str)),
        version: version_mark(version, current),
        restore: restore_of(input, version, current),
        selected: Some(version.key.as_str()) == selected,
        select: "history.version-detail@list".to_owned(),
    })
}

/// The line on the oplog: how far back it goes, then how many writes were found and in how long.
#[must_use]
pub fn oplog_line(input: &HistoryPageInput) -> Option<String> {
    let oplog = input.oplog.as_ref()?;
    let back = match (oplog.first, oplog.last) {
        (Some(first), Some(last)) => show_text::oplog_back(
            &local_date_time(first.time, input.offset_minutes),
            &duration_text((last.time - first.time) / 1000.0),
        ),
        _ => show_text::OPLOG_EMPTY.to_owned(),
    };
    let found = input.read.as_ref().map_or_else(String::new, |read| {
        format!(" {}", show_text::found(read.writes, &to_fixed(read.duration_ms / 1000.0, 1)))
    });
    Some(format!("{back}{found}"))
}

fn body_of(input: &HistoryPageInput, rows: Vec<WriteRow>) -> HistoryBody {
    match &input.status {
        HistoryStatus::NoOplog { message } | HistoryStatus::Error { message } => {
            return HistoryBody::Message { text: message.clone() };
        }
        HistoryStatus::Loading { older: false } => return HistoryBody::Loading { text: show_text::LOADING.to_owned() },
        HistoryStatus::Loading { older: true } | HistoryStatus::Loaded => {}
    }
    if !rows.is_empty() {
        let columns = [
            show_text::columns::TIME,
            show_text::columns::WRITE,
            show_text::columns::CHANGES,
            show_text::columns::BY,
            show_text::columns::VERSION,
        ];
        return HistoryBody::List { columns: columns.map(str::to_owned).to_vec(), rows };
    }
    let first = input.oplog.as_ref().and_then(|oplog| oplog.first);
    match first {
        Some(first) if input.read.as_ref().is_some_and(|read| read.stop.complete) => {
            HistoryBody::Empty { text: show_text::empty_whole(&local_date_time(first.time, input.offset_minutes)) }
        }
        _ => HistoryBody::Empty { text: show_text::EMPTY_PART.to_owned() },
    }
}

/// The notes after the list: older versions gone, or where the read stopped with **Load older**.
fn end_of(input: &HistoryPageInput, oldest: Option<&DocumentVersion>) -> (Option<String>, Option<LoadMore>) {
    let Some(stop) = input.read.as_ref().map(|read| read.stop) else {
        return (None, None);
    };
    if matches!(input.status, HistoryStatus::NoOplog { .. } | HistoryStatus::Error { .. }) {
        return (None, None);
    }
    if stop.complete {
        let gone = oldest.is_some_and(|oldest| oldest.kind != WriteKind::Insert);
        return (gone.then(|| show_text::OLDER_GONE.to_owned()), None);
    }
    let date = local_date_time(stop.read_back_to.t * 1000.0, input.offset_minutes);
    let load_older = DetailControl {
        label: show_text::LOAD_OLDER.to_owned(),
        element: "history.read-writes@list".to_owned(),
        feature: "history.read-writes".to_owned(),
        args: json!({ "readBackTo": { "t": js_number(stop.read_back_to.t), "i": js_number(stop.read_back_to.i) } }),
        tooltip: Some(show_text::LOAD_OLDER_TIP.to_owned()),
        disabled: matches!(input.status, HistoryStatus::Loading { .. }).then_some(true),
    };
    let text = if stop.timed_out { show_text::time_limit(&date) } else { show_text::read_back(&date) };
    (None, Some(LoadMore { text, load_older }))
}

/// Feature: history.show — what the document history page shows.
///
/// # Errors
///
/// A write whose time is not a valid date, where `toISOString` throws.
pub fn view(input: &HistoryPageInput) -> Decided<HistoryPageView> {
    let (versions, current) = newest_first(input);
    let selected = match &input.selected {
        Some(key) if versions.iter().any(|version| &version.key == key) => Some(key.clone()),
        _ => versions.first().map(|version| version.key.clone()),
    };
    let rows = versions
        .iter()
        .map(|version| row_of(input, version, current.as_ref() == Some(&version.key), selected.as_deref()))
        .collect::<Decided<Vec<_>>>()?;
    let line = oplog_line(input);
    let loading = matches!(input.status, HistoryStatus::Loading { .. });
    let body = body_of(input, rows);
    let is_list = matches!(body, HistoryBody::List { .. });
    let is_message = matches!(body, HistoryBody::Message { .. });
    let (end_note, more) = end_of(input, if is_list { versions.last().copied() } else { None });
    Ok(HistoryPageView {
        toolbar: HistoryToolbar {
            place: format!("{}.{}", input.database, input.collection),
            id: format!("_id: {}", input.id_text),
            open_document: OpenDocument {
                label: show_text::OPEN_DOCUMENT.to_owned(),
                tooltip: show_text::OPEN_DOCUMENT_TIP.to_owned(),
                feature: "document.open".to_owned(),
            },
            refresh: DetailControl {
                label: show_text::REFRESH.to_owned(),
                element: "history.read-writes@toolbar".to_owned(),
                feature: "history.read-writes".to_owned(),
                args: Json::Null,
                tooltip: Some(show_text::REFRESH_TIP.to_owned()),
                disabled: loading.then_some(true),
            },
        },
        oplog_line: line.filter(|_| !is_message),
        restore_message: input.restore_message.clone(),
        conflict: (input.history.as_ref().is_some_and(|history| history.conflict) && is_list)
            .then(|| show_text::CONFLICT.to_owned()),
        loading_older: matches!(input.status, HistoryStatus::Loading { older: true })
            .then(|| show_text::LOADING_OLDER.to_owned()),
        body,
        end_note,
        more,
        selected: selected.filter(|_| is_list),
    })
}

/// The document a history is of, as the page's tab says it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryOf {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id` as canonical Extended JSON.
    pub id: Json,
    /// The `_id` as the table shows it.
    pub id_text: String,
}

/// What the page's tab shows: one tab per document, told apart by the `_id` as canonical Extended JSON.
#[must_use]
pub fn history_shows(of: &HistoryOf) -> TabShows {
    TabShows::Page {
        connection: of.connection.clone(),
        title: show_text::tab_title(&of.id_text),
        page: HISTORY_PAGE.to_owned(),
        database: Some(of.database.clone()),
        of: Some(vec![of.collection.clone(), json_text(&of.id)]),
    }
}

/// The document of the active document tab, when it is one.
fn active_document(context: &Context) -> Option<HistoryOf> {
    let TabShows::Document { connection, database, collection, id, id_json: Some(id_json), .. } =
        &active_tab_of(&context.state.tabs)?.shows
    else {
        return None;
    };
    let parsed: Json = serde_json::from_str(id_json).ok()?;
    Some(HistoryOf {
        connection: connection.clone(),
        database: database.clone(),
        collection: collection.clone(),
        id: parsed,
        id_text: id.clone(),
    })
}

/// The document the page is started on: from the arguments on a collection, or the active document tab.
#[must_use]
pub fn history_of(context: &Context, answers: &Answers) -> Option<HistoryOf> {
    let fields = object_of(Some(args_of(answers)));
    if let Target::Collection { connection, database, collection } = &context.target
        && let Some(id) = fields.get("id").filter(|id| !id.is_null())
        && let Some(id_text) = fields.get("idText").and_then(Json::as_str)
    {
        return Some(HistoryOf {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            id: id.clone(),
            id_text: id_text.to_owned(),
        });
    }
    active_document(context)
}

/// The key under which `history.show` remembers the page it opened last, with when: a page already open reads the
/// oplog again when it is opened again.
pub const HISTORY_OPENED_KEY: &str = "history.show";

/// The page opened last, and when.
#[derive(Clone, PartialEq, Debug)]
pub struct LastOpened {
    /// What its tab shows.
    pub shows: TabShows,
    /// When, in milliseconds since 1970.
    pub at: f64,
}

/// The page opened last, and when, as `history.show` remembered it; `None` when none was.
#[must_use]
pub fn last_opened(remembered: Option<&Json>) -> Option<LastOpened> {
    let fields = object_of(remembered);
    let at = fields.get("at").and_then(Json::as_f64)?;
    let shows = serde_json::from_value(fields.get("shows")?.clone()).ok()?;
    Some(LastOpened { shows, at })
}

/// Feature: history.show — opens the page of the document, or makes its tab active; it then reads the oplog again. It
/// first remembers the page it opens, with the time, so that a page already open knows it is to read again.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(of) = history_of(context, answers) else {
        return Ok(refuse("history.show/no-document", show_text::NO_DOCUMENT));
    };
    let shows = to_json(&history_shows(&of));
    Ok(run(Plan {
        title: show_text::COMMAND.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: copy_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Remember {
                key: HISTORY_OPENED_KEY.to_owned(),
                value: json!({ "shows": shows, "at": js_number(context.now) }),
            },
            After::Start {
                feature: FeatureId::from("tab.open"),
                target: Target::Collection {
                    connection: of.connection.clone(),
                    database: of.database.clone(),
                    collection: of.collection.clone(),
                },
                args: Some(json!({ "shows": shows })),
            },
        ],
    }))
}

/// The feature, as the runner starts it.
#[must_use]
pub fn feature() -> OperationFeature {
    OperationFeature { id: "history.show", plan }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    mod history_show {
        use super::super::*;
        use crate::connection::testing::{answers, assert_json, context_of, plan_of};
        use crate::history::oplog_window::OplogPoint;
        use crate::history::own_writes::{RecordedChange, RecordedOperation, own_writes};
        use crate::history::read_writes::OplogTime;
        use crate::history::testing::{local, mongo_state, recorded_id, recorded_writes, three_writes, write};
        use crate::history::types::{DocumentWrite, Op};
        use crate::history::versions::document_history;
        use datardo_shared::ids::TabId;
        use datardo_shared::json::JsonObject;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
        }

        fn object(value: Json) -> JsonObject {
            value.as_object().cloned().unwrap_or_default()
        }

        fn stop(t: f64, complete: bool, timed_out: bool) -> ReadStop {
            ReadStop { read_back_to: OplogTime { t, i: 0.0 }, complete, timed_out }
        }

        fn page_input() -> HistoryPageInput {
            let history =
                document_history(&three_writes(), Some(&object(json!({ "_id": int(7), "status": "shipped" }))));
            HistoryPageInput {
                connection_name: "Local".to_owned(),
                read_only: false,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                id_text: "7".to_owned(),
                offset_minutes: 0.0,
                status: HistoryStatus::Loaded,
                oplog: Some(OplogEnds {
                    first: Some(OplogPoint { t: 1000.0, i: 1.0, time: 1_000_000.0 }),
                    last: Some(OplogPoint { t: 12_520.0, i: 1.0, time: 12_520_000.0 }),
                }),
                read: Some(ReadSummary { stop: stop(1000.0, true, false), writes: 3, duration_ms: 420.0 }),
                history: Some(history),
                exists: true,
                own: BTreeMap::new(),
                restore_message: None,
                selected: None,
            }
        }

        fn shown(input: &HistoryPageInput) -> HistoryPageView {
            view(input).unwrap_or_else(|failure| unreachable!("{failure}"))
        }

        fn rows_of(page: &HistoryPageView) -> Vec<WriteRow> {
            match &page.body {
                HistoryBody::List { rows, .. } => rows.clone(),
                _ => Vec::new(),
            }
        }

        #[test]
        fn lists_three_writes_newest_first_the_newest_current_and_selected() {
            let page = shown(&page_input());
            let rows = rows_of(&page);
            assert!(matches!(page.body, HistoryBody::List { .. }));
            assert_eq!(
                rows.iter().map(|row| row.write.as_str()).collect::<Vec<_>>(),
                vec!["Update", "Update", "Insert"]
            );
            assert_eq!(
                rows[0].version,
                Some(VersionMark { text: "current".to_owned(), tooltip: "The document as it is now".to_owned() })
            );
            assert!(rows[0].selected);
            assert_eq!(page.selected.as_deref(), Some(rows[0].key.as_str()));
            assert_eq!(rows[1].changes, "set status · unset note");
            assert_eq!(rows[2].changes, "inserted a document of 3 fields");
            assert_eq!(page.toolbar.place, "shop.orders");
            assert_eq!(page.toolbar.id, "_id: 7");
            assert_eq!(
                page.oplog_line.as_deref(),
                Some(
                    "The oplog goes back to 1970-01-01 00:16:40 (3.2 h): older writes are no longer there. 3 writes found in 0.4 s."
                )
            );
        }

        #[test]
        fn says_transaction_under_by_with_its_session_in_the_tooltip() {
            let rows = rows_of(&shown(&page_input()));
            assert_json(
                &rows[0].by,
                &json!([{ "text": "transaction", "tooltip": "session UUID(\"6a\") · txnNumber NumberLong(4)" }]),
            );
        }

        #[test]
        fn says_datardo_under_by_with_the_title_the_write_has_in_the_undo_history() {
            let input = page_input();
            let versions = input.history.as_ref().map(|history| history.versions.clone()).unwrap_or_default();
            let own = own_writes(
                &versions,
                &[RecordedOperation {
                    title: "Edit status of 7".to_owned(),
                    time: 20_500.0,
                    did: RecordedChange::Updated,
                }],
            );
            let page = shown(&HistoryPageInput { own: own.into_iter().collect(), ..input });
            assert_json(
                &rows_of(&page)[1].by[0],
                &json!({ "text": "Datardo", "tooltip": "Written from Datardo: Edit status of 7 (in the Undo history)" }),
            );
        }

        #[test]
        fn shows_the_message_of_a_standalone_server_and_no_list() {
            let message = "A standalone server has no oplog, so there is no history of the writes: it needs a replica set. A single-node one is enough (mongod --replSet rs0, then rs.initiate()).";
            let page = shown(&HistoryPageInput {
                status: HistoryStatus::NoOplog { message: message.to_owned() },
                history: None,
                read: None,
                ..page_input()
            });
            assert_eq!(page.body, HistoryBody::Message { text: message.to_owned() });
            assert_eq!(page.oplog_line, None);
        }

        #[test]
        fn marks_the_versions_before_the_replacement_and_says_older_versions_are_gone_when_the_insert_is_gone() {
            let writes: Vec<DocumentWrite> =
                recorded_writes().into_iter().filter(|each| each.op != Op::Insert && each.op != Op::Delete).collect();
            let current =
                object(json!({ "_id": recorded_id(), "status": "shipped", "qty": { "$numberDouble": "1.0" } }));
            let history = document_history(&writes, Some(&current));
            let page = shown(&HistoryPageInput {
                history: Some(history),
                id_text: "ObjectId(\"65f1c0de9a7b4e00012f3a2c\")".to_owned(),
                ..page_input()
            });
            let rows = rows_of(&page);
            assert!(rows[rows.len() - 3..].iter().all(|row| {
                row.version.as_ref().is_some_and(|mark| mark.text == "partial" || mark.text == "unknown")
            }));
            assert_eq!(page.end_note.as_deref(), Some("Older versions are no longer in the oplog."));
        }

        #[test]
        fn says_when_no_write_is_left_in_the_oplog_or_in_the_part_read() {
            let none = document_history(&[], Some(&object(json!({ "_id": int(7) }))));
            let empty = shown(&HistoryPageInput { history: Some(none.clone()), ..page_input() });
            assert_eq!(
                empty.body,
                HistoryBody::Empty {
                    text: "No write to this document is left in the oplog: it was last written before 1970-01-01 00:16:40."
                        .to_owned()
                }
            );
            let part = shown(&HistoryPageInput {
                history: Some(none),
                read: Some(ReadSummary { stop: stop(5000.0, false, false), writes: 0, duration_ms: 100.0 }),
                ..page_input()
            });
            assert_eq!(
                part.body,
                HistoryBody::Empty {
                    text: "No write to this document in the part of the oplog read: Load older reads further back."
                        .to_owned()
                }
            );
        }

        #[test]
        fn after_a_read_that_stopped_at_100_writes_says_where_it_stopped_and_offers_load_older() {
            let page = shown(&HistoryPageInput {
                read: Some(ReadSummary { stop: stop(15.0, false, false), writes: 100, duration_ms: 900.0 }),
                ..page_input()
            });
            let more = page.more.unwrap_or_else(|| unreachable!("Load older"));
            assert_eq!(
                more.text,
                "The oplog was read back to 1970-01-01 00:00:15. Older writes of this document may be in the rest."
            );
            assert_eq!(more.load_older.label, "Load older");
            assert_eq!(more.load_older.element, "history.read-writes@list");
            assert_eq!(more.load_older.args, json!({ "readBackTo": { "t": 15, "i": 0 } }));
            let timed_out = shown(&HistoryPageInput {
                read: Some(ReadSummary { stop: stop(15.0, false, true), writes: 10, duration_ms: 8000.0 }),
                ..page_input()
            });
            assert!(timed_out.more.is_some_and(|more| {
                more.text.starts_with("Reading stopped at the time limit: the oplog was read back to ")
            }));
        }

        #[test]
        fn disables_refresh_load_older_and_the_restore_buttons_while_loading_and_restoring_on_a_read_only_connection() {
            let loading = shown(&HistoryPageInput { status: HistoryStatus::Loading { older: true }, ..page_input() });
            assert_eq!(loading.toolbar.refresh.disabled, Some(true));
            assert_eq!(loading.loading_older.as_deref(), Some("Reading older entries of the oplog…"));
            let read_only = shown(&HistoryPageInput { read_only: true, ..page_input() });
            let rows = rows_of(&read_only);
            let restore = rows[1].restore.clone().unwrap_or_else(|| unreachable!("a restore button"));
            assert_eq!(restore.disabled, Some(true));
            assert_eq!(restore.tooltip.as_deref(), Some("The connection Local is read-only."));
            assert_eq!(rows[0].restore, None);
            let first = shown(&HistoryPageInput { status: HistoryStatus::Loading { older: false }, ..page_input() });
            assert_eq!(first.body, HistoryBody::Loading { text: "Reading the oplog…".to_owned() });
        }

        #[test]
        fn offers_insert_again_when_the_document_no_longer_exists() {
            let mut writes = three_writes();
            writes.push(write(json!({ "t": 40, "op": "d", "o": { "_id": int(7) } })));
            let history = document_history(&writes, None);
            let page = shown(&HistoryPageInput { history: Some(history), exists: false, ..page_input() });
            let rows = rows_of(&page);
            assert_eq!(rows[0].version.as_ref().map(|mark| mark.text.as_str()), Some("no document"));
            assert_eq!(rows[1].restore.as_ref().map(|restore| restore.label.as_str()), Some("Insert again…"));
        }

        #[test]
        fn opens_one_tab_for_the_document_and_refuses_go_to_with_no_document() {
            let target = Target::Collection {
                connection: local().saved.id.clone(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let context = context_of("history.show", mongo_state("replica-set"), target.clone());
            let opened =
                plan_of(&to_json(&plan(&context, &answers(json!({ "args": { "id": int(7), "idText": "7" } }))).ok()));
            let shows = json!({
                "kind": "page",
                "connection": local().saved.id.as_str(),
                "page": "history",
                "title": "History: 7",
                "database": "shop",
                "of": ["orders", "{\"$numberInt\":\"7\"}"],
            });
            assert_eq!(
                opened["after"],
                json!([
                    { "kind": "remember", "key": "history.show", "value": { "shows": shows, "at": js_number(context.now) } },
                    { "kind": "start", "feature": "tab.open", "target": to_json(&target), "args": { "shows": shows } },
                ])
            );
            let remembered = &opened["after"][0]["value"];
            let last = last_opened(Some(remembered)).unwrap_or_else(|| unreachable!("the page opened last"));
            assert_eq!(to_json(&last.shows), shows);
            assert_eq!(last.at, context.now);
            let on_tab = context_of("history.show", mongo_state("replica-set"), Target::Tab { tab: TabId::from("t1") });
            assert_json(
                &plan(&on_tab, &answers(json!({}))).ok(),
                &json!({
                    "kind": "refuse",
                    "code": "history.show/no-document",
                    "message": "Open a document of a collection first: a new document has no history yet.",
                }),
            );
        }
    }
}
