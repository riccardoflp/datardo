//! Ported from `src/features/connection/unlink-redis.ts`
//! Feature: connection.unlink-redis — stops publishing the writes of a MongoDB connection for redis-oplog, keeping
//! both connections and what the form says about what is published.

use super::text::{organize_text, plan_text};
use super::types::{app_step, connection_by_id, nothing_to_do, plan_that_cannot_undo, target_or_current};
use datardo_shared::feature::{After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Step};
use serde_json::json;

/// Feature: connection.unlink-redis — `unlink <name> from <Redis connection>`, with no confirmation.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some((connection, publishes_to)) = target_or_current(context)
        .and_then(|connection| connection.saved.publishes_to.as_ref().map(|to| (connection, to)))
    else {
        return Ok(nothing_to_do("Unlink the Redis connection", organize_text::CANNOT_UNDO_UNLINK));
    };
    let linked = connection_by_id(context, publishes_to).map_or(publishes_to.as_str(), |linked| &linked.saved.name);
    let step = app_step(
        "connection.unlink",
        json!({ "connection": connection.saved.id }),
        plan_text::unlink(&connection.saved.name, linked),
    );
    let mut outcome = plan_that_cannot_undo(
        organize_text::unlink_title(linked),
        vec![Step::App(step)],
        NO_DANGER,
        organize_text::CANNOT_UNDO_UNLINK,
    );
    if let Outcome::Run { plan } = &mut outcome {
        plan.after.push(After::Notify {
            level: Level::Info,
            text: organize_text::unlinked(&connection.saved.name),
            actions: None,
            details: None,
            element: None,
        });
    }
    Ok(outcome)
}

/// Feature: connection.unlink-redis.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.unlink-redis", plan };

#[cfg(test)]
mod connection_unlink_redis {
    use super::*;
    use crate::connection::testing::{
        answers, assert_match, context_of, decided, mongo_connection, on, plan_of, redis_connection, state_of,
    };
    use serde_json::json;

    #[test]
    fn removes_the_link_only_and_says_writes_are_no_longer_published() {
        let linked = mongo_connection(&json!({ "publishesTo": "c-cache" }));
        let state = state_of(&[linked.clone(), redis_connection(&json!({}))]);
        let plan =
            plan_of(&decided(plan(&context_of("connection.unlink-redis", state, on(&linked)), &answers(json!({})))));
        assert_eq!(plan["title"], "Unlink Cache local");
        let steps = plan["steps"].as_array().cloned().unwrap_or_default();
        assert_eq!(steps.len(), 1);
        assert_match(
            &steps[0],
            &json!({ "kind": "app", "action": "connection.unlink", "args": { "connection": "c-local" } }),
        );
        assert!(steps[0]["text"].is_string());
        assert_eq!(steps[0].as_object().map(serde_json::Map::len), Some(4));
        assert_match(
            &plan["after"][0],
            &json!({ "kind": "notify", "text": "Writes through Local are no longer published for redis-oplog." }),
        );
    }
}
