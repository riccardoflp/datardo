//! Change streams (`watch.stream`, `mcp.debugging-tools`): on a collection, on a database, or on the whole
//! deployment (the database `admin` with no collection, or the option `allChangesForCluster`). Each reply is
//! `{ events, resumeToken }`, the change events as the server sent them and the stream's resume token after them.
//! Ported from `src/engines/mongodb/change-streams.ts`:
//!
//! - `watch` `[pipeline, options]` opens the stream, takes events until `limit` arrived, one is `invalidate`, or the
//!   time limit passed, and closes the stream before it replies (the MCP tool `watch_changes`).
//! - `openChangeStream` `[pipeline, options]` opens a stream the client keeps, and replies `{ cursor }`, its
//!   identifier; `changeStreamNext` `[cursor, most]` waits at most `maxAwaitTimeMS` for change events and replies with
//!   those that came, until the server has no more at once; `closeCursor` `[cursor]` closes it (Watch changes).
//!
//! The stream is the server's cursor of an `aggregate` with `$changeStream`, read with `getMore` and closed with
//! `killCursors` in a session of its own, as the TypeScript driver read it, so that closing it is done when the reply
//! leaves and the resume token is the one the server gives after each batch.

use crate::error::{EngineError, cancelled};
use crate::mongodb::call::{Call, KeptSession, SharedSession};
use crate::mongodb::errors::error_of;
use crate::mongodb::forms::{document, documents, plain_number, read_preference_of};
use crate::mongodb::handles::Kept;
use bson::{Bson, Document, doc};
use mongodb::options::SelectionCriteria;
use mongodb::{ClientSession, Database};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long `watch` waits for change events when the request gives no time limit, in milliseconds (R9.2).
pub const WATCH_WAIT_MS: u64 = 10_000;

/// How long the server waits for a change before it answers with none, when the options do not say (R9.2).
pub const MOST_AWAIT_MS: u64 = 1000;

/// The options of the stage `$changeStream`.
const STAGE_OPTIONS: [&str; 6] = [
    "fullDocument",
    "fullDocumentBeforeChange",
    "resumeAfter",
    "startAfter",
    "startAtOperationTime",
    "showExpandedEvents",
];

/// The session a stream is read in: its own, or the playground's session the request named.
enum StreamSession {
    Own(Box<ClientSession>),
    Shared(SharedSession),
}

/// A change stream: the server's cursor, what it buffered, and its resume token.
pub(crate) struct KeptChangeStream {
    db: Database,
    collection: String,
    criteria: Option<SelectionCriteria>,
    id: i64,
    buffer: VecDeque<Document>,
    post_batch_token: Option<Bson>,
    token: Bson,
    await_ms: Bson,
    batch_size: Option<Bson>,
    session: StreamSession,
}

/// The request's own session, when it runs in one: to read through its lock.
type Held<'a> = Option<(&'a SharedSession, &'a mut KeptSession)>;

/// Runs a command of the stream in its session.
async fn run(
    db: &Database,
    criteria: Option<SelectionCriteria>,
    session: &mut StreamSession,
    held: Held<'_>,
    command: Document,
) -> Result<Document, EngineError> {
    let mut action = db.run_command(command);
    if let Some(criteria) = criteria {
        action = action.selection_criteria(criteria);
    }
    let reply = match session {
        StreamSession::Own(own) => action.session(&mut **own).await,
        StreamSession::Shared(shared) => match held {
            Some((own, kept)) if Arc::ptr_eq(own, shared) => action.session(&mut kept.session).await,
            _ => {
                let shared = Arc::clone(shared);
                let mut kept = shared.lock().await;
                action.session(&mut kept.session).await
            }
        },
    };
    reply.map_err(|error| error_of(&error))
}

impl KeptChangeStream {
    /// Takes a batch of the server: its events, its cursor, and its resume token.
    fn take_batch(&mut self, cursor: &Document, field: &str) {
        self.id = match cursor.get("id") {
            Some(Bson::Int64(id)) => *id,
            Some(Bson::Int32(id)) => i64::from(*id),
            _ => 0,
        };
        let events = documents(cursor.get(field));
        if let Some(token) = cursor.get("postBatchResumeToken") {
            self.post_batch_token = Some(token.clone());
            if events.is_empty() {
                self.token = token.clone();
            }
        }
        self.buffer.extend(events);
    }

    /// The resume token after an event: the server's after the batch, once the batch is all read.
    fn taken(&mut self, event: &Document) {
        match (&self.post_batch_token, self.buffer.is_empty()) {
            (Some(token), true) => self.token = token.clone(),
            _ => self.token = event.get("_id").cloned().unwrap_or(Bson::Null),
        }
    }

    /// Whether the server's cursor is gone and nothing is buffered.
    fn is_dead(&self) -> bool {
        self.id == 0 && self.buffer.is_empty()
    }

    /// The next event: one buffered, else what one `getMore` brings within `maxAwaitTimeMS`; none when nothing came.
    async fn try_next(&mut self, held: Held<'_>) -> Result<Option<Document>, EngineError> {
        if self.buffer.is_empty() && self.id != 0 {
            let mut command = doc! { "getMore": self.id, "collection": self.collection.clone() };
            command.insert("maxTimeMS", self.await_ms.clone());
            if let Some(size) = &self.batch_size {
                command.insert("batchSize", size.clone());
            }
            let reply = run(&self.db, self.criteria.clone(), &mut self.session, held, command).await?;
            self.take_batch(&document(reply.get("cursor")), "nextBatch");
        }
        let Some(event) = self.buffer.pop_front() else { return Ok(None) };
        self.taken(&event);
        Ok(Some(event))
    }

    /// Closes the stream on the server.
    pub(crate) async fn close(&mut self) {
        self.buffer.clear();
        if self.id != 0 {
            let command = doc! { "killCursors": self.collection.clone(), "cursors": [self.id] };
            // A cursor that fails to close ends with its session on the server.
            let _ = run(&self.db, self.criteria.clone(), &mut self.session, None, command).await;
            self.id = 0;
        }
    }

    /// The reply of the events read.
    fn reply(&self, events: Vec<Document>) -> Bson {
        Bson::Document(doc! { "events": events, "resumeToken": self.token.clone() })
    }
}

/// Opens the stream of the request: on its collection, its database, or the whole deployment.
async fn open_stream(
    call: &mut Call<'_>,
    given: Option<&Bson>,
    await_ms: u64,
) -> Result<KeptChangeStream, EngineError> {
    let mut options = document(given);
    let all_changes = matches!(options.remove("allChangesForCluster"), Some(Bson::Boolean(true)));
    let mut stage = Document::new();
    for name in STAGE_OPTIONS {
        if let Some(value) = options.get(name).filter(|value| !matches!(value, Bson::Null)) {
            stage.insert(name, value.clone());
        }
    }
    let (db, target) = match call.collection() {
        Some(collection) => (call.db.clone(), Bson::from(collection)),
        None if all_changes || call.request.database == "admin" => {
            stage.insert("allChangesForCluster", true);
            (call.client.database("admin"), Bson::Int32(1))
        }
        None => (call.db.clone(), Bson::Int32(1)),
    };
    let mut pipeline = vec![doc! { "$changeStream": stage }];
    pipeline.extend(documents(call.arg(0)));
    let mut cursor = Document::new();
    let batch_size = options.get("batchSize").filter(|size| plain_number(Some(size)).is_some()).cloned();
    if let Some(size) = &batch_size {
        cursor.insert("batchSize", size.clone());
    }
    let mut command = doc! { "aggregate": target, "pipeline": pipeline, "cursor": cursor };
    for name in ["collation", "comment", "readConcern"] {
        if let Some(value) = options.get(name) {
            command.insert(name, value.clone());
        }
    }
    call.inherit_read_concern(&mut command);
    let criteria = match read_preference_of(options.get("readPreference"))? {
        Some(given) => Some(given),
        None if call.in_transaction() => None,
        None => db.selection_criteria().cloned(),
    };
    let await_ms = match options.get("maxAwaitTimeMS").filter(|value| plain_number(Some(value)).is_some()) {
        Some(given) => given.clone(),
        None => Bson::Int64(i64::try_from(await_ms).unwrap_or(i64::MAX)),
    };
    let session = match &call.shared_session {
        Some(shared) => StreamSession::Shared(Arc::clone(shared)),
        None => StreamSession::Own(Box::new(
            call.client.start_session().causal_consistency(false).await.map_err(|error| error_of(&error))?,
        )),
    };
    let token = options.get("startAfter").or_else(|| options.get("resumeAfter")).cloned().unwrap_or(Bson::Null);
    let mut stream = KeptChangeStream {
        db: db.clone(),
        collection: String::new(),
        criteria,
        id: 0,
        buffer: VecDeque::new(),
        post_batch_token: None,
        token,
        await_ms,
        batch_size,
        session,
    };
    let shared = call.shared_session.clone();
    let held = shared.as_ref().zip(call.session.as_deref_mut());
    let reply = run(&db, stream.criteria.clone(), &mut stream.session, held, command).await?;
    let cursor = document(reply.get("cursor"));
    let namespace = cursor.get_str("ns").unwrap_or_default().to_owned();
    if let Some((database, collection)) = namespace.split_once('.') {
        stream.db = call.client.database(database);
        stream.collection = collection.to_owned();
    }
    stream.take_batch(&cursor, "firstBatch");
    Ok(stream)
}

/// The change events of a stream, at most `most`: after a wait that gives none, `deadline` says whether to stop (none:
/// at once). An `invalidate` is the last. A read cancelled closes the stream.
async fn read_events(
    call: &mut Call<'_>,
    stream: &mut KeptChangeStream,
    most: usize,
    deadline: Option<Instant>,
) -> Result<Bson, EngineError> {
    let cancel = call.cancel.clone();
    let shared = call.shared_session.clone();
    let mut held = call.session.as_deref_mut();
    let reading = async {
        let mut events = Vec::new();
        while events.len() < most {
            let own = shared.as_ref().zip(held.as_deref_mut());
            match stream.try_next(own).await? {
                Some(event) => {
                    let invalidate = event.get_str("operationType").is_ok_and(|kind| kind == "invalidate");
                    events.push(event);
                    if invalidate {
                        break;
                    }
                }
                None => {
                    if deadline.is_none_or(|deadline| Instant::now() >= deadline) || stream.is_dead() {
                        break;
                    }
                }
            }
        }
        Ok::<_, EngineError>(events)
    };
    let outcome = tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        events = reading => Some(events),
    };
    match outcome {
        Some(events) => Ok(stream.reply(events?)),
        None => {
            stream.close().await;
            Err(cancelled())
        }
    }
}

/// `watch`: the change events of a stream opened and closed for this request.
async fn watch_once(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let wait_ms = call.request.time_limit_ms.unwrap_or(WATCH_WAIT_MS);
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let given = call.arg(1).cloned();
    let mut stream = open_stream(call, given.as_ref(), MOST_AWAIT_MS.min(wait_ms.max(1))).await?;
    let limit = call.limit;
    let read = read_events(call, &mut stream, limit, Some(deadline)).await;
    stream.close().await;
    read
}

/// Carries out a method of change streams; none when the method is not one of them.
pub(crate) async fn change_stream_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let reply = match call.request.method.as_str() {
        "watch" => watch_once(call).await,
        "openChangeStream" => {
            let given = call.arg(1).cloned();
            match open_stream(call, given.as_ref(), MOST_AWAIT_MS).await {
                Ok(stream) => call
                    .handles
                    .keep(Kept::ChangeStream(Arc::new(tokio::sync::Mutex::new(stream))))
                    .map(|id| Bson::Document(doc! { "cursor": id })),
                Err(error) => Err(error),
            }
        }
        "changeStreamNext" => match call.handles.change_stream(call.arg(0)) {
            Ok(kept) => {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let most = match plain_number(call.arg(1)) {
                    Some(asked) if asked > 0.0 => (asked as usize).min(call.limit),
                    _ => call.limit,
                };
                let mut stream = kept.lock().await;
                read_events(call, &mut stream, most, None).await
            }
            Err(error) => Err(error),
        },
        _ => return None,
    };
    Some(reply)
}
