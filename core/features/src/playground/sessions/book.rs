//! Ported from `src/features/playground/sessions/book.ts`
//! The sessions of one run, as the core keeps them (`playground.sessions`): which are open, which have a transaction,
//! and the writes of each transaction that wait for its commit before they are published for redis-oplog
//! (`oplog.playground-writes`). Each change gives a new book; the core carries out on the driver what each says.
//! Ported from Mongoster's `ShellSession.pending`, `sink`, `publish` and `Shell.closeSessions`.

use crate::playground::text::sessions as text_sessions;
use crate::playground::writes::PlaygroundWrite;
use serde::{Deserialize, Serialize};

/// A session of the run.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenSession {
    /// Its number in the run, which the calls made in it carry.
    pub id: u64,
    /// Whether a transaction is open in it.
    pub in_transaction: bool,
    /// Whether it has ended.
    pub ended: bool,
    /// The writes of its transaction, waiting for the commit, in order.
    pub pending: Vec<PlaygroundWrite>,
}

/// The sessions of a run.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct SessionBook {
    /// The sessions.
    pub sessions: Vec<OpenSession>,
    /// The run was stopped: no session starts, and the sessions were closed once.
    pub cancelled: bool,
}

/// Why the sessions still open are closed: the script ended, failed, or was stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseReason {
    /// The script ended.
    End,
    /// The script failed.
    Error,
    /// The run was stopped.
    Cancel,
}

/// The book of a run that has started no session.
#[must_use]
pub fn empty_book() -> SessionBook {
    SessionBook { sessions: Vec::new(), cancelled: false }
}

fn changed(book: &SessionBook, id: u64, change: impl Fn(&OpenSession) -> OpenSession) -> SessionBook {
    SessionBook {
        sessions: book.sessions.iter().map(|each| if each.id == id { change(each) } else { each.clone() }).collect(),
        cancelled: book.cancelled,
    }
}

/// A session started: its number, and the book with it.
#[derive(Clone, PartialEq, Debug)]
pub struct Started {
    /// The book with it.
    pub book: SessionBook,
    /// Its number.
    pub id: u64,
}

/// A session started: its number, and the book with it.
#[must_use]
pub fn started(book: &SessionBook) -> Started {
    let id = book.sessions.iter().map(|each| each.id).fold(0, u64::max) + 1;
    let mut sessions = book.sessions.clone();
    sessions.push(OpenSession { id, in_transaction: false, ended: false, pending: Vec::new() });
    Started { book: SessionBook { sessions, cancelled: book.cancelled }, id }
}

/// `startTransaction()`, or a new attempt of `withTransaction`: the writes of an attempt before are dropped.
#[must_use]
pub fn transaction_started(book: &SessionBook, id: u64) -> SessionBook {
    changed(book, id, |session| OpenSession { in_transaction: true, pending: Vec::new(), ..session.clone() })
}

/// A write made: the book, and the write to publish now when it is not in a transaction.
#[derive(Clone, PartialEq, Debug)]
pub struct Written {
    /// The book.
    pub book: SessionBook,
    /// The write to publish now.
    pub publish_now: Option<PlaygroundWrite>,
}

/// A write to documents made: in a transaction it waits for the commit; otherwise it is published now. The write
/// carries the session it was made in, when it was.
#[must_use]
pub fn written(book: &SessionBook, write: PlaygroundWrite) -> Written {
    let session = book.sessions.iter().find(|each| Some(each.id) == write.session);
    match session {
        Some(session) if session.in_transaction => {
            let id = session.id;
            let book = changed(book, id, |each| {
                let mut pending = each.pending.clone();
                pending.push(write.clone());
                OpenSession { pending, ..each.clone() }
            });
            Written { book, publish_now: None }
        }
        _ => Written { book: book.clone(), publish_now: Some(write) },
    }
}

/// A transaction committed: the book, and its writes to publish, in order.
#[derive(Clone, PartialEq, Debug)]
pub struct Committed {
    /// The book.
    pub book: SessionBook,
    /// The writes to publish.
    pub publish: Vec<PlaygroundWrite>,
}

/// `commitTransaction()` succeeded: the writes of the transaction to publish, in order.
#[must_use]
pub fn committed(book: &SessionBook, id: u64) -> Committed {
    let publish = book.sessions.iter().find(|each| each.id == id).map(|each| each.pending.clone()).unwrap_or_default();
    let book =
        changed(book, id, |session| OpenSession { in_transaction: false, pending: Vec::new(), ..session.clone() });
    Committed { book, publish }
}

/// `abortTransaction()`, or a commit that failed: its writes are dropped, never published.
#[must_use]
pub fn aborted(book: &SessionBook, id: u64) -> SessionBook {
    changed(book, id, |session| OpenSession { in_transaction: false, pending: Vec::new(), ..session.clone() })
}

/// `endSession()`: a transaction still open is aborted first.
#[must_use]
pub fn ended(book: &SessionBook, id: u64) -> SessionBook {
    changed(book, id, |session| OpenSession {
        in_transaction: false,
        ended: true,
        pending: Vec::new(),
        ..session.clone()
    })
}

fn why(reason: CloseReason) -> &'static str {
    match reason {
        CloseReason::End => text_sessions::AT_THE_END,
        CloseReason::Error => text_sessions::AFTER_THE_ERROR,
        CloseReason::Cancel => text_sessions::BECAUSE_CANCELLED,
    }
}

/// What closing the sessions still open does: the transactions to abort, the sessions to end, and the notes.
#[derive(Clone, PartialEq, Debug)]
pub struct Closing {
    /// The book after.
    pub book: SessionBook,
    /// The sessions whose transaction is aborted, never committed.
    pub abort: Vec<u64>,
    /// Every session still open, ended after the aborts.
    pub end: Vec<u64>,
    /// The notes the output ends with.
    pub notes: Vec<String>,
}

/// When the script ends, fails or is stopped: every session still open is ended, a transaction still open aborted,
/// and the output says so. After a stop, closing again does nothing.
#[must_use]
pub fn closed(book: &SessionBook, reason: CloseReason) -> Closing {
    if book.cancelled {
        return Closing { book: book.clone(), abort: Vec::new(), end: Vec::new(), notes: Vec::new() };
    }
    let open: Vec<&OpenSession> = book.sessions.iter().filter(|each| !each.ended).collect();
    let abort: Vec<u64> = open.iter().filter(|each| each.in_transaction).map(|each| each.id).collect();
    let sessions = open.len() - abort.len();
    let mut notes = Vec::new();
    if !abort.is_empty() {
        notes.push(text_sessions::transactions_aborted(abort.len() as u64, why(reason)));
    }
    if sessions != 0 {
        notes.push(text_sessions::sessions_ended(sessions as u64));
    }
    let after = SessionBook {
        cancelled: reason == CloseReason::Cancel,
        sessions: book
            .sessions
            .iter()
            .map(|each| OpenSession { in_transaction: false, ended: true, pending: Vec::new(), ..each.clone() })
            .collect(),
    };
    Closing { book: after, abort, end: open.iter().map(|each| each.id).collect(), notes }
}
