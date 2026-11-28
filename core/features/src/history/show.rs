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
use super::types::{
    CollectionCommand, DocumentHistory, DocumentVersion, VersionState, WriteGroup, WriteKind, object_of,
};
use super::update_changes::update_changes_text;
use super::version_detail::DetailControl;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, args_of, refuse, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::json_text;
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

        use crate::history::testing::{local, mongo_state};

        use datardo_shared::ids::TabId;

        fn int(value: i64) -> Json {
            json!({ "$numberInt": value.to_string() })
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
