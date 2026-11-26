//! Ported from `src/main/history-reads.ts`
//!
//! The read of a document history the page starts (`history.read-writes`, the app action `history.read`): whether there
//! is an oplog and how far back it goes (`history.oplog-window`), then the windows of the oplog one after the other as
//! the rules of `history.read-writes` say, the document as it is now (`document.read`), and the operations of the undo
//! history that wrote it (`undo.writes-of`, for `history.own-writes`). Nothing is read but the oplog, the document and
//! Datardo's own files of the undo history; nothing is written.
//!
//! A refusal (a standalone server, a view, the oplog not readable, the first window too slow) is given back as data,
//! for the page to show in place of its list; an error of the server is given back with its message.

use crate::app_reads::{Sent, context, send, send_all};
use crate::services::Services;
use datardo_features::document::read as document_read;
use datardo_features::history::oplog_window::{self, OplogEnds, OplogWindow, Refusal};
use datardo_features::history::own_writes::{RecordedChange, RecordedOperation, RecordedSpan, recorded_span};
use datardo_features::history::read_writes::{
    HistoryDocument, HistoryRead, OplogTime, ReadStep, ReadStop, WindowArgs, WindowFailed, after_window, first_window,
    window_failed, window_request, window_writes,
};
use datardo_features::history::types::{DocumentWrite, object_of};
use datardo_features::history::versions::document_history;
use datardo_features::undo::types::{DocumentRecord, OperationRecords, UndoEntry};
use datardo_features::undo::writes_of::{
    DocumentPlace, History, RecordsByOperation, TimeRange, WriteKind as UndoWriteKind, writes_of,
};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::undo::UndoPlace;
use datardo_shared::target::Target;
use datardo_storage::undo::{OperationFile, read_operation_file};
use serde_json::json;
use std::collections::HashSet;

/// The document the page reads the history of, and where the read before stopped.
#[derive(Clone, PartialEq, Debug)]
pub struct Asked {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The `_id`, canonical Extended JSON.
    pub id: Json,
    /// Where the read before stopped.
    pub read_back_to: Option<OplogTime>,
}

/// The document asked for.
///
/// # Errors
/// When the arguments do not name a connection, a database and a collection.
pub fn asked_of(args: &Json) -> Result<Asked, Thrown> {
    let fields = object_of(Some(args));
    let text = |name: &str| fields.get(name).and_then(Json::as_str).map(str::to_owned);
    let (Some(connection), Some(database), Some(collection)) =
        (text("connection"), text("database"), text("collection"))
    else {
        return Err(Thrown::message("history.read-writes needs a connection, a database, a collection and an _id."));
    };
    let back = object_of(fields.get("readBackTo"));
    let read_back_to = match (back.get("t").and_then(Json::as_f64), back.get("i").and_then(Json::as_f64)) {
        (Some(t), Some(i)) => Some(OplogTime { t, i }),
        _ => None,
    };
    let id = fields.get("id").cloned().unwrap_or(Json::Null);
    Ok(Asked { connection, database, collection, id, read_back_to })
}

fn refused(refusal: &Refusal) -> HistoryRead {
    HistoryRead::Refused { code: refusal.code.to_string(), message: refusal.message.clone() }
}

fn place_json(asked: &Asked) -> Json {
    json!({ "connection": asked.connection, "database": asked.database, "collection": asked.collection })
}

/// What the windows of one read found, or the refusal that ends it.
enum Windows {
    Found { writes: Vec<DocumentWrite>, stop: ReadStop },
    Refused(Refusal),
}

/// The windows of one read, as `history.read-writes` drives them: the writes found and where the read stopped.
async fn read_windows(
    services: &Services,
    first: Option<WindowArgs>,
    start: OplogTime,
    cancel: &CancellationToken,
) -> Result<Windows, Thrown> {
    let mut writes = Vec::new();
    let mut window = first;
    while let Some(current) = window {
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let request = ConnectionRequest {
            connection: ConnectionId::from(current.connection.as_str()),
            request: EngineRequest::Mongodb(window_request(&current, services.now())),
        };
        let reply = match send(services, &request, cancel).await {
            Ok(reply) => reply,
            Err(error) if error.is_cancelled() => return Err(error),
            Err(error) => {
                return match window_failed(&current, &error.to_json()) {
                    None => Err(error),
                    Some(WindowFailed::Refused(refusal)) => Ok(Windows::Refused(refusal)),
                    Some(WindowFailed::Step(ReadStep::Stop { stop })) => Ok(Windows::Found { writes, stop }),
                    Some(WindowFailed::Step(ReadStep::Next { .. })) => Ok(Windows::Found {
                        writes,
                        stop: ReadStop { read_back_to: current.to, complete: false, timed_out: true },
                    }),
                };
            }
        };
        let found = window_writes(&[reply], &to_json(&current));
        writes.extend(found.writes.iter().cloned());
        match after_window(&current, &found, services.now()) {
            ReadStep::Stop { stop } => return Ok(Windows::Found { writes, stop }),
            ReadStep::Next { args } => window = Some(args),
        }
    }
    Ok(Windows::Found { writes, stop: ReadStop { read_back_to: start, complete: true, timed_out: false } })
}

/// The undo operations on the collection, with those that undid them, whose files are worth reading.
#[must_use]
pub fn entries_around<'a>(entries: &'a [UndoEntry], asked: &Asked, span: RecordedSpan) -> Vec<&'a UndoEntry> {
    let near: Vec<&UndoEntry> = entries
        .iter()
        .filter(|entry| match &entry.place {
            UndoPlace::Mongodb { database, collection } => {
                entry.connection == asked.connection.as_str()
                    && *database == asked.database
                    && *collection == asked.collection
                    && entry.time >= span.from
                    && entry.time <= span.to
            }
            UndoPlace::Redis { .. } => false,
        })
        .collect();
    let ids: HashSet<&str> = near.iter().map(|entry| entry.id.as_str()).collect();
    let undoing = entries.iter().filter(|entry| entry.undo_of.as_ref().is_some_and(|of| ids.contains(of.as_str())));
    near.iter().copied().chain(undoing).collect()
}

fn recorded_change(kind: UndoWriteKind) -> RecordedChange {
    match kind {
        UndoWriteKind::Inserted => RecordedChange::Inserted,
        UndoWriteKind::Updated => RecordedChange::Updated,
        UndoWriteKind::Deleted => RecordedChange::Deleted,
    }
}

/// The documents an operation's file records, when it can be read.
fn documents_of_file(services: &Services, id: &str) -> Option<Vec<DocumentRecord>> {
    let Ok(OperationFile::Read(content)) = read_operation_file(&services.data_folder, id) else {
        return None;
    };
    let docs = content.get("docs").filter(|docs| docs.is_array())?;
    serde_json::from_value(docs.clone()).ok()
}

/// The operations of the undo history that wrote the document between the times of the writes found.
fn recorded_of(
    services: &Services,
    asked: &Asked,
    writes: &[DocumentWrite],
    current: Option<&JsonObject>,
) -> Vec<RecordedOperation> {
    let Some(span) = recorded_span(&document_history(writes, current).versions) else {
        return Vec::new();
    };
    let state = services.state.get();
    let operations = &state.undo.entries;
    let mut records = RecordsByOperation::new();
    for entry in entries_around(operations, asked, span) {
        if let Some(docs) = documents_of_file(services, entry.id.as_str()) {
            records.insert(entry.id.0.clone(), OperationRecords::Documents { docs });
        }
    }
    let place = DocumentPlace {
        connection: ConnectionId::from(asked.connection.as_str()),
        database: asked.database.clone(),
        collection: asked.collection.clone(),
    };
    let history = History { operations, records: &records };
    writes_of(history, &place, &asked.id, TimeRange { from: span.from, to: span.to })
        .into_iter()
        .map(|write| RecordedOperation { title: write.title, time: write.time, did: recorded_change(write.kind) })
        .collect()
}

/// One read whose errors are those of the server: the outcome, or the error that ends it.
async fn read(
    services: &Services,
    asked: &Asked,
    started_at: f64,
    cancel: &CancellationToken,
) -> Result<HistoryRead, Thrown> {
    let target = Target::Collection {
        connection: ConnectionId::from(asked.connection.as_str()),
        database: asked.database.clone(),
        collection: asked.collection.clone(),
    };
    let context = context(services, "history.read-writes", target);
    let place = place_json(asked);
    let start = oplog_window::request(&context, &place).map_err(|failure| Thrown::message(failure.message))?;
    let replies = match send_all(services, start, cancel).await {
        Ok(Sent::Replies(replies)) => replies,
        Ok(Sent::Refused { code, message }) => return Ok(HistoryRead::Refused { code, message }),
        Err(error) if error.is_cancelled() => return Err(error),
        Err(error) => {
            return oplog_window::oplog_read_refusal(&error.to_json()).map(|refusal| refused(&refusal)).ok_or(error);
        }
    };
    let (first, last) = match oplog_window::oplog_window(&replies, &place) {
        OplogWindow::Refused { refusal } => return Ok(refused(&refusal)),
        OplogWindow::Window { first, last } => (first, last),
    };
    let oplog = OplogEnds { first, last };
    let document = HistoryDocument {
        connection: asked.connection.clone(),
        database: asked.database.clone(),
        collection: asked.collection.clone(),
        id: asked.id.clone(),
    };
    let window = first_window(&document, &oplog, asked.read_back_to, started_at);
    // With no window to read, the read before reached the oplog's first oplog entry, or the oplog is empty.
    let start = asked.read_back_to.unwrap_or(OplogTime { t: first.map_or(0.0, |first| first.t), i: 0.0 });
    let (writes, stop) = match read_windows(services, window, start, cancel).await? {
        Windows::Refused(refusal) => return Ok(refused(&refusal)),
        Windows::Found { writes, stop } => (writes, stop),
    };
    let mut asked_document = place;
    if let Some(fields) = asked_document.as_object_mut() {
        fields.insert("id".to_owned(), asked.id.clone());
    }
    let start =
        document_read::request(&context, &asked_document).map_err(|failure| Thrown::message(failure.message))?;
    let current = match send_all(services, start, cancel).await? {
        Sent::Refused { .. } => None,
        Sent::Replies(replies) => document_read::document_of_reply(replies.first()).as_object().cloned(),
    };
    let recorded = recorded_of(services, asked, &writes, current.as_ref());
    Ok(HistoryRead::Read { oplog, writes, stop, duration_ms: services.now() - started_at, current, recorded })
}

/// `history.read` `{ connection, database, collection, id, readBackTo? }`: one read of the history of a document.
///
/// # Errors
/// Arguments that name no document, or [`Thrown::Cancelled`]; an error of the server is the read's `error`.
pub async fn read_history(services: &Services, args: &Json, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let asked = asked_of(args)?;
    let started_at = services.now();
    match read(services, &asked, started_at, cancel).await {
        Ok(read) => Ok(to_json(&read)),
        Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
        Err(error) => Ok(to_json(&HistoryRead::Error { message: error.text() })),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::state::undo::OperationId;

    fn entry(id: &str, time: f64, collection: &str, undo_of: Option<&str>) -> UndoEntry {
        UndoEntry {
            id: OperationId::from(id),
            time,
            connection: ConnectionId::from("c-1"),
            connection_name: "Local".to_owned(),
            title: format!("Edit {id}"),
            inserted: 0,
            updated: 1,
            deleted: 0,
            size: 10,
            undone: None,
            undo_of: undo_of.map(OperationId::from),
            place: UndoPlace::Mongodb { database: "shop".to_owned(), collection: collection.to_owned() },
        }
    }

    mod history_read {
        use super::*;

        #[test]
        fn reads_the_document_and_where_the_read_before_stopped() {
            let asked = asked_of(&json!({ "connection": "c-1", "database": "shop", "collection": "orders",
                "id": { "$numberInt": "1" }, "readBackTo": { "t": 1700, "i": 3 } }))
            .unwrap();
            assert_eq!(asked.read_back_to, Some(OplogTime { t: 1700.0, i: 3.0 }));
            assert_eq!(asked.id, json!({ "$numberInt": "1" }));
            let failed = asked_of(&json!({ "connection": "c-1" })).unwrap_err();
            assert_eq!(failed.text(), "history.read-writes needs a connection, a database, a collection and an _id.");
        }

        #[test]
        fn reads_the_files_of_the_operations_near_the_writes_and_of_their_undos() {
            let asked = asked_of(&json!({ "connection": "c-1", "database": "shop", "collection": "orders" })).unwrap();
            let entries = vec![
                entry("u-3", 5_000.0, "orders", Some("u-1")),
                entry("u-2", 2_000.0, "other", None),
                entry("u-1", 1_000.0, "orders", None),
                entry("u-0", 10.0, "orders", None),
            ];
            let near: Vec<&str> = entries_around(&entries, &asked, RecordedSpan { from: 500.0, to: 6_000.0 })
                .iter()
                .map(|each| each.id.as_str())
                .collect();
            assert_eq!(near, ["u-3", "u-1", "u-3"]);
        }
    }
}
