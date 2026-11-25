//! Ported from `src/features/connection/reconnect.ts`
//! Feature: connection.reconnect — connects again a connection that was lost, by itself at growing intervals, or at
//! once when the user asks.

use super::connect::{connect_refusal, connect_step};
use super::disconnect::disconnect_step;
use super::text::plan_text;
use super::types::{nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step};

/// The waits before the attempts after a drop, then the last one again (Datardo's choice).
pub const RECONNECT_DELAYS_MS: [u64; 5] = [1000, 2000, 5000, 10_000, 30_000];

/// How long after the drop the attempts stop, and the connection is **failed** (Datardo's choice).
pub const GIVE_UP_AFTER_MS: u64 = 5 * 60_000;

/// How long a read started while reconnecting waits for the connection (connection.reconnect).
pub const READ_WAITS_MS: u64 = 10_000;

/// When the next attempt comes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NextAttempt {
    /// After this wait, in milliseconds.
    Wait(u64),
    /// Never: it would come after the 5 minutes.
    GiveUp,
}

/// The wait before the next attempt, given how many were made since the drop and how long ago the drop was;
/// [`NextAttempt::GiveUp`] when the next attempt would come after the 5 minutes.
#[must_use]
pub fn next_attempt(attempts_made: usize, since_drop_ms: u64) -> NextAttempt {
    let wait = RECONNECT_DELAYS_MS.get(attempts_made.min(RECONNECT_DELAYS_MS.len() - 1)).copied().unwrap_or(30_000);
    if since_drop_ms + wait > GIVE_UP_AFTER_MS { NextAttempt::GiveUp } else { NextAttempt::Wait(wait) }
}

/// Feature: connection.reconnect — `disconnect <name>`, then `connect <name>`; what connecting refuses ends it.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Reconnect", plan_text::NOTHING_TO_UNDO));
    };
    if let Some(refusal) = connect_refusal(context, connection) {
        return Ok(refusal);
    }
    Ok(plan_that_cannot_undo(
        format!("Reconnect {}", connection.saved.name),
        vec![Step::App(disconnect_step(connection)), Step::App(connect_step(connection, context.started_by))],
        NO_DANGER,
        plan_text::NOTHING_TO_UNDO,
    ))
}

/// Feature: connection.reconnect.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.reconnect", plan };

#[cfg(test)]
mod connection_reconnect {
    use super::*;
    use crate::connection::testing::{
        answers, assert_match, context_of, decided, mongo_connection, on, redis_connection, secrets, state_of,
        state_with, steps_of,
    };
    use serde_json::json;

    #[test]
    fn plans_disconnect_name_then_connect_name() {
        let local = mongo_connection(&json!({}));
        let state = state_with(std::slice::from_ref(&local), &[("c-local", "failed")], true);
        let outcome = decided(plan(&context_of("connection.reconnect", state, on(&local)), &answers(json!({}))));
        assert_eq!(steps_of(&outcome), ["disconnect Local", "connect Local"]);
    }

    #[test]
    fn refuses_what_connecting_refuses() {
        let lost = redis_connection(&json!({ "secrets": secrets(&json!({})) }));
        let context = context_of("connection.reconnect", state_of(std::slice::from_ref(&lost)), on(&lost));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({ "kind": "refuse", "code": "connection.connect/no-connection-string" }),
        );
    }

    #[test]
    fn tries_after_1_2_5_10_and_30_seconds_then_every_30_seconds_and_stops_after_5_minutes() {
        let waits: Vec<NextAttempt> = (0..7).map(|attempts| next_attempt(attempts, 0)).collect();
        let expected: Vec<NextAttempt> =
            [1000, 2000, 5000, 10_000, 30_000, 30_000, 30_000].into_iter().map(NextAttempt::Wait).collect();
        assert_eq!(waits, expected);
        assert_eq!(next_attempt(8, 270_000), NextAttempt::Wait(30_000));
        assert_eq!(next_attempt(9, 280_000), NextAttempt::GiveUp);
    }
}
