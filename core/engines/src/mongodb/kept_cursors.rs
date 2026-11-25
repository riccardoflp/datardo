//! Cursors a client keeps between requests, for a playground that reads a cursor a batch at a time (`next`,
//! `hasNext`, `forEach`). Ported from `src/engines/mongodb/kept-cursors.ts`:
//!
//! - `openCursor` `[of, arguments, shape]`: `of` is `find` (on the request's collection) or `aggregate` (on it, or
//!   on the database without one), `arguments` those of the engine's `find` `[filter, options]` or `aggregate`
//!   `[pipeline, options]`, and `shape` the steps `{ method, arguments }` of mongosh's cursor (`sort`, `limit`,
//!   `skip`, `project`, `hint`, …). Replies `{ cursor }`, its identifier; nothing is read yet.
//! - `cursorNext` `[cursor, count]`: the next documents, at most `count` and the request's limit, as `{ documents,
//!   exhausted }`.
//! - `cursorNextBytes` `[cursor, count]`: the same, of a cursor opened with `{ raw: true }` in its options, each
//!   document as a BSON binary of its bytes as stored, for a backup that writes them as they are.
//! - `cursorHasNext` `[cursor]`: `{ hasNext }`. `cursorExplain` `[cursor, verbosity]`: the explain of its query.
//! - `closeCursor` `[cursor]`: closes a cursor or a change stream and forgets it; `{ closed }` says whether it was
//!   open.
//!
//! A cursor kept is given neither the request's token nor its time limit, which end with the request; its shape may
//! give `maxTimeMS`. A read cancelled closes the cursor.

use crate::error::{EngineError, cancelled};
use crate::mongodb::call::{Call, KeptSession, SharedSession};
use crate::mongodb::commands::{aggregate_command, find_command, sort_of};
use crate::mongodb::ejson::js_number_bson;
use crate::mongodb::errors::error_of;
use crate::mongodb::forms::{document, documents, plain_number, read_preference_of};
use crate::mongodb::handles::{Kept, close_kept};
use bson::spec::BinarySubtype;
use bson::{Binary, Bson, Document, RawDocumentBuf, doc};
use mongodb::options::SelectionCriteria;
use mongodb::{ClientSession, Cursor, Database, SessionCursor};
use std::sync::Arc;

/// Where a cursor kept is: not opened yet, open, or closed.
enum State {
    Waiting,
    Open(Cursor<Document>),
    InSession(SessionCursor<Document>),
    Closed,
}

/// A cursor kept: its command, opened on the first read.
pub(crate) struct KeptCursor {
    db: Database,
    command: Document,
    criteria: Option<SelectionCriteria>,
    session: Option<SharedSession>,
    /// Whether its options asked for the documents as BSON bytes.
    raw: bool,
    state: State,
    /// A document read by `cursorHasNext`, which the next read gives first.
    peeked: Option<RawDocumentBuf>,
}

impl KeptCursor {
    /// A cursor of `command` on `db`, not opened yet.
    pub(crate) fn new(
        db: Database,
        command: Document,
        criteria: Option<SelectionCriteria>,
        session: Option<SharedSession>,
    ) -> Self {
        Self { db, command, criteria, session, raw: false, state: State::Waiting, peeked: None }
    }

    /// Closes the cursor: the server's is killed in the background, and reads give nothing more.
    pub(crate) fn close(&mut self) {
        self.state = State::Closed;
        self.peeked = None;
    }

    async fn next_without_session(&mut self) -> Result<Option<RawDocumentBuf>, EngineError> {
        if matches!(self.state, State::Waiting) {
            let mut action = self.db.run_cursor_command(self.command.clone());
            if let Some(criteria) = self.criteria.clone() {
                action = action.selection_criteria(criteria);
            }
            self.state = State::Open(action.await.map_err(|error| error_of(&error))?);
        }
        let State::Open(cursor) = &mut self.state else { return Ok(None) };
        if cursor.advance().await.map_err(|error| error_of(&error))? {
            Ok(Some(cursor.current().to_owned()))
        } else {
            Ok(None)
        }
    }

    async fn next_in(&mut self, session: &mut ClientSession) -> Result<Option<RawDocumentBuf>, EngineError> {
        if matches!(self.state, State::Waiting) {
            let mut action = self.db.run_cursor_command(self.command.clone());
            if let Some(criteria) = self.criteria.clone() {
                action = action.selection_criteria(criteria);
            }
            self.state = State::InSession(action.session(&mut *session).await.map_err(|error| error_of(&error))?);
        }
        let State::InSession(cursor) = &mut self.state else { return Ok(None) };
        if cursor.advance(session).await.map_err(|error| error_of(&error))? {
            Ok(Some(cursor.current().to_owned()))
        } else {
            Ok(None)
        }
    }

    /// The next document, as its bytes; none once the cursor is exhausted or closed. A cursor of a session reads in
    /// it, through the request's lock when the request runs in the same session.
    async fn next(
        &mut self,
        own: Option<(&SharedSession, &mut KeptSession)>,
    ) -> Result<Option<RawDocumentBuf>, EngineError> {
        if let Some(peeked) = self.peeked.take() {
            return Ok(Some(peeked));
        }
        let Some(shared) = self.session.clone() else {
            return self.next_without_session().await;
        };
        if let Some((held, kept)) = own
            && Arc::ptr_eq(held, &shared)
        {
            return self.next_in(&mut kept.session).await;
        }
        let mut kept = shared.lock().await;
        self.next_in(&mut kept.session).await
    }
}

fn unavailable(method: &str) -> EngineError {
    EngineError::new(format!("cursor.{method}() is not available on this cursor"))
}

fn number_of(value: Option<&Bson>, method: &str) -> Result<f64, EngineError> {
    plain_number(value).ok_or_else(|| EngineError::new(format!("cursor.{method}() takes a number")))
}

/// One step of the shape of mongosh's cursor, applied to the command of `find`; `pretty` and `map` change nothing.
fn shaped_find(command: &mut Document, method: &str, value: Option<&Bson>) -> Result<(), EngineError> {
    match method {
        "sort" => {
            command.insert("sort", sort_of(&Bson::Document(document(value)))?);
        }
        "limit" | "skip" | "maxTimeMS" | "batchSize" => {
            command.insert(method, js_number_bson(number_of(value, method)?));
        }
        "project" | "projection" => {
            command.insert("projection", document(value));
        }
        "hint" => {
            let hint = match value {
                Some(Bson::String(name)) => Bson::String(name.clone()),
                other => Bson::Document(document(other)),
            };
            command.insert("hint", hint);
        }
        "collation" => {
            command.insert("collation", document(value));
        }
        "comment" => {
            let comment = match value {
                Some(Bson::String(text)) => text.clone(),
                Some(other) => crate::mongodb::ejson::to_canonical(other).to_string(),
                None => "undefined".to_owned(),
            };
            command.insert("comment", comment);
        }
        "allowDiskUse" => {
            command.insert("allowDiskUse", !matches!(value, Some(Bson::Boolean(false))));
        }
        "pretty" | "map" => {}
        _ => return Err(unavailable(method)),
    }
    Ok(())
}

/// One step of the shape applied to the command of `aggregate`: a sort, a limit, a skip or a projection is a stage
/// added to its pipeline, as the driver added it.
fn shaped_aggregate(command: &mut Document, method: &str, value: Option<&Bson>) -> Result<(), EngineError> {
    let stage = match method {
        "sort" => doc! { "$sort": sort_of(&Bson::Document(document(value)))? },
        "limit" => doc! { "$limit": js_number_bson(number_of(value, method)?) },
        "skip" => doc! { "$skip": js_number_bson(number_of(value, method)?) },
        "project" | "projection" => doc! { "$project": document(value) },
        "maxTimeMS" => {
            command.insert("maxTimeMS", js_number_bson(number_of(value, method)?));
            return Ok(());
        }
        "batchSize" => {
            let size = js_number_bson(number_of(value, method)?);
            if let Ok(cursor) = command.get_document_mut("cursor") {
                cursor.insert("batchSize", size);
            }
            return Ok(());
        }
        "pretty" | "map" => return Ok(()),
        _ => return Err(unavailable(method)),
    };
    if let Ok(pipeline) = command.get_array_mut("pipeline") {
        pipeline.push(Bson::Document(stage));
    }
    Ok(())
}

/// The cursor of `openCursor`, its shape applied.
fn opened(call: &Call<'_>) -> Result<KeptCursor, EngineError> {
    let of = call.arg(0);
    let given = match call.arg(1) {
        Some(Bson::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    let mut options = document(given.get(1));
    let raw = matches!(options.remove("raw"), Some(Bson::Boolean(true)));
    let criteria = match read_preference_of(options.get("readPreference"))? {
        Some(given) => Some(given),
        None if call.in_transaction() => None,
        None => call.db.selection_criteria().cloned(),
    };
    let is_find = matches!(of, Some(Bson::String(of)) if of == "find");
    let mut command = match (of, call.collection()) {
        (Some(Bson::String(of)), Some(collection)) if of == "find" => {
            find_command(collection, document(given.first()), &options)?
        }
        (Some(Bson::String(of)), collection) if of == "aggregate" => {
            let target = collection.map_or(Bson::Int32(1), Bson::from);
            aggregate_command(target, documents(given.first()), &options)
        }
        _ => {
            return Err(EngineError::new("openCursor opens the cursor of find, on a collection, or of aggregate."));
        }
    };
    call.inherit_read_concern(&mut command);
    for step in documents(call.arg(2)) {
        let method = match step.get("method") {
            Some(Bson::String(method)) => method.clone(),
            Some(other) => other.to_string(),
            None => "undefined".to_owned(),
        };
        let value = match step.get("arguments") {
            Some(Bson::Array(values)) => values.first().cloned(),
            _ => None,
        };
        if is_find {
            shaped_find(&mut command, &method, value.as_ref())?;
        } else {
            shaped_aggregate(&mut command, &method, value.as_ref())?;
        }
    }
    let mut cursor = KeptCursor::new(call.db.clone(), command, criteria, call.shared_session.clone());
    cursor.raw = raw;
    Ok(cursor)
}

/// Reads up to `most` documents, or none more when cancelled, which closes the cursor.
async fn read(call: &mut Call<'_>, cursor: &mut KeptCursor, most: usize) -> Result<Vec<RawDocumentBuf>, EngineError> {
    let cancel = call.cancel.clone();
    let shared = call.shared_session.clone();
    let mut held = call.session.as_deref_mut();
    let reading = async {
        let mut read = Vec::new();
        while read.len() < most {
            let own = shared.as_ref().zip(held.as_deref_mut());
            match cursor.next(own).await? {
                Some(document) => read.push(document),
                None => break,
            }
        }
        Ok(read)
    };
    let outcome = tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        read = reading => Some(read),
    };
    match outcome {
        Some(read) => read,
        None => {
            cursor.close();
            Err(cancelled())
        }
    }
}

/// `cursorNext` and `cursorNextBytes`: `{ documents, exhausted }`.
async fn next_documents(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let kept = call.handles.cursor(call.arg(0))?;
    let mut cursor = kept.lock().await;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let most = match plain_number(call.arg(1)) {
        Some(asked) if asked > 0.0 => (asked as usize).min(call.limit),
        _ => call.limit,
    };
    let bytes = call.request.method == "cursorNextBytes";
    if bytes && !cursor.raw {
        return Err(EngineError::new("cursorNextBytes reads a cursor opened with { raw: true }."));
    }
    let read = read(call, &mut cursor, most).await?;
    let exhausted = read.len() < most;
    let documents = read
        .into_iter()
        .map(|raw| {
            if bytes {
                Ok(Bson::Binary(Binary { subtype: BinarySubtype::Generic, bytes: raw.into_bytes() }))
            } else {
                Document::try_from(raw.as_ref())
                    .map(Bson::Document)
                    .map_err(|error| EngineError::new(error.to_string()))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Bson::Document(doc! { "documents": documents, "exhausted": exhausted }))
}

/// `cursorHasNext`: `{ hasNext }`; the document read to know is given by the next read.
async fn has_next(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let kept = call.handles.cursor(call.arg(0))?;
    let mut cursor = kept.lock().await;
    let mut read = read(call, &mut cursor, 1).await?;
    let next = read.pop();
    let has_next = next.is_some();
    cursor.peeked = next;
    Ok(Bson::Document(doc! { "hasNext": has_next }))
}

/// `cursorExplain`: the command `explain` of the cursor's query, with its verbosity.
async fn explained(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let kept = call.handles.cursor(call.arg(0))?;
    let (db, command, criteria) = {
        let cursor = kept.lock().await;
        (cursor.db.clone(), cursor.command.clone(), cursor.criteria.clone())
    };
    let verbosity = match call.arg(1) {
        Some(Bson::String(verbosity)) => verbosity.clone(),
        Some(Bson::Boolean(true)) => "allPlansExecution".to_owned(),
        _ => "queryPlanner".to_owned(),
    };
    call.command_on(&db, doc! { "explain": command, "verbosity": verbosity }, criteria).await.map(Bson::Document)
}

/// `closeCursor`: closes a cursor or a change stream and forgets it.
async fn closed(call: &mut Call<'_>) -> Bson {
    let kept = call.handles.release(call.arg(0));
    let was_open = kept.is_some();
    if let Some(kept) = kept {
        close_kept(kept).await;
    }
    Bson::Document(doc! { "closed": was_open })
}

/// Carries out a method of the cursors kept; none when the method is not one of them.
pub(crate) async fn kept_cursor_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let reply = match call.request.method.as_str() {
        "openCursor" => opened(call).and_then(|cursor| {
            let id = call.handles.keep(Kept::Cursor(Arc::new(tokio::sync::Mutex::new(cursor))))?;
            Ok(Bson::Document(doc! { "cursor": id }))
        }),
        "cursorNext" | "cursorNextBytes" => next_documents(call).await,
        "cursorHasNext" => has_next(call).await,
        "cursorExplain" => explained(call).await,
        "closeCursor" => Ok(closed(call).await),
        _ => return None,
    };
    Some(reply)
}
