//! Ported from `src/features/connection/state.ts`
//! Feature: connection.state — keeps the state of every saved connection from what happens to its client, and takes
//! the latency of the current one from its ping. The ping itself is the one `nav.ping` sends: this module says what to
//! send and what its answer does to the state.

use super::text::state_text;
use super::types::{connection_by_id, json_fields};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest, redis_command};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How often the current connection is pinged (connection.state, `nav.ping`).
pub const PING_EVERY_MS: u64 = 10_000;

/// How long a ping has to answer before it reads *no answer*.
pub const PING_ANSWER_MS: u64 = 5000;

/// The ping of an engine: `db.adminCommand({ ping: 1 })` or `PING`.
#[must_use]
pub fn ping_request(engine: EngineName) -> EngineRequest {
    match engine {
        EngineName::Mongodb => EngineRequest::Mongodb(MongoRequest {
            database: "admin".to_owned(),
            collection: None,
            method: "runCommand".to_owned(),
            arguments: vec![json!({ "ping": { "$numberInt": "1" } })],
            limit: None,
            time_limit_ms: Some(PING_ANSWER_MS),
            session: None,
        }),
        EngineName::Redis => {
            let mut ping = redis_command(0, &["PING"]);
            ping.time_limit_ms = Some(PING_ANSWER_MS);
            EngineRequest::Redis(ping)
        }
    }
}

/// Feature: connection.state — the ping of the connection `args.connection`.
///
/// # Errors
///
/// No connection is saved with that id.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_fields(Some(args));
    let id = ConnectionId::from(fields.get("connection").and_then(Json::as_str).unwrap_or(""));
    let Some(connection) = connection_by_id(context, &id) else {
        return Err(Failure::new(format!("No connection is saved with the id {id}.")));
    };
    let ping = ConnectionRequest { connection: id.clone(), request: ping_request(connection.saved.engine) };
    Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![ping], failed_requests: None }))
}

/// How a ping ended: answered in time, answered after the 5 seconds, or *no answer* (an error, or nothing).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PingOutcome {
    /// In time.
    Answered,
    /// After the 5 seconds.
    Late,
    /// An error, or nothing.
    NoAnswer,
}

/// Feature: connection.state — a reply to the ping is an answer; an error never reaches here.
///
/// # Errors
///
/// None.
pub fn parse(_replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(json!("answered"))
}

/// The state after a ping of the current connection: *no answer* starts reconnecting; a late reply changes nothing.
#[must_use]
pub fn state_after_ping(state: ConnectionStateName, ping: PingOutcome) -> ConnectionStateName {
    if state == ConnectionStateName::Connected && ping == PingOutcome::NoAnswer {
        ConnectionStateName::Reconnecting
    } else {
        state
    }
}

/// The state as it is written: **not connected**, **connecting…**, **connected**, **reconnecting…**, **failed**.
#[must_use]
pub fn connection_state_text(state: ConnectionStateName) -> &'static str {
    state_text(state)
}

/// Feature: connection.state.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.state", request, parse, after: None };

#[cfg(test)]
mod connection_state {
    use super::*;
    use crate::connection::testing::{app_context, assert_match, decided, redis_connection, started, state_of};
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::json::{Bytes, to_json};
    use serde_json::json;

    #[test]
    fn the_states_and_their_texts() {
        let texts: Vec<&str> = [
            ConnectionStateName::NotConnected,
            ConnectionStateName::Connecting,
            ConnectionStateName::Connected,
            ConnectionStateName::Reconnecting,
            ConnectionStateName::Failed,
        ]
        .into_iter()
        .map(connection_state_text)
        .collect();
        assert_eq!(texts, ["not connected", "connecting…", "connected", "reconnecting…", "failed"]);
    }

    #[test]
    fn one_ping_every_10_seconds_which_has_5_seconds_to_answer_ping_on_admin_or_ping() {
        assert_eq!(PING_EVERY_MS, 10_000);
        assert_eq!(PING_ANSWER_MS, 5000);
        assert_match(
            &ping_request(EngineName::Mongodb),
            &json!({
                "engine": "mongodb",
                "database": "admin",
                "method": "runCommand",
                "arguments": [{ "ping": { "$numberInt": "1" } }],
                "timeLimitMs": 5000,
            }),
        );
        let words: Vec<String> = match ping_request(EngineName::Redis) {
            EngineRequest::Redis(redis) => {
                redis.command.iter().map(|word| word.as_text().unwrap_or("").to_owned()).collect()
            }
            EngineRequest::Mongodb(_) => Vec::new(),
        };
        assert_eq!(words, ["PING"]);
    }

    #[test]
    fn the_ping_of_a_saved_connection_goes_to_that_connection() {
        let cache = redis_connection(&json!({}));
        let context = app_context("connection.state", state_of(std::slice::from_ref(&cache)));
        let read = started(request(&context, &json!({ "connection": "c-cache" })));
        assert_match(&read, &json!({ "kind": "engine", "requests": [{ "connection": "c-cache" }] }));
    }

    #[test]
    fn a_ping_with_no_answer_puts_the_connection_in_reconnecting_a_late_reply_changes_nothing() {
        let pong = Reply::Redis(RedisReply::Bytes(Bytes::from_text("PONG")));
        assert_eq!(decided(parse(&[pong], &Json::Null)), to_json(&PingOutcome::Answered));
        let connected = ConnectionStateName::Connected;
        assert_eq!(state_after_ping(connected, PingOutcome::NoAnswer), ConnectionStateName::Reconnecting);
        assert_eq!(state_after_ping(connected, PingOutcome::Late), connected);
        assert_eq!(state_after_ping(connected, PingOutcome::Answered), connected);
        assert_eq!(
            state_after_ping(ConnectionStateName::NotConnected, PingOutcome::NoAnswer),
            ConnectionStateName::NotConnected
        );
    }
}
