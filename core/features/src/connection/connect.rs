//! Ported from `src/features/connection/connect.ts`
//! Feature: connection.connect — opens the client of a connection the first time something needs it, with its TLS
//! settings and through its SSH tunnel, and learns what the server is.

use super::server_info::is_version_at_least;
use super::text::{connect_text, plan_text};
use super::types::{app_step, connections_of, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, StartedBy, Step, refuse,
};
use datardo_shared::json::{JsonObject, to_json};
use datardo_shared::state::connections::connection_state;
use serde_json::json;

/// The oldest Redis Datardo connects to (D11, R9.4).
pub const OLDEST_REDIS: [f64; 2] = [6.0, 2.0];

/// How long the MongoDB driver has to find a server when connecting (connection.connect).
pub const MONGO_SERVER_SELECTION_MS: u64 = 10_000;

/// How long a Redis server has to answer when connecting (Datardo's choice).
pub const REDIS_CONNECT_MS: u64 = 10_000;

/// The client name both engines give the server.
pub const CLIENT_NAME: &str = "datardo";

/// A refusal found once the server has answered: a Redis Cluster, a Sentinel, a server too old.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ServerRefusal {
    /// The code, written whole.
    pub code: &'static str,
    /// What the user is shown.
    pub message: String,
}

/// Feature: connection.connect — why Datardo refuses the server it reached, if it does.
#[must_use]
pub fn server_refusal(info: &ServerInfo) -> Option<ServerRefusal> {
    let ServerInfo::Redis(redis) = info else {
        return None;
    };
    match redis.mode.as_deref() {
        Some("cluster") => {
            return Some(ServerRefusal {
                code: "connection.connect/redis-cluster",
                message: connect_text::REDIS_CLUSTER.to_owned(),
            });
        }
        Some("sentinel") => {
            return Some(ServerRefusal {
                code: "connection.connect/redis-sentinel",
                message: connect_text::REDIS_SENTINEL.to_owned(),
            });
        }
        _ => {}
    }
    if is_version_at_least(&redis.redis_version, &OLDEST_REDIS) {
        None
    } else {
        Some(ServerRefusal {
            code: "connection.connect/unsupported",
            message: connect_text::too_old(&redis.redis_version),
        })
    }
}

/// The step that connects: `connect <name>`. Started by a scheduled task or a tool of the MCP server, an SSH host key
/// that is not known is refused without asking (connection.trust-host-key).
#[must_use]
pub fn connect_step(connection: &ConnectionView, started_by: StartedBy) -> AppStep {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), json!(connection.saved.id));
    if started_by != StartedBy::User {
        args.insert("startedBy".to_owned(), to_json(&started_by));
    }
    app_step("engine.connect", args.into(), plan_text::connect(&connection.saved.name))
}

/// Why a connection cannot be connected before anything is tried: its secrets are not there.
#[must_use]
pub fn connect_refusal(context: &Context, connection: &ConnectionView) -> Option<Outcome> {
    if connection.secrets.connection_string {
        return None;
    }
    Some(if connections_of(&context.state).keychain {
        refuse("connection.connect/no-connection-string", connect_text::NO_CONNECTION_STRING)
    } else {
        refuse("connection.connect/no-secrets", connect_text::no_secrets(&connection.saved.name))
    })
}

/// Feature: connection.connect — `connect <name>`, unless it is connected already or its secrets are missing.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Connect", plan_text::NOTHING_TO_UNDO));
    };
    let title = plan_text::connecting(&connection.saved.hosts);
    let state = connection_state(connections_of(&context.state), &connection.saved.id);
    if matches!(state, ConnectionStateName::Connected | ConnectionStateName::Connecting) {
        return Ok(nothing_to_do(&title, plan_text::NOTHING_TO_UNDO));
    }
    if let Some(refusal) = connect_refusal(context, connection) {
        return Ok(refusal);
    }
    Ok(plan_that_cannot_undo(
        title,
        vec![Step::App(connect_step(connection, context.started_by))],
        NO_DANGER,
        plan_text::NOTHING_TO_UNDO,
    ))
}

/// Feature: connection.connect.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.connect", plan };

#[cfg(test)]
mod connection_connect {
    use super::*;
    use crate::connection::testing::{
        answers, assert_json, assert_match, context_of, decided, from_json, mongo_connection, on, secrets, state_of,
        state_with, steps_of,
    };
    use serde_json::json;

    #[test]
    fn plans_connect_name_as_an_app_step_with_no_danger() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.connect", state_of(std::slice::from_ref(&local)), on(&local));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "run",
                "plan": {
                    "steps": [{ "kind": "app", "action": "engine.connect", "args": { "connection": "c-local" }, "text": "connect Local" }],
                    "danger": { "kind": "none" },
                    "publishes": false,
                },
            }),
        );
    }

    #[test]
    fn does_nothing_for_a_connection_that_is_connected_already() {
        let local = mongo_connection(&json!({}));
        let state = state_with(std::slice::from_ref(&local), &[("c-local", "connected")], true);
        let outcome = decided(plan(&context_of("connection.connect", state, on(&local)), &answers(json!({}))));
        assert!(steps_of(&outcome).is_empty());
    }

    #[test]
    fn refuses_a_connection_whose_connection_string_is_missing_from_the_secret_storage() {
        let lost = mongo_connection(&json!({ "secrets": secrets(&json!({})) }));
        let context = context_of("connection.connect", state_of(std::slice::from_ref(&lost)), on(&lost));
        assert_json(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "refuse",
                "code": "connection.connect/no-connection-string",
                "message": "Connection string not found. Remove and re-add this connection.",
            }),
        );
    }

    #[test]
    fn refuses_a_connection_whose_secrets_were_never_written_with_no_keychain() {
        let lost = mongo_connection(&json!({ "secrets": secrets(&json!({})) }));
        let context = context_of("connection.connect", state_with(std::slice::from_ref(&lost), &[], false), on(&lost));
        assert_json(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "refuse",
                "code": "connection.connect/no-secrets",
                "message": "The secrets of Local were not saved: open its form and enter them again.",
            }),
        );
    }

    #[test]
    fn refuses_a_redis_cluster_a_sentinel_and_a_redis_older_than_6_2() {
        let redis = |more: datardo_shared::json::Json| -> ServerInfo {
            from_json(crate::connection::testing::merged(
                json!({ "engine": "redis", "product": "Redis", "version": "7.4.1", "redisVersion": "7.4.1" }),
                &more,
            ))
        };
        let refusal = |info: ServerInfo| server_refusal(&info).map(|refusal| (refusal.code, refusal.message));
        assert_eq!(
            refusal(redis(json!({ "mode": "cluster" }))),
            Some(("connection.connect/redis-cluster", "Redis Cluster is not supported yet.".to_owned()))
        );
        assert_eq!(
            refusal(redis(json!({ "mode": "sentinel" }))),
            Some(("connection.connect/redis-sentinel", "Redis Sentinel is not supported yet.".to_owned()))
        );
        assert_eq!(
            refusal(redis(json!({ "redisVersion": "5.0.14", "version": "5.0.14", "mode": "standalone" }))),
            Some((
                "connection.connect/unsupported",
                "Redis 5.0.14 is too old: Datardo needs Redis 6.2 or later.".to_owned()
            ))
        );
        assert_eq!(refusal(redis(json!({ "mode": "standalone" }))), None);
        assert_eq!(refusal(redis(json!({ "redisVersion": "6.2.0", "mode": "standalone" }))), None);
    }
}
