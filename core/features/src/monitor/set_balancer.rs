//! Ported from `src/features/monitor/set-balancer.ts`
//! Feature: monitor.set-balancer
//!
//! Stops the balancer of the cluster, or starts it again: `db.adminCommand({ balancerStop: 1 })` or
//! `db.adminCommand({ balancerStart: 1 })`, after a confirmation. Started with `{ connection, balancer }`, `balancer`
//! being `stop` or `start` (the button the section shows for the mode it read). Ported from Mongoster's
//! `src/monitor.ts › setBalancer`; `src/sharding.ts › setBalancer`.

use super::parts::ejson::int;
use super::parts::requests::{WRITE_TIME_LIMIT_MS, admin_command, mongo_step};
use super::text;
use super::text::sharding::set_balancer as words;
use super::types::{required_connection, start_args, text_arg};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// Feature: monitor.set-balancer — refused on a read-only connection and not through a mongos; otherwise one step.
///
/// # Errors
/// When it is started on no connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    if connection.read_only {
        return Ok(refuse("monitor.set-balancer/read-only", text::read_only(&connection.name)));
    }
    if !connection.mongos {
        return Ok(refuse("monitor.set-balancer/unsupported", words::UNSUPPORTED));
    }
    let stop = text_arg(&args, "balancer") != Some("start");
    let command = if stop { json!({ "balancerStop": int(1.0) }) } else { json!({ "balancerStart": int(1.0) }) };
    let step = mongo_step(&connection.id, admin_command(command, Some(WRITE_TIME_LIMIT_MS)), true);
    Ok(run(Plan {
        title: if stop { words::STOP_TITLE } else { words::START_TITLE }.to_owned(),
        steps: vec![Step::Engine(step)],
        danger: Danger::Confirm {
            text: if stop {
                format!("{}\n{}", words::STOP_QUESTION, words::STOP_WARNING)
            } else {
                format!("{}\n{}", words::START_QUESTION, words::START_WARNING)
            },
            button: if stop { words::STOP_BUTTON } else { words::START_BUTTON }.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: words::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: if stop { words::STOPPED } else { words::STARTED }.to_owned(),
                actions: None,
                details: None,
                element: None,
            },
            After::Start {
                feature: FeatureId::from("monitor.read-sharding"),
                target: Target::Connection { connection: connection.id.clone() },
                args: Some(json!({ "connection": connection.id, "step": "cluster", "full": true })),
            },
        ],
    }))
}

/// Feature: monitor.set-balancer.
pub const SET_BALANCER: OperationFeature = OperationFeature { id: "monitor.set-balancer", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_set_balancer {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::testing::{cluster, context_on, local, monitor_state, plan_of, production, started_with};
        use datardo_shared::json::to_json;

        fn context() -> Context {
            context_on("monitor.set-balancer", &cluster(), monitor_state())
        }

        fn texts(plan: &Plan) -> Vec<&str> {
            plan.steps.iter().map(Step::text).collect()
        }

        #[test]
        fn stops_the_balancer_the_confirmation_shows_balancer_stop_and_the_button_stop_balancer() {
            let shown =
                plan_of(plan(&context(), &started_with(json!({ "connection": "c-cluster", "balancer": "stop" }))));
            assert_eq!(shown.title, "Stop the balancer");
            assert_eq!(texts(&shown), ["db.adminCommand({ balancerStop: 1 })"]);
            assert_eq!(
                to_json(&shown.danger),
                json!({
                    "kind": "confirm",
                    "text": "Stop the balancer?\nNo more chunks are moved between the shards until it is started again: \
                        the data can become uneven and ranges can stay on shards outside their zone. A migration in \
                        progress is completed first (balancerStop waits for it).",
                    "button": "Stop balancer",
                })
            );
        }

        #[test]
        fn says_the_balancer_is_stopped_and_reads_the_cluster_again_in_full() {
            let shown =
                plan_of(plan(&context(), &started_with(json!({ "connection": "c-cluster", "balancer": "stop" }))));
            assert_eq!(
                to_json(&shown.after),
                json!([
                    { "kind": "notify", "level": "success", "text": "The balancer is stopped." },
                    { "kind": "start", "feature": "monitor.read-sharding",
                        "target": { "kind": "connection", "connection": "c-cluster" },
                        "args": { "connection": "c-cluster", "step": "cluster", "full": true } },
                ])
            );
            assert!(matches!(shown.undo, Undo::Cannot { .. }));
        }

        #[test]
        fn starts_the_balancer_with_balancer_start_and_says_it_is_started() {
            let shown =
                plan_of(plan(&context(), &started_with(json!({ "connection": "c-cluster", "balancer": "start" }))));
            assert_eq!(texts(&shown), ["db.adminCommand({ balancerStart: 1 })"]);
            assert_match(&shown.danger, &json!({ "button": "Start balancer" }));
            assert_match(&shown.after[0], &json!({ "text": "The balancer is started." }));
        }

        #[test]
        fn refuses_on_a_read_only_connection_monitor_set_balancer_read_only() {
            let outcome = plan(
                &context_on("monitor.set-balancer", &production(), monitor_state()),
                &started_with(json!({ "connection": "c-production" })),
            );
            assert_eq!(
                to_json(&outcome.unwrap()),
                json!({ "kind": "refuse", "code": "monitor.set-balancer/read-only",
                    "message": "The connection Production is read-only." })
            );
        }

        #[test]
        fn refuses_not_through_a_mongos_monitor_set_balancer_unsupported() {
            let outcome = plan(
                &context_on("monitor.set-balancer", &local(), monitor_state()),
                &started_with(json!({ "connection": "c-local" })),
            );
            assert_match(&outcome.unwrap(), &json!({ "kind": "refuse", "code": "monitor.set-balancer/unsupported" }));
        }
    }
}
