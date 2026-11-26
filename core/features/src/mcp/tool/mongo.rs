//! Ported from `src/features/mcp/tool/mongo.ts`
//! The requests the tools send to MongoDB, each with the time limit of `mcp.output-limits`, and how their replies are
//! read: documents and values as mongosh syntax, numbers of every BSON type as numbers, objects as records.

use crate::mcp::output_limits::MAX_TIME_MS;
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::number_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::Failure;
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{date_parse, iso_string};
use datardo_shared::json::{Json, JsonObject};

/// What a request is sent on: the connection, the database, and the collection when the method is a collection's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MongoPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection, for a method of a collection.
    pub collection: Option<String>,
}

impl MongoPlace {
    /// A database of a connection.
    #[must_use]
    pub fn database(connection: &ConnectionId, database: &str) -> Self {
        Self { connection: connection.clone(), database: database.to_owned(), collection: None }
    }

    /// A collection of a database of a connection.
    #[must_use]
    pub fn collection(connection: &ConnectionId, database: &str, collection: &str) -> Self {
        Self { connection: connection.clone(), database: database.to_owned(), collection: Some(collection.to_owned()) }
    }
}

/// A call of a method, with `maxTimeMS` 30,000 (`timeLimitMs`, which the engine gives the server as `maxTimeMS`).
#[must_use]
pub fn mongo_call(place: &MongoPlace, method: &str, args: Vec<Json>, limit: Option<u64>) -> ConnectionRequest {
    let request = MongoRequest {
        database: place.database.clone(),
        collection: place.collection.clone(),
        method: method.to_owned(),
        arguments: args,
        limit,
        time_limit_ms: Some(MAX_TIME_MS),
        session: None,
    };
    ConnectionRequest { connection: place.connection.clone(), request: EngineRequest::Mongodb(request) }
}

/// `db.runCommand(command)` on a database, the command carrying `maxTimeMS: 30000` where the server accepts it.
#[must_use]
pub fn mongo_command(place: &MongoPlace, command: JsonObject) -> ConnectionRequest {
    let mut command = command;
    command.insert("maxTimeMS".to_owned(), Json::from(MAX_TIME_MS));
    mongo_call(
        &MongoPlace::database(&place.connection, &place.database),
        "runCommand",
        vec![Json::Object(command)],
        None,
    )
}

/// A record of a reply, or an empty one.
#[must_use]
pub fn record_of(value: Option<&Json>) -> JsonObject {
    value.and_then(Json::as_object).cloned().unwrap_or_default()
}

/// A field of a reply that is a record; `None` when the reply is not one or has no such field.
#[must_use]
pub fn field_of<'a>(value: Option<&'a Json>, name: &str) -> Option<&'a Json> {
    value.and_then(Json::as_object).and_then(|record| record.get(name))
}

/// The items of a reply that is a list, or none.
#[must_use]
pub fn list_of(value: Option<&Json>) -> &[Json] {
    value.and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

/// A number of a reply, whatever its BSON type (`{ $numberLong: "5" }`, `{ $numberInt: "5" }`, `5`).
#[must_use]
pub fn number_in(value: Option<&Json>) -> Option<f64> {
    number_of(value)
}

/// A text of a reply, or `None`.
#[must_use]
pub fn text_in(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str)
}

/// A value of a reply in mongosh syntax, on one line: `ObjectId("…")`, `ISODate("…")`, `NumberLong(5)`. A value
/// missing (`undefined` in TypeScript) is written `undefined`.
#[must_use]
pub fn shell_text(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), |value| formatted_value(value, Layout::OneLine, None))
}

/// A document in mongosh syntax, indented, as `find_documents` and `aggregate` give them.
#[must_use]
pub fn document_text(value: &Json) -> String {
    formatted_value(value, Layout::Pretty, None)
}

/// Documents in mongosh syntax inside `[ ]`; `[]` when there are none.
#[must_use]
pub fn documents_text(documents: &[Json]) -> String {
    if documents.is_empty() {
        return "[]".to_owned();
    }
    format!("[\n{}\n]", documents.iter().map(document_text).collect::<Vec<_>>().join(",\n"))
}

/// The milliseconds of a date of a reply (`{ $date: { $numberLong } }`, `{ $date: "…" }`), when it is one.
#[must_use]
pub fn date_in(value: Option<&Json>) -> Option<f64> {
    let date = field_of(value, "$date");
    if let Some(Json::String(text)) = date {
        let parsed = date_parse(text);
        return if parsed.is_nan() { None } else { Some(parsed) };
    }
    number_in(date)
}

/// A time in UTC to the second: `2026-11-17T10:20:30Z`.
///
/// # Errors
/// When `Date` cannot hold the time (JavaScript's `toISOString` throws `Invalid time value`).
pub fn utc_text(milliseconds: f64) -> Result<String, Failure> {
    let iso = iso_string(milliseconds).ok_or_else(|| Failure::new("Invalid time value"))?;
    // `2026-11-17T10:20:30.000Z` → `2026-11-17T10:20:30Z`.
    let cut = iso.len().checked_sub(5).filter(|at| {
        let tail = iso.as_bytes().get(*at..).unwrap_or_default();
        tail.len() == 5 && tail[0] == b'.' && tail[1..4].iter().all(u8::is_ascii_digit) && tail[4] == b'Z'
    });
    Ok(match cut {
        Some(at) => format!("{}Z", iso.get(..at).unwrap_or_default()),
        None => iso,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_carries_the_time_limit_and_a_date_reads_back() {
        let place = MongoPlace::collection(&ConnectionId::from("c-local"), "shop", "orders");
        let request = mongo_command(&place, json!({ "hello": 1 }).as_object().cloned().unwrap());
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({ "connection": "c-local", "request": { "engine": "mongodb", "database": "shop",
                    "method": "runCommand", "arguments": [{ "hello": 1, "maxTimeMS": 30000 }],
                    "timeLimitMs": 30000 } })
        );
        assert_eq!(date_in(Some(&json!({ "$date": { "$numberLong": "1763400000000" } }))), Some(1_763_400_000_000.0));
        assert_eq!(utc_text(1_763_400_000_000.0).unwrap(), "2025-11-17T17:20:00Z");
    }
}
