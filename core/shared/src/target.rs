//! What a feature is started on.

use crate::ids::{ConnectionId, TabId};
use crate::json::Bytes;
use serde::{Deserialize, Serialize};

/// What a feature is started on.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Target {
    /// The app.
    App,
    /// A tab.
    Tab {
        /// The tab.
        tab: TabId,
    },
    /// A connection.
    Connection {
        /// The connection.
        connection: ConnectionId,
    },
    /// A MongoDB database.
    Database {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
    },
    /// A MongoDB collection.
    Collection {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
    },
    /// A Redis database.
    RedisDatabase {
        /// The connection.
        connection: ConnectionId,
        /// The number of the database.
        database: u32,
    },
    /// A Redis key.
    Key {
        /// The connection.
        connection: ConnectionId,
        /// The number of the database.
        database: u32,
        /// The key.
        key: Bytes,
    },
}

impl Target {
    /// The connection of a target, when it has one.
    #[must_use]
    pub fn connection(&self) -> Option<&ConnectionId> {
        match self {
            Self::App | Self::Tab { .. } => None,
            Self::Connection { connection }
            | Self::Database { connection, .. }
            | Self::Collection { connection, .. }
            | Self::RedisDatabase { connection, .. }
            | Self::Key { connection, .. } => Some(connection),
        }
    }
}
