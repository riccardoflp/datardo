//! Ported from `src/features/monitor/step-down.ts`
//! Feature: monitor.step-down
//!
//! Asks the primary of the replica set to step down, so that the members elect another one: `db.adminCommand({
//! replSetStepDown: 60, secondaryCatchUpPeriodSecs: 10 })`, after a confirmation. It reads `hello` first
//! (`monitor.read-replication`, step `hello`) for the name of the set and its primary as they are now. The command
//! goes to the server the connection reaches: the driver sends it to the primary. Ported from Mongoster's
//! `src/monitor.ts › stepDown`.

use super::parts::ejson::{field, int, is_record};
use super::parts::requests::{WRITE_TIME_LIMIT_MS, admin_command, mongo_step};
use super::text;
use super::types::{required_connection, start_args};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, Step, Undo, need_read, refuse,
    run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// How long the primary does not seek election, in seconds.
pub const STEP_DOWN_SECONDS: f64 = 60.0;

/// How long it waits for a secondary to catch up, in seconds.
pub const CATCH_UP_SECONDS: f64 = 10.0;

/// The set and its primary, when `hello` found both: the JSON of a `monitor.read-replication` read of the step
/// `hello`.
fn primary_of(read: Option<&Json>) -> Option<(String, String)> {
    let read = read.filter(|read| is_record(*read))?;
    if field(read, "step").and_then(Json::as_str) != Some("hello") {
        return None;
    }
    let server = field(read, "server");
    if field(server, "kind").and_then(Json::as_str) != Some("read") {
        return None;
    }
    let value = field(server, "value");
    if field(value, "kind").and_then(Json::as_str) != Some("replica-set") {
        return None;
    }
    let primary = field(value, "primary").and_then(Json::as_str)?;
    let set_name = field(value, "setName").and_then(Json::as_str).unwrap_or_default();
    Some((set_name.to_owned(), primary.to_owned()))
}

/// Feature: monitor.step-down — refused without a primary, on a read-only connection; otherwise the one step.
///
/// # Errors
/// When it is started on no connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let connection = required_connection(context, &Json::Object(start_args(answers)))?;
    if connection.read_only {
        return Ok(refuse("monitor.step-down/read-only", text::read_only(&connection.name)));
    }
    if !answers.contains_key("hello") {
        return Ok(need_read(
            "hello",
            "monitor.read-replication",
            json!({ "connection": connection.id, "step": "hello" }),
        ));
    }
    let Some((set_name, primary)) = primary_of(answers.get("hello")) else {
        return Ok(refuse("monitor.step-down/no-primary", text::replication::step_down::NO_PRIMARY));
    };
    let command =
        json!({ "replSetStepDown": int(STEP_DOWN_SECONDS), "secondaryCatchUpPeriodSecs": int(CATCH_UP_SECONDS) });
    let step = mongo_step(&connection.id, admin_command(command, Some(WRITE_TIME_LIMIT_MS)), true);
    Ok(run(Plan {
        title: text::replication::step_down::title(&primary, &set_name),
        steps: vec![Step::Engine(step)],
        danger: Danger::Confirm {
            text: format!(
                "{}\n{}",
                text::replication::step_down::question(&primary, &set_name),
                text::replication::step_down::WARNING
            ),
            button: text::replication::step_down::BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::replication::step_down::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: text::replication::step_down::done(&primary),
                actions: None,
                details: None,
                element: None,
            },
            After::Start {
                feature: FeatureId::from("monitor.read-replication"),
                target: Target::Connection { connection: connection.id.clone() },
                args: Some(json!({ "connection": connection.id, "step": "hello" })),
            },
        ],
    }))
}

/// Feature: monitor.step-down, as the runner starts it.
pub const STEP_DOWN: OperationFeature = OperationFeature { id: "monitor.step-down", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_step_down {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::read_replication::replication_read;
        use crate::monitor::testing::{
            context_of, context_on, decided, monitor_state, plan_of, production, started_with,
        };
        use datardo_shared::json::to_json;

        fn primary() -> Json {
            json!({ "setName": "rs0", "primary": "db1.example.net:27017", "me": "db1.example.net:27017", "ok": 1 })
        }

        fn with_hello(reply: Json) -> Answers {
            let mut answers = started_with(json!({ "connection": "c-local" }));
            answers.insert("hello".to_owned(), to_json(&replication_read(&[reply], &json!({ "step": "hello" }))));
            answers
        }

        #[test]
        fn reads_hello_first() {
            let outcome =
                decided(plan(&context_of("monitor.step-down"), &started_with(json!({ "connection": "c-local" }))));
            assert_eq!(
                to_json(&outcome),
                json!({ "kind": "read", "need": { "key": "hello", "read": "monitor.read-replication",
                    "args": { "connection": "c-local", "step": "hello" } } })
            );
        }

        #[test]
        fn shows_the_confirmation_with_the_step_and_the_button_step_down_on_rs0_with_the_primary_db1_example_net_27017()
        {
            let shown = plan_of(plan(&context_of("monitor.step-down"), &with_hello(primary())));
            assert_eq!(shown.title, "Step down the primary db1.example.net:27017 of rs0");
            assert_eq!(
                shown.steps.iter().map(Step::text).collect::<Vec<_>>(),
                ["db.adminCommand({ replSetStepDown: 60, secondaryCatchUpPeriodSecs: 10 })"]
            );
            assert_match(&shown.steps[0], &json!({ "kind": "engine", "writes": true }));
            assert_eq!(
                to_json(&shown.danger),
                json!({
                    "kind": "confirm",
                    "text": "Step down the primary db1.example.net:27017 of rs0?\nThe members elect a new primary: writes fail until then (usually a few seconds). The current primary can not be elected again for 60 seconds.",
                    "button": "Step down",
                })
            );
            assert_eq!(
                to_json(&shown.undo),
                json!({ "cannot": "The election is the replica set’s: it cannot be undone." })
            );
        }

        #[test]
        fn says_the_primary_stepped_down_and_reads_the_replica_set_again() {
            let shown = plan_of(plan(&context_of("monitor.step-down"), &with_hello(primary())));
            assert_eq!(
                to_json(&shown.after[0]),
                json!({ "kind": "notify", "level": "success",
                    "text": "db1.example.net:27017 stepped down: a new primary is being elected." })
            );
            assert_match(
                &shown.after[1],
                &json!({ "kind": "start", "feature": "monitor.read-replication", "args": { "step": "hello" } }),
            );
        }

        #[test]
        fn refuses_without_a_primary_also_on_a_standalone_server_and_on_a_mongos() {
            for reply in
                [json!({ "setName": "rs0", "ok": 1 }), json!({ "ok": 1 }), json!({ "msg": "isdbgrid", "ok": 1 })]
            {
                let outcome = decided(plan(&context_of("monitor.step-down"), &with_hello(reply)));
                assert_eq!(
                    to_json(&outcome),
                    json!({ "kind": "refuse", "code": "monitor.step-down/no-primary",
                        "message": "There is no primary to step down." })
                );
            }
        }

        #[test]
        fn sends_nothing_on_a_read_only_connection_the_refusal_has_the_code_monitor_step_down_read_only() {
            let context = context_on("monitor.step-down", &production(), monitor_state());
            let outcome = decided(plan(&context, &started_with(json!({ "connection": "c-production" }))));
            assert_eq!(
                to_json(&outcome),
                json!({ "kind": "refuse", "code": "monitor.step-down/read-only",
                    "message": "The connection Production is read-only." })
            );
        }
    }
}
