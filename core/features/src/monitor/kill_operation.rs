//! Ported from `src/features/monitor/kill-operation.ts`
//! Feature: monitor.kill-operation
//!
//! Stops one server operation in progress after a confirmation: `db.adminCommand({ killOp: 1, op: 4721 })`, with the
//! opid as `currentOp` gave it (a number, or the text of a mongos). Started with `{ connection, operation }`, the row
//! of the Operations section (`opid`, `type`, `namespace`, `microseconds`, `command`). Its client receives an error;
//! it cannot be undone. Not offered to an AI assistant. Ported from Mongoster's `src/monitor.ts › killOp`.

use super::parts::ejson::{int, number_field, record_of, text_field};
use super::parts::requests::{WRITE_TIME_LIMIT_MS, admin_command, mongo_step};
use super::parts::units::running_text;
use super::read_operations::Opid;
use super::text;
use super::types::{MonitorConnection, required_connection, start_args};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// The operation to kill, as its row gives it.
#[derive(Clone, PartialEq, Debug)]
pub struct OperationToKill {
    /// Its opid.
    pub opid: Opid,
    /// Its type.
    pub kind: String,
    /// Its namespace.
    pub namespace: String,
    /// How long it has run, in microseconds.
    pub microseconds: Option<f64>,
    /// Its command on one line.
    pub command: String,
}

/// The operation of the arguments, or `None` when it has no opid.
#[must_use]
pub fn operation_of_args(args: &Json) -> Option<OperationToKill> {
    let row = record_of(args).and_then(|args| args.get("operation"));
    let opid = match record_of(row).and_then(|row| row.get("opid")) {
        Some(Json::String(text)) => Opid::Text(text.clone()),
        _ => Opid::Number(number_field(row, "opid")?),
    };
    Some(OperationToKill {
        opid,
        kind: text_field(row, "type").unwrap_or_default().to_owned(),
        namespace: text_field(row, "namespace").unwrap_or_default().to_owned(),
        microseconds: number_field(row, "microseconds"),
        command: text_field(row, "command").unwrap_or_default().to_owned(),
    })
}

/// The opid as it is sent: a whole number as an Int32 or a Long, the text of a mongos as text.
#[must_use]
pub fn opid_value(opid: &Opid) -> Json {
    match opid {
        Opid::Text(text) => Json::String(text.clone()),
        Opid::Number(number) => int(*number),
    }
}

/// The text of the confirmation: the operation, its command on one line, then what killing it does.
#[must_use]
pub fn kill_text(operation: &OperationToKill) -> String {
    let running = operation.microseconds.map_or_else(|| text::operations::IDLE_RUNNING.to_owned(), running_text);
    let mut lines = vec![text::kill::operation(&operation.kind, &operation.namespace, &running)];
    if !operation.command.is_empty() {
        lines.push(operation.command.clone());
    }
    lines.push(text::kill::WARNING.to_owned());
    lines.join("\n")
}

/// What follows the kill: the notification, and the operations read again.
fn after_kill(connection: &MonitorConnection, opid: &str) -> Vec<After> {
    vec![
        After::Notify {
            level: Level::Success,
            text: text::kill::killed(opid),
            actions: None,
            details: None,
            element: None,
        },
        After::Start {
            feature: FeatureId::from("monitor.read-operations"),
            target: Target::Connection { connection: connection.id.clone() },
            args: Some(json!({ "connection": connection.id })),
        },
    ]
}

/// Feature: monitor.kill-operation — refused on a read-only connection; otherwise the one step, confirmed.
///
/// # Errors
/// When it is started without a connection, or on an operation without an opid.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    if connection.read_only {
        return Ok(refuse("monitor.kill-operation/read-only", text::read_only(&connection.name)));
    }
    let Some(operation) = operation_of_args(&args) else {
        return Err(Failure::new("monitor.kill-operation is started on an operation with an opid."));
    };
    let opid = operation.opid.text();
    let command = json!({ "killOp": int(1.0), "op": opid_value(&operation.opid) });
    Ok(run(Plan {
        title: text::kill::title(&opid),
        steps: vec![Step::Engine(mongo_step(&connection.id, admin_command(command, Some(WRITE_TIME_LIMIT_MS)), true))],
        danger: Danger::Confirm { text: kill_text(&operation), button: text::kill::BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: text::kill::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_kill(&connection, &opid),
    }))
}

/// Feature: monitor.kill-operation.
pub const KILL_OPERATION: OperationFeature = OperationFeature { id: "monitor.kill-operation", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_kill_operation {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{
            cluster, context_of, context_on, int, local, monitor_state, plan_of, production, started_with,
        };

        fn row() -> Json {
            json!({ "opid": 4721, "type": "find", "namespace": "shop.orders", "microseconds": 12_400_000,
                "command": "{ find: \"orders\", filter: { status: \"paid\" } }" })
        }

        fn planned() -> Plan {
            plan_of(plan(
                &context_of("monitor.kill-operation"),
                &started_with(json!({ "connection": local().saved.id, "operation": row() })),
            ))
        }

        #[test]
        fn shows_kill_operation_4721_with_the_operation_the_step_and_the_button_kill() {
            let shown = planned();
            assert_eq!(shown.title, "Kill operation 4721?");
            let texts: Vec<&str> = shown.steps.iter().map(Step::text).collect();
            assert_eq!(texts, vec!["db.adminCommand({ killOp: 1, op: 4721 })"]);
            assert_match(
                &shown.steps[0],
                &json!({ "kind": "engine", "writes": true, "request": { "database": "admin", "method": "runCommand",
                    "arguments": [{ "killOp": int(1), "op": int(4721) }] } }),
            );
            assert_json(
                &shown.danger,
                &json!({ "kind": "confirm",
                    "text": "find shop.orders — running 12.4 s\n{ find: \"orders\", filter: { status: \"paid\" } }\nThe operation is interrupted and its client receives an error. Writes already done are not undone.",
                    "button": "Kill" }),
            );
            assert_json(
                &shown.undo,
                &json!({ "cannot": "A killed operation cannot be started again, and what it wrote stays written." }),
            );
        }

        #[test]
        fn says_killed_operation_4721_and_reads_the_operations_again() {
            let shown = planned();
            assert_eq!(shown.after.len(), 2);
            assert_json(
                &shown.after[0],
                &json!({ "kind": "notify", "level": "success", "text": "Killed operation 4721." }),
            );
            assert_match(
                &shown.after[1],
                &json!({ "kind": "start", "feature": "monitor.read-operations",
                    "args": { "connection": local().saved.id } }),
            );
        }

        #[test]
        fn sends_the_opid_of_a_mongos_as_text() {
            let mut operation = row();
            operation["opid"] = json!("shard01:4721");
            let shown = plan_of(plan(
                &context_on("monitor.kill-operation", &cluster(), monitor_state()),
                &started_with(json!({ "connection": cluster().saved.id, "operation": operation })),
            ));
            let texts: Vec<&str> = shown.steps.iter().map(Step::text).collect();
            assert_eq!(texts, vec!["db.adminCommand({ killOp: 1, op: \"shard01:4721\" })"]);
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            let refused = plan(
                &context_on("monitor.kill-operation", &production(), monitor_state()),
                &started_with(json!({ "connection": production().saved.id, "operation": row() })),
            );
            assert_json(
                &refused.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.kill-operation/read-only",
                    "message": "The connection Production is read-only." }),
            );
        }
    }
}
