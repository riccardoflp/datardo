//! What the unit tests of the Server area build their inputs from (`test/unit/server/context.ts`): the connections
//! Cache local (allows writes) and Cache production (read-only), a context on one of them, replies recorded from
//! Redis 7.4, and the text of commands.

use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, RedisRequest};
use datardo_shared::feature::{Context, Decided, Outcome, Plan, Platform, ReadRequest, ReadStart, Reply, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::text_decode;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use datardo_shared::zone::LocalZone;
use serde_json::json;
use std::sync::Arc;

pub(crate) use crate::tree::testing::{recorded_bytes, recorded_redis};

/// The zone the tests run in.
pub(crate) const ZONE: LocalZone = LocalZone::UTC;

/// Cache local: a Redis connection that allows writes.
pub(crate) fn cache_local() -> ConnectionView {
    crate::connection::testing::redis_connection(&json!({}))
}

/// Cache production: a read-only Redis connection.
pub(crate) fn cache_production() -> ConnectionView {
    crate::connection::testing::redis_connection(
        &json!({ "id": "c-production", "name": "Cache production", "readOnly": true }),
    )
}

/// The app's state with both connections, connected, Cache local current.
pub(crate) fn server_state() -> AppState {
    let local = cache_local();
    let production = cache_production();
    let mut state = crate::connection::testing::state_with(
        &[local.clone(), production.clone()],
        &[(local.saved.id.as_str(), "connected"), (production.saved.id.as_str(), "connected")],
        false,
    );
    state.nav.current = Some(local.saved.id.clone());
    state
}

/// A context of a feature started on a connection, at a fixed time.
pub(crate) fn context_on(feature: &str, connection: &ConnectionView, state: AppState) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: 1_763_400_000_000.0,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Connection { connection: connection.saved.id.clone() },
        state: Arc::new(state),
        zone: ZONE,
    }
}

/// A context of a feature started on Cache local, in the state of the tests.
pub(crate) fn context_on_local(feature: &str) -> Context {
    context_on(feature, &cache_local(), server_state())
}

/// An error reply, as `parse` receives it in place of the reply of a request that failed.
pub(crate) fn failed(message: &str) -> Reply {
    Reply::Failed { message: message.to_owned(), code: None }
}

/// Text as the reply of Redis of its bytes.
pub(crate) fn bytes(value: &str) -> Reply {
    recorded_bytes(value.as_bytes())
}

/// A recorded reply of the fixtures, by its name.
pub(crate) fn fixture(name: &str) -> &'static str {
    match name {
        "redis-7.4-replica-info-replication.txt" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-replica-info-replication.txt")
        }
        "redis-7.4-server-client-list.txt" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-client-list.txt")
        }
        "redis-7.4-server-info-replication.txt" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-info-replication.txt")
        }
        "redis-7.4-server-info.txt" => include_str!("../../../../test/fixtures/replies/redis-7.4-server-info.txt"),
        "redis-7.4-server-memory-doctor.txt" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-memory-doctor.txt")
        }
        "redis-7.4-server-config-get-all-resp2.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-config-get-all-resp2.json")
        }
        "redis-7.4-server-config-get-all-resp3.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-config-get-all-resp3.json")
        }
        "redis-7.4-server-memory-stats-resp2.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-memory-stats-resp2.json")
        }
        "redis-7.4-server-memory-stats-resp3.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-memory-stats-resp3.json")
        }
        "redis-7.4-server-memory-usage.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-memory-usage.json")
        }
        "redis-7.4-server-scan.json" => include_str!("../../../../test/fixtures/replies/redis-7.4-server-scan.json"),
        "redis-7.4-server-slowlog.json" => {
            include_str!("../../../../test/fixtures/replies/redis-7.4-server-slowlog.json")
        }
        "redis-7.4-server-type.json" => include_str!("../../../../test/fixtures/replies/redis-7.4-server-type.json"),
        _ => panic!("no fixture {name}"),
    }
}

/// A recorded text reply of the fixtures (`recordedBytes`), as its bytes.
pub(crate) fn recorded_text(name: &str) -> Reply {
    recorded_bytes(fixture(name).as_bytes())
}

/// A recorded reply of the fixtures written as JSON (`recordedRedis`).
pub(crate) fn recorded(name: &str) -> Reply {
    recorded_redis(fixture(name))
}

/// A command as one line of text: `CLIENT KILL ID 42`.
pub(crate) fn command_text(request: &RedisRequest) -> String {
    request.command.iter().map(|word| text_decode(word.as_slice())).collect::<Vec<_>>().join(" ")
}

/// The commands a Read sends, as lines of text.
pub(crate) fn commands_of(read: &Decided<ReadStart>) -> Vec<String> {
    match read {
        Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) => requests
            .iter()
            .map(|each| match &each.request {
                EngineRequest::Redis(request) => command_text(request),
                EngineRequest::Mongodb(_) => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The plan of an outcome, or a failure of the test.
pub(crate) fn plan_of(outcome: &Decided<Outcome>) -> &Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// A time of the day of 19 November 2026, where the tests run.
pub(crate) fn at(hours: i64, minutes: i64, seconds: i64) -> f64 {
    at_day(hours, minutes, seconds, 19)
}

/// A time of a day of November 2026, where the tests run.
pub(crate) fn at_day(hours: i64, minutes: i64, seconds: i64, day: i64) -> f64 {
    ZONE.time(2026, 10, day, hours, minutes, seconds).unwrap()
}

/// A value as its JSON.
pub(crate) fn json_of<T: serde::Serialize>(value: &T) -> Json {
    serde_json::to_value(value).unwrap()
}
