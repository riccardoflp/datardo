//! What the runner needs from the rest of the core, given to it at start: the features by identifier, the engines,
//! the actions of the app, the file writers, the window's dialogs, the state, the connections and the clock. The
//! runner knows no feature by name (architecture, "Who may use whom"). Ported from `src/runner/ports.ts`.
//!
//! The engines are a port over a [`ConnectionRequest`] and its [`EngineReply`], with the runner's own types, so that
//! the runner depends on no driver: `core/app` wires `datardo_engines::Engines`, whose reply and error map one to one
//! onto [`EngineReply`] and [`Thrown`] (`EngineError::to_json` is the error's fields), and the tests give fakes.

use crate::thrown::Thrown;
use datardo_shared::engine_request::{ConnectionRequest, RedisReply, RedisRequest};
use datardo_shared::feature::{After, Answers, Context, FileStep, Plan, Platform, Reply, RunnableFeature};
use datardo_shared::feed::{DocumentsFeed, FedTotals, FeedBatches};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::Question;
use datardo_shared::state::runner::{Confirmation, WorkChange};
use datardo_shared::state::{AppEvent, AppState, reduce_in_place};
use datardo_shared::typed_reply::ConsoleAnswer;
use datardo_shared::zone::LocalZone;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
pub use tokio_util::sync::CancellationToken;

/// What a port's asynchronous call returns: a future that runs on the core's runtime (tokio).
pub type PortFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The features the runner can start, by identifier.
pub trait Features: Send + Sync {
    /// The feature with this identifier.
    fn get(&self, id: &str) -> Option<RunnableFeature>;

    /// Whether there is one.
    fn has(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// The identifiers of every one, which the window reads to draw only the controls of what the runner can start.
    fn ids(&self) -> Vec<String>;
}

impl Features for HashMap<String, RunnableFeature> {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        HashMap::get(self, id).copied()
    }

    fn ids(&self) -> Vec<String> {
        self.keys().cloned().collect()
    }
}

/// Every feature of Datardo's catalog (`datardo_features::registry`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Catalog;

impl Features for Catalog {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        datardo_features::registry::feature(id)
    }

    fn ids(&self) -> Vec<String> {
        datardo_features::registry::features().keys().map(|id| (*id).to_owned()).collect()
    }
}

/// What a request to an engine gives back: canonical Extended JSON for MongoDB, a [`RedisReply`] for Redis, and a
/// [`ConsoleAnswer`] from the console's own connection (`datardo_engines::EngineReply`).
#[derive(Clone, PartialEq, Debug)]
pub enum EngineReply {
    /// A reply of MongoDB, canonical Extended JSON.
    Mongo(Json),
    /// A reply of Redis.
    Redis(RedisReply),
    /// A reply of the console's own connection.
    Console(ConsoleAnswer),
}

impl EngineReply {
    /// The reply as the JSON the TypeScript engine gave.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Mongo(json) => json.clone(),
            Self::Redis(reply) => to_json(reply),
            Self::Console(answer) => to_json(answer),
        }
    }

    /// The reply as a Read's `parse` is given it. A console's answer, which no Read asks for, is given as its JSON.
    #[must_use]
    pub fn into_reply(self) -> Reply {
        match self {
            Self::Mongo(json) => Reply::Mongo(json),
            Self::Redis(reply) => Reply::Redis(reply),
            Self::Console(answer) => Reply::App(to_json(&answer)),
        }
    }
}

/// Carries out requests to the engines: the only way the runner reaches a deployment (R5.1).
pub trait Engines: Send + Sync {
    /// Sends one request on its connection and returns the reply; `cancel` stops the wait.
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>>;
}

/// What long work says of how far it is, in its item of work in progress (`runner.progress`): its title, the items
/// done of a total, or a text in their place (`logo.png (1 of 3) · 1.2 MB of 4.5 MB`).
pub type Progress = Arc<dyn Fn(WorkChange) + Send + Sync>;

/// Carries out an app step or answers an app read: `window.set-zoom`, `settings.set`. What it gives back is the JSON
/// of its value (`null` for none).
pub type AppAction =
    Arc<dyn Fn(Json, CancellationToken, Option<Progress>) -> PortFuture<'static, Result<Json, Thrown>> + Send + Sync>;

/// The actions of the app, by name.
pub trait AppActions: Send + Sync {
    /// The action with this name.
    fn get(&self, name: &str) -> Option<AppAction>;
}

impl AppActions for HashMap<String, AppAction> {
    fn get(&self, name: &str) -> Option<AppAction> {
        HashMap::get(self, name).cloned()
    }
}

/// Carries out a file step; a writer of many items says how far it is through `progress`.
pub trait FileWriter: Send + Sync {
    /// Writes, deletes, renames or creates what the step says.
    fn write<'a>(
        &'a self,
        step: &'a FileStep,
        cancel: &'a CancellationToken,
        progress: Progress,
    ) -> PortFuture<'a, Result<(), Thrown>>;
}

/// Opens a question or a confirmation in the window and waits for its answer; `None` means cancelled.
pub trait Dialogs: Send + Sync {
    /// Asks a question.
    fn ask(&self, feature: &FeatureId, question: Question) -> PortFuture<'static, Option<Answers>>;

    /// Asks for a confirmation.
    fn confirm(&self, feature: &FeatureId, confirmation: Confirmation) -> PortFuture<'static, bool>;

    /// Closes, as cancelled, the dialogs a feature has open: a playground's run stopped while a drop waits.
    fn dismiss(&self, _feature: &FeatureId) {}
}

/// The app's state, read and changed only through events (R3.3).
pub trait StateHolder: Send + Sync {
    /// The state as it is now.
    fn get(&self) -> Arc<AppState>;

    /// Changes it.
    fn dispatch(&self, event: AppEvent);

    /// Sends the window a result of the continuing read it named `read` (D84), on the channel `datardo:read`. A
    /// result is no event of the state: nothing is reduced. Nobody hears it unless the window does.
    fn send_read(&self, _read: &str, _result: &Json) {}
}

/// What hears each event of the state once it is reduced.
pub type StateListener = Box<dyn Fn(&AppEvent) + Send + Sync>;

/// The state kept in memory and reduced as the core keeps it, with what hears each event (the window's channel).
pub struct MemoryState {
    state: Mutex<Arc<AppState>>,
    listener: Option<StateListener>,
}

impl MemoryState {
    /// Starts from this state.
    #[must_use]
    pub fn new(state: AppState) -> Self {
        Self { state: Mutex::new(Arc::new(state)), listener: None }
    }

    /// Starts from this state, and tells `listener` of each event once it is reduced.
    #[must_use]
    pub fn with_listener(state: AppState, listener: StateListener) -> Self {
        Self { state: Mutex::new(Arc::new(state)), listener: Some(listener) }
    }
}

impl StateHolder for MemoryState {
    fn get(&self) -> Arc<AppState> {
        Arc::clone(&self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn dispatch(&self, event: AppEvent) {
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            reduce_in_place(Arc::make_mut(&mut state), &event);
        }
        if let Some(listener) = &self.listener {
            listener(&event);
        }
    }
}

/// What the runner asks of the connections: the guard (R5.2) and their names in the messages.
pub trait Connections: Send + Sync {
    /// Whether a connection is read-only as it is now (D14): the guard asks it before every step that writes.
    fn is_read_only(&self, connection: &ConnectionId) -> bool;

    /// The name of a connection, for the messages.
    fn name(&self, connection: &ConnectionId) -> String;

    /// Whether a MongoDB collection is a view, which nothing writes to.
    fn is_view(&self, _connection: &ConnectionId, _database: &str, _collection: &str) -> bool {
        false
    }

    /// Whether a connection is connected now.
    fn is_connected(&self, _connection: &ConnectionId) -> bool {
        true
    }
}

/// The time, in milliseconds since 1970 (UTC).
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> f64;
}

/// The clock of the system.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
            .floor()
    }
}

/// The clients the events of redis-oplog are sent with (`oplog.publish`): one per MongoDB connection, to its linked
/// Redis connection, opened on first use and kept. Errors hold no secret of the linked connection.
pub trait OplogClients: Send + Sync {
    /// Sends the commands, as one pipeline, through the client of the MongoDB connection; fails after 5 seconds.
    fn send<'a>(
        &'a self,
        mongo: &'a ConnectionId,
        linked: &'a ConnectionId,
        requests: &'a [RedisRequest],
    ) -> PortFuture<'a, Result<(), Thrown>>;

    /// What must never show in a warning: the linked connection's connection string and password.
    fn secrets(&self, linked: &ConnectionId) -> Vec<String>;
}

/// A batch of documents of one of the feeds read together, by its place among them, as canonical Extended JSON.
#[derive(Clone, PartialEq, Debug)]
pub struct FedBatch {
    /// The place of its feed among those given to [`Feeds::read`], counted from 0.
    pub feed: usize,
    /// Its documents.
    pub documents: Vec<Json>,
}

/// The batches of a reading of feeds, one after the other: an asynchronous iterator. `None` ends it; an error ends
/// it as well, and the plan stops with it (or is cancelled, when its token was).
pub trait FeedReader: Send {
    /// The next batch.
    fn next(&mut self) -> PortFuture<'_, Option<Result<FedBatch, Thrown>>>;
}

/// The receiving end of a channel is a reader: a reading that runs on a task or a thread of its own sends its batches
/// into it, and the runner takes them as it sends them on (the channel's bound is how far the reading runs ahead).
impl FeedReader for tokio::sync::mpsc::Receiver<Result<FedBatch, Thrown>> {
    fn next(&mut self) -> PortFuture<'_, Option<Result<FedBatch, Thrown>>> {
        Box::pin(self.recv())
    }
}

/// Reads the documents of the feeds of fed steps ([`DocumentsFeed`]): from a query, a file of a backup or generated,
/// in batches of at most `batches.documents` documents (and `batches.bytes` bytes when it says so). The feeds given
/// together come from one archive, read once from start to end, their collections in the order the file has them:
/// each batch says which feed it is of. A reading stops, with an error of its own, once `cancel` is cancelled; the
/// runner looks at the token between batches as well. `core/app` implements it (`src/main/transfer-feeds.ts`).
pub trait Feeds: Send + Sync {
    /// Starts reading.
    fn read(&self, feeds: Vec<DocumentsFeed>, batches: FeedBatches, cancel: CancellationToken) -> Box<dyn FeedReader>;
}

/// What follows a plan with fed steps once it has run, cancelled or failed, from what the runner counted: the
/// notification its feature's card writes. `None` leaves the runner's own.
pub type FedSummary = Arc<dyn Fn(&Context, &Plan, &FedTotals) -> Option<Vec<After>> + Send + Sync>;

/// Whether the writers of the core that a plan's file steps name say themselves how it ended, done, cancelled or
/// failed (an export, a backup): the runner then says nothing of its own.
pub type EndsWithOwnMessage = Arc<dyn Fn(&Plan) -> bool + Send + Sync>;

/// Everything the runner is given.
#[derive(Clone)]
pub struct RunnerPorts {
    /// The features, by identifier.
    pub features: Arc<dyn Features>,
    /// The engines.
    pub engines: Arc<dyn Engines>,
    /// The actions of the app and its reads.
    pub app_actions: Arc<dyn AppActions>,
    /// The writer of file steps.
    pub files: Arc<dyn FileWriter>,
    /// The window's dialogs.
    pub dialogs: Arc<dyn Dialogs>,
    /// The app's state.
    pub state: Arc<dyn StateHolder>,
    /// The system Datardo runs on.
    pub platform: Platform,
    /// The system's local time zone, which every feature's context carries: the application reads it
    /// (`system_zone`).
    pub zone: LocalZone,
    /// The connections, for the guard and the messages.
    pub connections: Arc<dyn Connections>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// Where the events of redis-oplog go; nothing is published without it.
    pub oplog: Option<Arc<dyn OplogClients>>,
    /// Where the documents of fed steps come from; a fed step fails without it.
    pub feeds: Option<Arc<dyn Feeds>>,
    /// The message that ends a plan with fed steps.
    pub fed_summary: Option<FedSummary>,
    /// Whether a plan's file writers say themselves how it ended.
    pub ends_with_own_message: Option<EndsWithOwnMessage>,
}

impl RunnerPorts {
    /// The time now.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.clock.now()
    }
}
