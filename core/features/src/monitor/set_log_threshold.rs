//! Ported from `src/features/monitor/set-log-threshold.ts`
//! Feature: monitor.set-log-threshold
//!
//! Changes the time over which the server writes an operation to its log as a slow query, without turning a
//! profiler on: `db.adminCommand({ profile: -1, slowms: 50 })`; the level `-1` leaves every profiler as it is. Started
//! with `{ connection, slowMs }`, the value of the section's control. It runs at once. Ported from Mongoster's
//! `src/monitor.ts › setProfile` (level `-1`).

use super::parts::ejson::int;
use super::parts::profiler_steps::{after_profiler, whole_milliseconds};
use super::parts::requests::{WRITE_TIME_LIMIT_MS, admin_command, mongo_step};
use super::read_slow_queries::DEFAULT_SLOW_MS;
use super::text;
use super::types::{required_connection, start_args};
use datardo_shared::feature::{
    Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde_json::json;

/// Feature: monitor.set-log-threshold — refused on a read-only connection; otherwise the one step.
///
/// # Errors
/// When it is started without a connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    if connection.read_only {
        return Ok(refuse("monitor.set-log-threshold/read-only", text::slow::profile::read_only(&connection.name)));
    }
    let slow_ms = whole_milliseconds(args.get("slowMs")).unwrap_or(DEFAULT_SLOW_MS);
    let shown = js_number_text(slow_ms);
    let command = json!({ "profile": int(-1.0), "slowms": int(slow_ms) });
    Ok(run(Plan {
        title: text::slow::log_threshold::title(&shown),
        steps: vec![Step::Engine(mongo_step(&connection.id, admin_command(command, Some(WRITE_TIME_LIMIT_MS)), true))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::slow::log_threshold::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_profiler(
            &connection,
            &text::slow::log_threshold::done(&shown),
            json!({ "connection": connection.id, "source": "log" }),
        ),
    }))
}

/// Feature: monitor.set-log-threshold.
pub const SET_LOG_THRESHOLD: OperationFeature = OperationFeature { id: "monitor.set-log-threshold", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_set_log_threshold {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{
            context_of, context_on, local, monitor_state, plan_of, production, started_with,
        };

        fn planned() -> Plan {
            plan_of(plan(
                &context_of("monitor.set-log-threshold"),
                &started_with(json!({ "connection": local().saved.id, "slowMs": 50 })),
            ))
        }

        #[test]
        fn sends_profile_1_slowms_50_and_says_that_the_operations_slower_than_50_ms_are_logged() {
            let shown = planned();
            assert_eq!(shown.title, "Log operations slower than 50 ms");
            let texts: Vec<&str> = shown.steps.iter().map(Step::text).collect();
            assert_eq!(texts, vec!["db.adminCommand({ profile: -1, slowms: 50 })"]);
            assert_json(
                &shown.after[0],
                &json!({ "kind": "notify", "level": "success", "text": "Operations slower than 50 ms are now logged." }),
            );
            assert_match(&shown.after[1], &json!({ "kind": "start", "feature": "monitor.read-slow-queries" }));
        }

        #[test]
        fn leaves_every_profiler_as_it_is_the_level_sent_is_1() {
            assert_match(
                &planned().steps[0],
                &json!({ "request": { "arguments": [{ "profile": { "$numberInt": "-1" } }] } }),
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            let refused = plan(
                &context_on("monitor.set-log-threshold", &production(), monitor_state()),
                &started_with(json!({ "connection": production().saved.id, "slowMs": 50 })),
            );
            assert_match(
                &refused.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.set-log-threshold/read-only" }),
            );
        }
    }
}
