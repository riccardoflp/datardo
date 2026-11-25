//! Each Redis request names its database; one client serves them all. A command is sent in its database: when the
//! client is in another one, `SELECT` goes first, and requests wait behind a change of database so that no command runs
//! in a database it did not name. `KEYS` is never sent (R9.3). Ported from `src/engines/redis/select.ts`.

use crate::engine::lock;
use crate::error::EngineError;
use datardo_shared::engine_request::RedisRequest;
use datardo_shared::json::Bytes;
use datardo_shared::typed_reply::TypedReply;
use futures_util::future::BoxFuture;
use std::sync::Mutex;

/// The reply of a command written to the server, still to come.
pub(crate) type Pending = BoxFuture<'static, Result<TypedReply, EngineError>>;

/// What writes one command to the server at once, in order, and gives its reply to come.
pub(crate) trait Enqueue {
    /// Writes the command; what it returns waits for its reply.
    fn enqueue(&self, command: &[Bytes]) -> Result<Pending, EngineError>;
}

/// The database the client is in, and the requests waiting behind a change of database.
pub(crate) struct Selected {
    state: Mutex<SelectedState>,
    order: tokio::sync::Mutex<()>,
}

struct SelectedState {
    /// `None` when a `SELECT` was sent and its reply is not known.
    database: Option<u32>,
    pending: usize,
}

impl Selected {
    /// A fresh client is in database 0.
    pub(crate) fn at_start() -> Self {
        Self { state: Mutex::new(SelectedState { database: Some(0), pending: 0 }), order: tokio::sync::Mutex::new(()) }
    }
}

/// The commands whose effect does not depend on the database the client is in.
const ANY_DATABASE: [&str; 19] = [
    "PING", "ECHO", "INFO", "HELLO", "CLIENT", "CONFIG", "COMMAND", "TIME", "LASTSAVE", "ACL", "SLOWLOG", "LATENCY",
    "ROLE", "MODULE", "PUBSUB", "PUBLISH", "SPUBLISH", "FUNCTION", "SCRIPT",
];

/// The name of the command of a request, in capitals.
pub(crate) fn command_name(request: &RedisRequest) -> String {
    request.command.first().map(|word| String::from_utf8_lossy(&word.0).to_uppercase()).unwrap_or_default()
}

/// Whether the command needs the client in the database of the request.
pub(crate) fn needs_database(request: &RedisRequest) -> bool {
    !ANY_DATABASE.contains(&command_name(request).as_str())
}

/// Takes back a request waiting behind a change of database, however it ends.
struct Waiting<'a>(&'a Selected);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.0.state);
        state.pending = state.pending.saturating_sub(1);
    }
}

/// Sends a request in its database, and refuses `KEYS`.
pub(crate) async fn send_in_database(
    selected: &Selected,
    request: &RedisRequest,
    queue: &(dyn Enqueue + Sync),
) -> Result<TypedReply, EngineError> {
    let name = command_name(request);
    if name.is_empty() {
        return Err(EngineError::new("A Redis command needs a name."));
    }
    if name == "KEYS" {
        return Err(EngineError::new("Datardo never sends KEYS: it would block the server. SCAN is used instead."));
    }
    let at_once = {
        let mut state = lock(&selected.state);
        if !needs_database(request) || (state.pending == 0 && state.database == Some(request.database)) {
            Some(queue.enqueue(&request.command))
        } else {
            state.pending += 1;
            None
        }
    };
    if let Some(pending) = at_once {
        return pending?.await;
    }
    let _waiting = Waiting(selected);
    let _turn = selected.order.lock().await;
    let selects = lock(&selected.state).database != Some(request.database);
    if selects {
        let pending = {
            let mut state = lock(&selected.state);
            state.database = None;
            queue.enqueue(&[Bytes::from_text("SELECT"), Bytes::from_text(&request.database.to_string())])
        }?;
        match pending.await? {
            TypedReply::Error { message } => return Err(EngineError::new(message)),
            _ => lock(&selected.state).database = Some(request.database),
        }
    }
    queue.enqueue(&request.command)?.await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::lock;
    use datardo_shared::engine_request::redis_command;

    /// Records the commands sent, as text, and answers each with OK.
    #[derive(Default)]
    struct Recorder {
        sent: Mutex<Vec<String>>,
    }

    impl Enqueue for Recorder {
        fn enqueue(&self, command: &[Bytes]) -> Result<Pending, EngineError> {
            let words: Vec<String> = command.iter().map(|word| String::from_utf8_lossy(&word.0).into_owned()).collect();
            lock(&self.sent).push(words.join(" "));
            Ok(Box::pin(async {
                tokio::task::yield_now().await;
                Ok(TypedReply::Simple { text: "OK".into() })
            }))
        }
    }

    mod the_redis_engine {
        use super::*;

        #[tokio::test]
        async fn sends_select_before_a_command_of_another_database_and_only_then() {
            let recorder = Recorder::default();
            let selected = Selected::at_start();
            for request in [
                redis_command(0, &["GET", "a"]),
                redis_command(3, &["GET", "b"]),
                redis_command(3, &["GET", "c"]),
                redis_command(5, &["INFO", "server"]),
            ] {
                assert!(send_in_database(&selected, &request, &recorder).await.is_ok());
            }
            assert_eq!(*lock(&recorder.sent), ["GET a", "SELECT 3", "GET b", "GET c", "INFO server"]);
        }

        #[tokio::test]
        async fn never_runs_a_command_in_a_database_it_did_not_name_when_requests_overlap() {
            let recorder = Recorder::default();
            let selected = Selected::at_start();
            let requests = [
                redis_command(1, &["SET", "a", "1"]),
                redis_command(0, &["SET", "b", "2"]),
                redis_command(1, &["SET", "c", "3"]),
            ];
            let sent = futures_util::future::join_all(
                requests.iter().map(|request| send_in_database(&selected, request, &recorder)),
            )
            .await;
            assert!(sent.iter().all(Result::is_ok));
            assert_eq!(*lock(&recorder.sent), ["SELECT 1", "SET a 1", "SELECT 0", "SET b 2", "SELECT 1", "SET c 3"]);
        }

        #[tokio::test]
        async fn refuses_keys() {
            let recorder = Recorder::default();
            let refused = send_in_database(&Selected::at_start(), &redis_command(0, &["keys", "*"]), &recorder).await;
            assert!(refused.is_err_and(|error| error.message.contains("never sends KEYS")));
            assert!(lock(&recorder.sent).is_empty());
            assert!(!needs_database(&redis_command(0, &["PING"])));
            assert!(needs_database(&redis_command(0, &["SCAN", "0"])));
        }
    }
}
