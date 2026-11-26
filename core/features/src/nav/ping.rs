//! Ported from `src/features/nav/ping.ts`
//! Feature: nav.ping. How long the server of the current connection takes to answer, for the connection island and
//! the status line. It runs by itself while the current connection is connected: at once, then every 10 seconds, never
//! while the window is minimized or hidden, never on a connection that is not current. It is not work in progress and
//! writes no Log line.

use super::current_connection::current_of;
use super::text::ping as text;
use super::types::{ConnectionStatus, NavInput, SavedConnection, find_connection, nav_input, text_arg};
use datardo_shared::engine_request::{
    ConnectionRequest, EngineName, EngineRequest, MongoRequest, RedisReply, redis_command,
};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, json_to_number, math_round, text_decode, to_fixed};
use datardo_shared::json::Json;
use serde_json::json;

/// How often the current connection is pinged, in ms (Datardo's choice).
pub const PING_INTERVAL_MS: u64 = 10_000;
/// How long a reply is waited for before it reads *no answer*, in ms (Datardo's choice).
pub const PING_TIME_LIMIT_MS: u64 = 5000;
/// From how many ms a latency is shown in the warning color (Datardo's choice).
pub const SLOW_LATENCY_MS: f64 = 500.0;

/// The connection to ping: the current one, while it is connected; `None` otherwise.
#[must_use]
pub fn connection_to_ping(input: &NavInput) -> Option<&SavedConnection> {
    current_of(input).filter(|current| matches!(current.status, ConnectionStatus::Connected { .. }))
}

/// What is sent: `db.adminCommand({ ping: 1 })` to MongoDB, `PING` to Redis; nothing to a connection not connected.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let input = nav_input(&context.state);
    let connection = match text_arg(args, "connection") {
        Some(asked) => find_connection(&input.connections, Some(&ConnectionId::from(asked))),
        None => connection_to_ping(&input),
    };
    let requests = match connection {
        Some(connection) if matches!(connection.status, ConnectionStatus::Connected { .. }) => {
            let request = match connection.engine {
                EngineName::Mongodb => EngineRequest::Mongodb(MongoRequest {
                    database: "admin".to_owned(),
                    collection: None,
                    method: "runCommand".to_owned(),
                    arguments: vec![json!({ "ping": 1 })],
                    limit: None,
                    time_limit_ms: Some(PING_TIME_LIMIT_MS),
                    session: None,
                }),
                EngineName::Redis => EngineRequest::Redis(datardo_shared::engine_request::RedisRequest {
                    time_limit_ms: Some(PING_TIME_LIMIT_MS),
                    ..redis_command(0, &["PING"])
                }),
            };
            vec![ConnectionRequest { connection: connection.id.clone(), request }]
        }
        _ => Vec::new(),
    };
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// Whether the server answered: `{ ok: 1 }` from MongoDB, `PONG` from Redis. The time from sending to the reply is
/// measured by whoever sends it, around the request, and written by [`latency_text`].
#[must_use]
pub fn answered(replies: &[Reply]) -> bool {
    match replies.first() {
        Some(Reply::Redis(RedisReply::Bytes(bytes))) => text_decode(bytes.as_slice()) == "PONG",
        Some(Reply::Mongo(reply) | Reply::App(reply)) => match reply {
            Json::String(text) => text == "PONG",
            Json::Object(fields) => json_to_number(fields.get("ok")) == 1.0,
            _ => false,
        },
        _ => false,
    }
}

/// The replies read, as the result of the read.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Bool(answered(replies)))
}

/// A latency as the island and the status line write it: `<1 ms`, `4 ms`, `1.2 s`, or *no answer*.
#[must_use]
pub fn latency_text(milliseconds: Option<f64>) -> String {
    let Some(milliseconds) = milliseconds else {
        return text::NO_ANSWER.to_owned();
    };
    if milliseconds < 1.0 {
        return "<1 ms".to_owned();
    }
    if milliseconds < 1000.0 {
        return format!("{} ms", js_number_text(math_round(milliseconds)));
    }
    format!("{} s", to_fixed(milliseconds / 1000.0, 1))
}

/// Whether a latency is shown in the warning color.
#[must_use]
pub fn is_slow(milliseconds: Option<f64>) -> bool {
    milliseconds.is_some_and(|milliseconds| milliseconds >= SLOW_LATENCY_MS)
}

/// The latency of a connection, as last read, when it was read for it.
#[must_use]
pub fn latency_of(input: &NavInput, connection: &SavedConnection) -> Option<f64> {
    input
        .nav
        .latency
        .as_ref()
        .filter(|latency| latency.connection == connection.id)
        .and_then(|latency| latency.milliseconds)
}

/// The feature, as the runner starts it.
pub const PING: ReadFeature = ReadFeature { id: "nav.ping", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_ping {
        use super::super::*;
        use crate::nav::testing::{cache_local, context, input, local, nav_with, staging};
        use datardo_shared::json::Bytes;
        use datardo_shared::state::nav::NavState;

        #[test]
        fn pings_the_current_connection_while_it_is_connected_every_10_seconds_and_no_other() {
            assert_eq!(PING_INTERVAL_MS, 10_000);
            let current = |connections, current: Option<ConnectionId>| NavInput {
                connections,
                nav: NavState { current, ..nav_with() },
                ..input()
            };
            let nav = current(vec![local(), cache_local()], Some(local().id));
            assert_eq!(connection_to_ping(&nav).unwrap().id, "local");
            let nav = current(vec![local(), staging()], Some(staging().id));
            assert!(connection_to_ping(&nav).is_none());
            let nav = current(vec![local()], None);
            assert!(connection_to_ping(&nav).is_none());
        }

        #[test]
        fn sends_nothing_while_no_connection_is_connected_and_current() {
            let start = request(&context(nav_with(), "nav.ping"), &Json::Null).unwrap();
            assert_eq!(start, ReadStart::Request(ReadRequest::Engine { requests: Vec::new(), failed_requests: None }));
        }

        #[test]
        fn reads_a_reply_of_ok_1_or_pong_as_an_answer_and_nothing_else() {
            assert!(answered(&[Reply::Mongo(json!({ "ok": 1 }))]));
            assert!(answered(&[Reply::Mongo(json!("PONG"))]));
            assert!(answered(&[Reply::Redis(RedisReply::Bytes(Bytes::from_text("PONG")))]));
            assert!(!answered(&[Reply::Mongo(json!({ "ok": 0 }))]));
        }

        #[test]
        fn reads_0_4_ms_as_1_ms_4_4_ms_as_4_ms_1_240_ms_as_1_2_s() {
            assert_eq!(latency_text(Some(0.4)), "<1 ms");
            assert_eq!(latency_text(Some(4.4)), "4 ms");
            assert_eq!(latency_text(Some(1240.0)), "1.2 s");
        }

        #[test]
        fn reads_no_answer_when_nothing_came_within_5_seconds() {
            assert_eq!(PING_TIME_LIMIT_MS, 5000);
            assert_eq!(latency_text(None), "no answer");
        }

        #[test]
        fn shows_500_ms_or_more_in_the_warning_color() {
            assert_eq!([is_slow(Some(499.0)), is_slow(Some(500.0))], [false, true]);
        }
    }
}
