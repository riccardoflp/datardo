//! The engines behind one interface (D8): what the runner sends a request to, and what the core connects and
//! disconnects. One client per connection; a request names its connection, and goes to that connection's client.
//! Ported from `createEngines` (`src/engines/index.ts`).

use crate::engine::{Client, Engine, EngineReply, lock};
use crate::error::EngineError;
use crate::mongodb::MongoEngine;
use crate::redis::RedisEngine;
use crate::redis::console::open_console_client;
use crate::redis::pubsub::{PubSubListener, open_pub_sub_client};
use crate::settings::ClientSettings;
use datardo_shared::engine_request::{ConnectionRequest, EngineName};
use datardo_shared::ids::ConnectionId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tokio_util::sync::CancellationToken;

/// What is called each time a connection's client is lost by itself, with the connection and the reason.
pub type ConnectionDropListener = Arc<dyn Fn(&ConnectionId, &str) + Send + Sync>;

/// Stops a listener of drops from listening: dropping it stops it too.
pub struct DropSubscription {
    engines: Weak<Engines>,
    id: u64,
}

impl DropSubscription {
    /// Stops listening.
    pub fn stop(self) {}
}

impl Drop for DropSubscription {
    fn drop(&mut self) {
        if let Some(engines) = self.engines.upgrade() {
            lock(&engines.listeners).retain(|(id, _)| *id != self.id);
        }
    }
}

/// The engines, holding one client per connected connection.
pub struct Engines {
    mongodb: Arc<dyn Engine>,
    redis: Arc<dyn Engine>,
    clients: Mutex<HashMap<ConnectionId, Client>>,
    listeners: Mutex<Vec<(u64, ConnectionDropListener)>>,
    next_listener: Mutex<u64>,
    myself: Weak<Engines>,
}

impl Engines {
    /// The engines of MongoDB and Redis.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Self::with_engines(Arc::new(MongoEngine), Arc::new(RedisEngine))
    }

    /// The engines made of these: fakes, in tests.
    #[must_use]
    pub fn with_engines(mongodb: Arc<dyn Engine>, redis: Arc<dyn Engine>) -> Arc<Self> {
        Arc::new_cyclic(|myself| Self {
            mongodb,
            redis,
            clients: Mutex::new(HashMap::new()),
            listeners: Mutex::new(Vec::new()),
            next_listener: Mutex::new(0),
            myself: myself.clone(),
        })
    }

    fn engine(&self, name: EngineName) -> &Arc<dyn Engine> {
        match name {
            EngineName::Mongodb => &self.mongodb,
            EngineName::Redis => &self.redis,
        }
    }

    /// Carries out a request on the connection it names.
    ///
    /// # Errors
    /// *The connection … is not connected.*, or the engine's error, without secrets.
    pub async fn send(
        &self,
        request: &ConnectionRequest,
        cancel: &CancellationToken,
    ) -> Result<EngineReply, EngineError> {
        let client = lock(&self.clients).get(&request.connection).cloned();
        let Some(client) = client else {
            return Err(EngineError::new(format!("The connection {} is not connected.", request.connection)));
        };
        client.send(&request.request, cancel).await
    }

    /// Opens the client of a connection, closing the one it had.
    ///
    /// # Errors
    /// The engine's error, without secrets.
    pub async fn connect(
        &self,
        connection: &ConnectionId,
        settings: &ClientSettings,
        cancel: &CancellationToken,
    ) -> Result<(), EngineError> {
        self.disconnect(connection).await;
        let client = self.engine(settings.engine).open(settings, cancel).await?;
        self.keep(connection, client);
        Ok(())
    }

    /// Opens the console's own connection to a Redis server (`console.connect`) under an id of its own, closing the
    /// one it had: a socket that sends what it is given and answers each command with a `ConsoleAnswer`, the
    /// server's errors included.
    ///
    /// # Errors
    /// When the server cannot be reached, without secrets.
    pub async fn open_console(
        &self,
        connection: &ConnectionId,
        settings: &ClientSettings,
        cancel: &CancellationToken,
    ) -> Result<(), EngineError> {
        self.disconnect(connection).await;
        let client = open_console_client(settings, cancel).await?;
        self.keep(connection, client);
        Ok(())
    }

    /// Opens the Pub/Sub page's own connection to a Redis server (`pubsub.subscribe`) under an id of its own, closing
    /// the one it had: the messages the server pushes go to `listener`, and an error of the server fails its command.
    ///
    /// # Errors
    /// When the server cannot be reached, without secrets.
    pub async fn open_pub_sub(
        &self,
        connection: &ConnectionId,
        settings: &ClientSettings,
        cancel: &CancellationToken,
        listener: PubSubListener,
    ) -> Result<(), EngineError> {
        self.disconnect(connection).await;
        let client = open_pub_sub_client(settings, cancel, listener).await?;
        self.keep(connection, client);
        Ok(())
    }

    /// Closes the client of a connection, if it has one.
    pub async fn disconnect(&self, connection: &ConnectionId) {
        let client = lock(&self.clients).remove(connection);
        if let Some(client) = client {
            client.close().await;
        }
    }

    /// Closes every client: when Datardo quits.
    pub async fn disconnect_all(&self) {
        let clients: Vec<Client> = lock(&self.clients).drain().map(|(_, client)| client).collect();
        futures_util::future::join_all(clients.iter().map(|client| client.close())).await;
    }

    /// Whether the connection has an open client.
    #[must_use]
    pub fn is_connected(&self, connection: &ConnectionId) -> bool {
        lock(&self.clients).contains_key(connection)
    }

    /// Opens a client that belongs to no connection, for a test of the form: whoever opens it closes it.
    ///
    /// # Errors
    /// The engine's error, without secrets.
    pub async fn open(&self, settings: &ClientSettings, cancel: &CancellationToken) -> Result<Client, EngineError> {
        self.engine(settings.engine).open(settings, cancel).await
    }

    /// Calls `listener` each time a connection's client is lost by itself, until the subscription is stopped.
    #[must_use]
    pub fn on_drop(&self, listener: ConnectionDropListener) -> DropSubscription {
        let id = {
            let mut next = lock(&self.next_listener);
            *next += 1;
            *next
        };
        lock(&self.listeners).push((id, listener));
        DropSubscription { engines: self.myself.clone(), id }
    }

    /// Keeps the client of a connection; when it is lost by itself, it is forgotten, closed, and the listeners told.
    fn keep(&self, connection: &ConnectionId, client: Client) {
        lock(&self.clients).insert(connection.clone(), Arc::clone(&client));
        let engines = self.myself.clone();
        let kept = Arc::downgrade(&client);
        let connection = connection.clone();
        client.on_drop(Box::new(move |reason| {
            let Some(engines) = engines.upgrade() else { return };
            let Some(client) = kept.upgrade() else { return };
            {
                let mut clients = lock(&engines.clients);
                if !clients.get(&connection).is_some_and(|current| Arc::ptr_eq(current, &client)) {
                    return;
                }
                clients.remove(&connection);
            }
            let closing = Arc::clone(&client);
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move { closing.close().await });
            }
            let listeners: Vec<ConnectionDropListener> =
                lock(&engines.listeners).iter().map(|(_, listener)| Arc::clone(listener)).collect();
            for listener in listeners {
                listener(&connection, &reason);
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{DropListener, Drops, EngineClient};
    use datardo_shared::engine_request::{EngineRequest, RedisReply, redis_command};
    use futures_util::future::BoxFuture;

    /// A client that answers every request with `null`, and is dropped when told.
    #[derive(Default)]
    struct Fake {
        drops: Drops,
        closed: Mutex<bool>,
    }

    impl EngineClient for Fake {
        fn send<'a>(
            &'a self,
            _request: &'a EngineRequest,
            _cancel: &'a CancellationToken,
        ) -> BoxFuture<'a, Result<EngineReply, EngineError>> {
            Box::pin(async { Ok(EngineReply::Redis(RedisReply::Null)) })
        }

        fn close(&self) -> BoxFuture<'_, ()> {
            *lock(&self.closed) = true;
            Box::pin(async {})
        }

        fn on_drop(&self, listener: DropListener) {
            self.drops.listen(listener);
        }
    }

    struct FakeEngine {
        last: Mutex<Option<Arc<Fake>>>,
    }

    impl Engine for FakeEngine {
        fn name(&self) -> EngineName {
            EngineName::Redis
        }

        fn open<'a>(
            &'a self,
            _settings: &'a ClientSettings,
            _cancel: &'a CancellationToken,
        ) -> BoxFuture<'a, Result<Client, EngineError>> {
            Box::pin(async {
                let fake = Arc::new(Fake::default());
                *lock(&self.last) = Some(Arc::clone(&fake));
                Ok(fake as Client)
            })
        }
    }

    #[tokio::test]
    async fn a_request_goes_to_the_client_of_its_connection_and_a_drop_is_told_once() {
        let fake = Arc::new(FakeEngine { last: Mutex::new(None) });
        let engines = Engines::with_engines(fake.clone(), fake.clone());
        let id = ConnectionId::from("c-1");
        let cancel = CancellationToken::new();
        let request =
            ConnectionRequest { connection: id.clone(), request: EngineRequest::Redis(redis_command(0, &["PING"])) };
        let refused = engines.send(&request, &cancel).await.err().map(|error| error.message);
        assert_eq!(refused.as_deref(), Some("The connection c-1 is not connected."));
        let settings = ClientSettings::new(EngineName::Redis, "redis://localhost", 1000);
        assert!(engines.connect(&id, &settings, &cancel).await.is_ok());
        assert!(engines.send(&request, &cancel).await.is_ok());
        let told = Arc::new(Mutex::new(Vec::<String>::new()));
        let heard = Arc::clone(&told);
        let subscription = engines.on_drop(Arc::new(move |connection, reason| {
            lock(&heard).push(format!("{connection}: {reason}"));
        }));
        let client = lock(&fake.last).clone();
        if let Some(client) = &client {
            client.drops.fire("lost");
            client.drops.fire("lost");
        }
        assert_eq!(*lock(&told), ["c-1: lost"]);
        assert!(!engines.is_connected(&id));
        subscription.stop();
        assert!(engines.connect(&id, &settings, &cancel).await.is_ok());
        engines.disconnect_all().await;
        assert!(!engines.is_connected(&id));
    }
}
