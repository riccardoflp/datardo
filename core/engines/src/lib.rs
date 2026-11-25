//! The engines of Datardo (D8): the clients of MongoDB and Redis, what they keep between requests, TLS, SSH tunnels,
//! and the secrets masked in their errors. Ported from `src/engines`.
//!
//! The runner calls [`Engines`]: it connects a connection from its [`ClientSettings`], sends a
//! [`ConnectionRequest`](datardo_shared::engine_request::ConnectionRequest) with a [`CancellationToken`] and gets an
//! [`EngineReply`] back: canonical Extended JSON for MongoDB, exactly as the TypeScript engine gave it, without
//! promoting values; a `RedisReply` for Redis; a `ConsoleAnswer` from the console's own connection. Every error is an
//! [`EngineError`] whose message holds no secret.

pub mod engine;
pub mod error;
pub mod mongodb;
pub mod redis;
pub mod service;
pub mod settings;
pub mod transport;

pub use engine::{Client, DropListener, Engine, EngineClient, EngineReply};
pub use error::{EngineError, ErrorCode, MongoErrorFacts};
pub use mongodb::MongoEngine;
pub use redis::RedisEngine;
pub use redis::address::{RedisAddress, redis_address};
pub use redis::pubsub::{PubSubListener, PubSubPush};
pub use service::{ConnectionDropListener, DropSubscription, Engines};
pub use settings::{ClientSettings, ClientSsh, ClientThrough, ClientTls, HostKeyCheck, ThroughString, TunnelTarget};
pub use tokio_util::sync::CancellationToken;
