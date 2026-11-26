//! Ported from `src/features/monitor/parts/requests.ts`
//! The calls the Monitor page and the Index advisor send to MongoDB, and the steps of their plans, written as the
//! cards write them: `db.adminCommand({ killOp: 1, op: 4721 })` for a command of the admin database, and
//! `db.getSiblingDB("shop").runCommand({ profile: 1, slowms: 100 })` for a command of another one.

use crate::js_like::json_text;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{EngineStep, FailedRequests, ReadRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};

/// How long a command of the page may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const COMMAND_TIME_LIMIT_MS: u64 = 10_000;

/// How long the aggregations and counts of the cluster may take, in milliseconds (the cards' `maxTimeMS` 15,000).
pub const CLUSTER_TIME_LIMIT_MS: u64 = 15_000;

/// How long a write the page plans may take, in milliseconds (Datardo's choice, R9.2).
pub const WRITE_TIME_LIMIT_MS: u64 = 60_000;

/// A command of the admin database: `db.adminCommand(command)`, within [`COMMAND_TIME_LIMIT_MS`] unless told.
#[must_use]
pub fn admin_command(command: Json, time_limit_ms: Option<u64>) -> MongoRequest {
    database_command("admin", command, time_limit_ms)
}

/// A command of a database: `db.getSiblingDB("shop").runCommand(command)`, within [`COMMAND_TIME_LIMIT_MS`] unless
/// told.
#[must_use]
pub fn database_command(database: &str, command: Json, time_limit_ms: Option<u64>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![command],
        limit: None,
        time_limit_ms: Some(time_limit_ms.unwrap_or(COMMAND_TIME_LIMIT_MS)),
        session: None,
    }
}

/// What a method of a collection is sent with.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CollectionCall {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The method, as mongosh writes it.
    pub method: String,
    /// Its arguments, canonical Extended JSON.
    pub arguments: Vec<Json>,
    /// For a method that returns many documents, how many at most (R9.2).
    pub limit: Option<u64>,
    /// How long it may take; [`COMMAND_TIME_LIMIT_MS`] when `None`.
    pub time_limit_ms: Option<u64>,
}

/// A method of a collection: `db.getSiblingDB("shop").orders.aggregate([…])`.
#[must_use]
pub fn collection_call(call: CollectionCall) -> MongoRequest {
    MongoRequest {
        database: call.database,
        collection: Some(call.collection),
        method: call.method,
        arguments: call.arguments,
        limit: call.limit,
        time_limit_ms: Some(call.time_limit_ms.unwrap_or(COMMAND_TIME_LIMIT_MS)),
        session: None,
    }
}

/// The read of requests on one connection. A request that fails is given to `parse` as `{ kind: 'error', message,
/// code }` (`parts/failure.rs`), so that each part of a page says its own error and the others are still shown.
#[must_use]
pub fn engine_read(connection: &ConnectionId, requests: Vec<MongoRequest>) -> ReadRequest {
    ReadRequest::Engine {
        requests: requests
            .into_iter()
            .map(|request| ConnectionRequest {
                connection: connection.clone(),
                request: EngineRequest::Mongodb(request),
            })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }
}

fn arguments_text(request: &MongoRequest) -> String {
    request.arguments.iter().map(|argument| mongosh_value(argument, WHOLE_VALUE)).collect::<Vec<_>>().join(", ")
}

/// Whether a part of a name is an identifier: `^[A-Za-z_$][\w$]*$`.
fn is_identifier(part: &str) -> bool {
    let mut characters = part.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$')
}

/// A collection whose name is identifiers joined by dots, which mongosh reaches as properties: `system.profile`.
fn is_dotted_name(collection: &str) -> bool {
    collection.contains('.') && collection.split('.').all(is_identifier)
}

/// A step of a plan that sends a request, its text as the cards write it: `db.adminCommand(…)` for a command of
/// admin, `db.getSiblingDB("shop").system.profile.drop()` for a collection named with dots, and otherwise as
/// `runner.step-text` writes it.
#[must_use]
pub fn mongo_step(connection: &ConnectionId, request: MongoRequest, writes: bool) -> EngineStep {
    let text = if request.database == "admin" && request.collection.is_none() && request.method == "runCommand" {
        format!("db.adminCommand({})", arguments_text(&request))
    } else if let Some(collection) = request.collection.as_deref().filter(|collection| is_dotted_name(collection)) {
        let database = format!("db.getSiblingDB({})", json_text(&Json::String(request.database.clone())));
        format!("{database}.{collection}.{}({})", request.method, arguments_text(&request))
    } else {
        step_text(StepToWrite::Engine(&EngineRequest::Mongodb(request.clone())), None)
    };
    EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: connection.clone(),
        request: EngineRequest::Mongodb(request),
        writes,
    }
}

/// `shop.orders`, as the cards write a namespace.
#[must_use]
pub fn namespace_of(database: &str, collection: &str) -> String {
    format!("{database}.{collection}")
}

/// A namespace split at its first dot: `shop.orders.archive` is the collection `orders.archive` of `shop`.
#[must_use]
pub fn split_namespace(namespace: &str) -> (String, String) {
    match namespace.split_once('.') {
        Some((database, collection)) => (database.to_owned(), collection.to_owned()),
        None => (namespace.to_owned(), String::new()),
    }
}

/// The characters of a regular expression escaped, so that the text is matched as it is.
#[must_use]
pub fn escape_regular_expression(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if ".*+?^${}()|[]\\".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn writes_a_command_of_admin_and_a_dotted_collection_as_the_cards_do() {
        let connection = ConnectionId::from("c-local");
        let kill = mongo_step(&connection, admin_command(json!({ "killOp": 1, "op": 4721 }), None), true);
        assert_eq!(kill.text, "db.adminCommand({ killOp: 1, op: 4721 })");
        let drop = mongo_step(
            &connection,
            collection_call(CollectionCall {
                database: "shop".into(),
                collection: "system.profile".into(),
                method: "drop".into(),
                ..CollectionCall::default()
            }),
            true,
        );
        assert_eq!(drop.text, "db.getSiblingDB(\"shop\").system.profile.drop()");
        assert_eq!(
            to_json(&drop.request),
            json!({ "engine": "mongodb", "database": "shop", "collection": "system.profile", "method": "drop",
                "arguments": [], "timeLimitMs": 10_000 })
        );
    }

    #[test]
    fn splits_a_namespace_at_its_first_dot_and_escapes_a_pattern() {
        assert_eq!(split_namespace("shop.orders.archive"), ("shop".to_owned(), "orders.archive".to_owned()));
        assert_eq!(split_namespace("shop"), ("shop".to_owned(), String::new()));
        assert_eq!(escape_regular_expression("a.b*(c)"), "a\\.b\\*\\(c\\)");
    }
}
