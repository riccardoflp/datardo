//! Ported from `src/features/connection/disconnect.ts`
//! Feature: connection.disconnect — closes the client of a connection, and its SSH tunnel.

use super::text::plan_text;
use super::types::{app_step, connections_of, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::feature::{Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step};
use datardo_shared::state::connections::connection_state;
use serde_json::json;

/// Whether a connection in this state has a client, or is getting one: what disconnecting closes.
#[must_use]
pub fn has_client(state: ConnectionStateName) -> bool {
    matches!(
        state,
        ConnectionStateName::Connected | ConnectionStateName::Connecting | ConnectionStateName::Reconnecting
    )
}

/// The step that disconnects: `disconnect <name>`.
#[must_use]
pub fn disconnect_step(connection: &ConnectionView) -> AppStep {
    app_step(
        "engine.disconnect",
        json!({ "connection": connection.saved.id }),
        plan_text::disconnect(&connection.saved.name),
    )
}

/// Feature: connection.disconnect — `disconnect <name>`, when the connection has a client.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Disconnect", plan_text::NOTHING_TO_UNDO));
    };
    let title = format!("Disconnect {}", connection.saved.name);
    if !has_client(connection_state(connections_of(&context.state), &connection.saved.id)) {
        return Ok(nothing_to_do(&title, plan_text::NOTHING_TO_UNDO));
    }
    Ok(plan_that_cannot_undo(
        title,
        vec![Step::App(disconnect_step(connection))],
        NO_DANGER,
        plan_text::NOTHING_TO_UNDO,
    ))
}

/// Feature: connection.disconnect.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.disconnect", plan };

#[cfg(test)]
mod connection_disconnect {
    use super::*;
    use crate::connection::testing::{
        answers, context_of, decided, mongo_connection, on, state_of, state_with, steps_of,
    };
    use serde_json::json;

    #[test]
    fn plans_disconnect_name_while_connected_connecting_or_reconnecting() {
        let local = mongo_connection(&json!({}));
        for state in ["connected", "connecting", "reconnecting"] {
            let state = state_with(std::slice::from_ref(&local), &[("c-local", state)], true);
            let outcome = decided(plan(&context_of("connection.disconnect", state, on(&local)), &answers(json!({}))));
            assert_eq!(steps_of(&outcome), ["disconnect Local"]);
        }
    }

    #[test]
    fn does_nothing_for_a_connection_that_is_not_connected() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.disconnect", state_of(std::slice::from_ref(&local)), on(&local));
        assert!(steps_of(&decided(plan(&context, &answers(json!({}))))).is_empty());
    }
}
