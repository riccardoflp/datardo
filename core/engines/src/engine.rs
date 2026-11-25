//! The Engine interface (D8): what each engine does for one kind of database. An engine opens a client from the
//! settings of a connection, carries out requests through it, says when the client is lost, and closes it. Ported from
//! `src/engines/engine.ts`.

use crate::error::{EngineError, cancelled};
use crate::settings::ClientSettings;
use datardo_shared::engine_request::{EngineName, EngineRequest, RedisReply};
use datardo_shared::json::Json;
use datardo_shared::typed_reply::ConsoleAnswer;
use futures_util::future::BoxFuture;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// What a request gives back: canonical Extended JSON for MongoDB, a [`RedisReply`] for Redis, and a
/// [`ConsoleAnswer`] from the console's own connection.
#[derive(Clone, PartialEq, Debug)]
pub enum EngineReply {
    /// A reply of MongoDB, canonical Extended JSON.
    Mongo(Json),
    /// A reply of Redis.
    Redis(RedisReply),
    /// A reply of the console's own connection, every RESP type kept.
    Console(ConsoleAnswer),
}

impl EngineReply {
    /// The reply as the JSON the TypeScript engine gave.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Mongo(json) => json.clone(),
            Self::Redis(reply) => datardo_shared::json::to_json(reply),
            Self::Console(answer) => datardo_shared::json::to_json(answer),
        }
    }

    /// The reply of MongoDB, when it is one.
    #[must_use]
    pub fn mongo(&self) -> Option<&Json> {
        match self {
            Self::Mongo(json) => Some(json),
            _ => None,
        }
    }

    /// The reply of Redis, when it is one.
    #[must_use]
    pub fn redis(&self) -> Option<&RedisReply> {
        match self {
            Self::Redis(reply) => Some(reply),
            _ => None,
        }
    }

    /// The answer of the console's connection, when it is one.
    #[must_use]
    pub fn console(&self) -> Option<&ConsoleAnswer> {
        match self {
            Self::Console(answer) => Some(answer),
            _ => None,
        }
    }
}

/// What is called once when a client is lost by itself, with the reason.
pub type DropListener = Box<dyn FnOnce(String) + Send>;

/// An open client of one engine.
pub trait EngineClient: Send + Sync {
    /// Carries out one request and returns its reply; `cancel` gives it up.
    fn send<'a>(
        &'a self,
        request: &'a EngineRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<EngineReply, EngineError>>;

    /// Closes the client, and its tunnel.
    fn close(&self) -> BoxFuture<'_, ()>;

    /// Calls `listener` once when the client is lost by itself: a socket closed, no server found, the tunnel ended.
    fn on_drop(&self, listener: DropListener);
}

/// An open client, shared.
pub type Client = Arc<dyn EngineClient>;

/// One engine: opens clients.
pub trait Engine: Send + Sync {
    /// Its name.
    fn name(&self) -> EngineName;

    /// Opens a client; fails with an error whose message holds no secret.
    fn open<'a>(
        &'a self,
        settings: &'a ClientSettings,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Client, EngineError>>;
}

/// Locks a mutex; a mutex poisoned by a panic elsewhere still gives its value, which no panic leaves half changed.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listeners of a client's drop: called once, unless the client was closed on purpose first.
#[derive(Default)]
pub(crate) struct Drops {
    state: Mutex<DropsState>,
}

#[derive(Default)]
struct DropsState {
    done: bool,
    listeners: Vec<DropListener>,
}

impl Drops {
    /// Adds a listener.
    pub(crate) fn listen(&self, listener: DropListener) {
        let mut state = lock(&self.state);
        if !state.done {
            state.listeners.push(listener);
        }
    }

    /// The client is closed on purpose: no listener is called.
    pub(crate) fn silence(&self) {
        let mut state = lock(&self.state);
        state.done = true;
        state.listeners.clear();
    }

    /// The client is lost: each listener is called once.
    pub(crate) fn fire(&self, reason: &str) {
        let listeners = {
            let mut state = lock(&self.state);
            if state.done {
                return;
            }
            state.done = true;
            std::mem::take(&mut state.listeners)
        };
        for listener in listeners {
            listener(reason.to_owned());
        }
    }
}

/// Runs `work` until it ends or `cancel` is cancelled, which fails with *Cancelled.*
pub(crate) async fn cancellable<T>(
    cancel: &CancellationToken,
    work: impl Future<Output = Result<T, EngineError>>,
) -> Result<T, EngineError> {
    if cancel.is_cancelled() {
        return Err(cancelled());
    }
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(cancelled()),
        result = work => result,
    }
}

/// Runs `work` within `limit`, when there is one; past it, fails with `late()`.
pub(crate) async fn within<T>(
    limit: Option<Duration>,
    late: impl FnOnce() -> EngineError,
    work: impl Future<Output = Result<T, EngineError>>,
) -> Result<T, EngineError> {
    match limit {
        None => work.await,
        Some(limit) => tokio::time::timeout(limit, work).await.unwrap_or_else(|_| Err(late())),
    }
}

/// Seconds as JavaScript writes `String(milliseconds / 1000)`: `2`, `0.5`.
pub(crate) fn seconds_text(milliseconds: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    datardo_shared::json::js_number(milliseconds as f64 / 1000.0).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_drop_is_said_once_and_never_after_a_close() {
        let count = Arc::new(AtomicUsize::new(0));
        let drops = Drops::default();
        let counted = Arc::clone(&count);
        drops.listen(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        drops.fire("lost");
        drops.fire("lost again");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let silenced = Drops::default();
        let counted = Arc::clone(&count);
        silenced.listen(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        silenced.silence();
        silenced.fire("lost");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(seconds_text(500), "0.5");
        assert_eq!(seconds_text(2000), "2");
    }
}
