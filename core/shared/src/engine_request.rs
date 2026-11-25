//! What is sent to an engine: by a Read feature's `request` and by a step of a plan. A request is data, built by a
//! pure function and carried out by `datardo-engines`; it crosses the bridge and is written in the Log by
//! `runner.step-text`.

use crate::ids::ConnectionId;
use crate::json::{Bytes, Json};
use serde::{Deserialize, Serialize};

/// The engines Datardo knows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineName {
    /// MongoDB.
    Mongodb,
    /// Redis.
    Redis,
}

/// A call to MongoDB, as the driver makes it: on a database, on a collection of it or on the admin database. The
/// arguments are canonical Extended JSON, so that the types of values survive (R5.5).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MongoRequest {
    /// The database.
    pub database: String,
    /// The collection the method is called on; `None` for a method of the database (`runCommand`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The name of the method as mongosh writes it: `find`, `deleteOne`, `aggregate`, `runCommand`.
    pub method: String,
    /// The arguments, canonical Extended JSON.
    pub arguments: Vec<Json>,
    /// For a method that returns many documents, how many to return at most (R9.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// How long the server may work on it, in milliseconds (R9.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit_ms: Option<u64>,
    /// The session the method runs in, as the engine method `startSession` named it (`playground.sessions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// A command to Redis: its name and arguments as bytes, in the database the request names (R5.5).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisRequest {
    /// The number of the database.
    pub database: u32,
    /// The command's name and arguments.
    pub command: Vec<Bytes>,
    /// How long the server may work on it, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit_ms: Option<u64>,
}

/// A request to one of the engines. In JSON, the field `engine` says which.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "engine", rename_all = "lowercase")]
pub enum EngineRequest {
    /// A call to MongoDB.
    Mongodb(MongoRequest),
    /// A command to Redis.
    Redis(RedisRequest),
}

/// A request to an engine on one connection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ConnectionRequest {
    /// The connection.
    pub connection: ConnectionId,
    /// The request.
    pub request: EngineRequest,
}

/// The tag of a map in a [`RedisReply`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MapTag {
    /// `"map"`.
    Map,
}

/// The tag of an error in a [`RedisReply`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorTag {
    /// `"error"`.
    Error,
}

/// A reply of Redis as the engine gives it back: every string as bytes (R5.5), numbers as numbers, arrays and sets as
/// arrays, maps as their entries in order, and an error inside a reply as its message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RedisReply {
    /// No value.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number (an integer of RESP, as JavaScript held it, or a double).
    Number(#[serde(serialize_with = "crate::json::serialize_js_number")] f64),
    /// A string, as bytes.
    Bytes(Bytes),
    /// An array, a set or a push.
    Array(Vec<RedisReply>),
    /// A map, its entries in order.
    Map {
        /// Always `"map"`.
        kind: MapTag,
        /// The entries.
        entries: Vec<(RedisReply, RedisReply)>,
    },
    /// An error inside a reply.
    Error {
        /// Always `"error"`.
        kind: ErrorTag,
        /// The server's message.
        message: String,
    },
}

impl RedisReply {
    /// The bytes of a string reply.
    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes.as_slice()),
            _ => None,
        }
    }

    /// The text of a string reply, when it is UTF-8.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Bytes(bytes) => bytes.as_text(),
            _ => None,
        }
    }

    /// The number of a number reply.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// The items of an array reply.
    #[must_use]
    pub fn items(&self) -> Option<&[RedisReply]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// A reply of MongoDB as the engine gives it back: the reply document, or the documents of a cursor, as canonical
/// Extended JSON, so that `Int32` and `Double`, `Long` and `Decimal128` stay apart.
pub type MongoReply = Json;

/// A Redis command from words of text: `redis_command(0, &["DEL", "orders:42"])`.
#[must_use]
pub fn redis_command(database: u32, words: &[&str]) -> RedisRequest {
    RedisRequest { database, command: words.iter().map(|word| Bytes::from_text(word)).collect(), time_limit_ms: None }
}

/// A Redis command from words of bytes.
#[must_use]
pub fn redis_command_bytes(database: u32, words: Vec<Bytes>) -> RedisRequest {
    RedisRequest { database, command: words, time_limit_ms: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mongo_request_is_the_json_of_the_window() {
        let request = EngineRequest::Mongodb(MongoRequest {
            database: "shop".into(),
            collection: Some("orders".into()),
            method: "find".into(),
            arguments: vec![json!({})],
            limit: Some(50),
            time_limit_ms: None,
            session: None,
        });
        assert_eq!(
            serde_json::to_value(&request).unwrap_or_default(),
            json!({ "engine": "mongodb", "database": "shop", "collection": "orders", "method": "find",
                    "arguments": [{}], "limit": 50 })
        );
    }

    #[test]
    fn redis_replies_read_back_in_each_form() {
        let text = r#"[null,true,3,{"__datardo_bytes":"YQ=="},{"kind":"map","entries":[[{"__datardo_bytes":"YQ=="},1]]},{"kind":"error","message":"ERR"}]"#;
        let reply: RedisReply = serde_json::from_str(text).unwrap_or(RedisReply::Null);
        let items = reply.items().unwrap_or_default();
        assert_eq!(items.len(), 6);
        assert_eq!(items[0], RedisReply::Null);
        assert_eq!(items[3].text(), Some("a"));
        assert!(matches!(items[4], RedisReply::Map { .. }));
        assert!(matches!(items[5], RedisReply::Error { .. }));
        assert_eq!(serde_json::to_string(&reply).unwrap_or_default(), text);
    }
}
