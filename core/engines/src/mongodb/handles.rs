//! What a MongoDB client keeps between requests, each by an identifier the engine gives: the cursors a playground
//! reads a batch at a time, the change streams of Watch changes, the sessions of a playground
//! (`playground.sessions`), and the downloads of GridFS files. The runner closes what it opened; whatever is left is
//! closed with the client. Ported from `src/engines/mongodb/handles.ts`.

use crate::engine::lock;
use crate::error::EngineError;
use crate::mongodb::call::SharedSession;
use crate::mongodb::change_streams::KeptChangeStream;
use crate::mongodb::gridfs::KeptDownload;
use crate::mongodb::kept_cursors::KeptCursor;
use bson::Bson;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// How many cursors, change streams and sessions one client keeps open at most (R9.2).
pub const MOST_KEPT: usize = 100;

/// Something kept, which a request locks while it reads it.
pub(crate) type Shared<T> = Arc<tokio::sync::Mutex<T>>;

/// Something kept: a cursor of `find` or `aggregate`, a change stream, a session, or a download.
#[derive(Clone)]
pub(crate) enum Kept {
    Cursor(Shared<KeptCursor>),
    ChangeStream(Shared<KeptChangeStream>),
    Session(SharedSession),
    Download(Shared<KeptDownload>),
}

impl Kept {
    /// The kind, as identifiers start: `cursor`, `change-stream`, `session`, `download`.
    fn kind(&self) -> &'static str {
        match self {
            Self::Cursor(_) => "cursor",
            Self::ChangeStream(_) => "change-stream",
            Self::Session(_) => "session",
            Self::Download(_) => "download",
        }
    }
}

/// The words of a kind in an error.
fn kind_words(kind: &str) -> &str {
    match kind {
        "change-stream" => "change stream",
        other => other,
    }
}

/// An identifier as JavaScript's `String(id)` writes it.
fn id_text(id: Option<&Bson>) -> String {
    match id {
        None => "undefined".to_owned(),
        Some(Bson::String(text)) => text.clone(),
        Some(Bson::Null) => "null".to_owned(),
        Some(Bson::Int32(number)) => number.to_string(),
        Some(Bson::Int64(number)) => number.to_string(),
        Some(Bson::Double(number)) => crate::mongodb::ejson::js_number_text(*number),
        Some(other) => other.to_string(),
    }
}

#[derive(Default)]
struct State {
    kept: HashMap<String, Kept>,
    last: u64,
}

/// The things one client keeps, by identifier.
#[derive(Default)]
pub(crate) struct Handles {
    state: Mutex<State>,
}

impl Handles {
    /// Keeps something and gives its identifier: `cursor-1`, `change-stream-2`, `session-3`.
    ///
    /// # Errors
    /// When the client keeps [`MOST_KEPT`] already.
    pub(crate) fn keep(&self, kept: Kept) -> Result<String, EngineError> {
        let mut state = lock(&self.state);
        if state.kept.len() >= MOST_KEPT {
            return Err(EngineError::new(format!(
                "Datardo keeps at most {MOST_KEPT} cursors, change streams and sessions open on one connection."
            )));
        }
        state.last += 1;
        let id = format!("{}-{}", kept.kind(), state.last);
        state.kept.insert(id.clone(), kept);
        Ok(id)
    }

    fn found(&self, id: Option<&Bson>, kind: &str) -> Result<Kept, EngineError> {
        let state = lock(&self.state);
        match id {
            Some(Bson::String(text)) => state.kept.get(text).filter(|kept| kept.kind() == kind).cloned(),
            _ => None,
        }
        .ok_or_else(|| {
            EngineError::new(format!(
                "No {} {} is open: it was closed, or never opened.",
                kind_words(kind),
                id_text(id)
            ))
        })
    }

    /// The cursor kept as `id`.
    ///
    /// # Errors
    /// When there is none.
    pub(crate) fn cursor(&self, id: Option<&Bson>) -> Result<Shared<KeptCursor>, EngineError> {
        match self.found(id, "cursor")? {
            Kept::Cursor(cursor) => Ok(cursor),
            _ => Err(EngineError::new("not a cursor")),
        }
    }

    /// The change stream kept as `id`.
    ///
    /// # Errors
    /// When there is none.
    pub(crate) fn change_stream(&self, id: Option<&Bson>) -> Result<Shared<KeptChangeStream>, EngineError> {
        match self.found(id, "change-stream")? {
            Kept::ChangeStream(stream) => Ok(stream),
            _ => Err(EngineError::new("not a change stream")),
        }
    }

    /// The session kept as `id`.
    ///
    /// # Errors
    /// When there is none.
    pub(crate) fn session(&self, id: Option<&Bson>) -> Result<SharedSession, EngineError> {
        match self.found(id, "session")? {
            Kept::Session(session) => Ok(session),
            _ => Err(EngineError::new("not a session")),
        }
    }

    /// The download kept as `id`.
    ///
    /// # Errors
    /// When there is none.
    pub(crate) fn download(&self, id: Option<&Bson>) -> Result<Shared<KeptDownload>, EngineError> {
        match self.found(id, "download")? {
            Kept::Download(download) => Ok(download),
            _ => Err(EngineError::new("not a download")),
        }
    }

    /// Forgets what is kept as `id`, and gives it back so that it can be closed; none when nothing was.
    pub(crate) fn release(&self, id: Option<&Bson>) -> Option<Kept> {
        match id {
            Some(Bson::String(text)) => lock(&self.state).kept.remove(text),
            _ => None,
        }
    }

    /// Closes everything kept: when the client closes. What fails to close ends with its connection.
    pub(crate) async fn close_all(&self) {
        let all: Vec<Kept> = lock(&self.state).kept.drain().map(|(_, kept)| kept).collect();
        futures_util::future::join_all(all.into_iter().map(close_kept)).await;
    }
}

/// Closes one thing kept: a cursor or a change stream is closed on the server, a session ended, a download ended.
pub(crate) async fn close_kept(kept: Kept) {
    match kept {
        Kept::Cursor(cursor) => cursor.lock().await.close(),
        Kept::ChangeStream(stream) => stream.lock().await.close().await,
        Kept::Session(session) => crate::mongodb::sessions::end(&mut *session.lock().await).await,
        Kept::Download(download) => download.lock().await.close(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mongodb::kept_cursors::KeptCursor;

    fn kept_cursor(client: &mongodb::Client) -> Kept {
        let db = client.database("test");
        Kept::Cursor(Arc::new(tokio::sync::Mutex::new(KeptCursor::new(db, bson::doc! { "find": "c" }, None, None))))
    }

    mod what_a_mongodb_client_keeps {
        use super::*;

        #[tokio::test]
        async fn by_identifier_until_released_an_unknown_one_is_an_error_that_says_so() {
            let Ok(client) = mongodb::Client::with_uri_str("mongodb://127.0.0.1:1").await else {
                return;
            };
            let handles = Handles::default();
            let id = handles.keep(kept_cursor(&client)).unwrap_or_default();
            assert_eq!(id, "cursor-1");
            let named = Bson::String(id.clone());
            assert!(handles.cursor(Some(&named)).is_ok());
            assert_eq!(
                handles.session(Some(&named)).err().map(|error| error.message),
                Some(format!("No session {id} is open: it was closed, or never opened."))
            );
            assert!(handles.release(Some(&named)).is_some_and(|kept| kept.kind() == "cursor"));
            assert!(handles.release(Some(&named)).is_none());
            assert!(handles.cursor(Some(&named)).is_err());
            assert_eq!(
                handles.change_stream(None).err().map(|error| error.message),
                Some("No change stream undefined is open: it was closed, or never opened.".to_owned())
            );
        }

        #[tokio::test]
        async fn at_most_100() {
            let Ok(client) = mongodb::Client::with_uri_str("mongodb://127.0.0.1:1").await else {
                return;
            };
            let handles = Handles::default();
            for _ in 0..MOST_KEPT {
                assert!(handles.keep(kept_cursor(&client)).is_ok());
            }
            assert!(handles.keep(kept_cursor(&client)).is_err_and(|error| error.message.contains("keeps at most 100")));
            handles.close_all().await;
            assert!(handles.keep(kept_cursor(&client)).is_ok());
        }
    }
}
