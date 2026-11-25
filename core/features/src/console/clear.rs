//! Ported from `src/features/console/clear.ts`
//! Feature: console.clear
//!
//! Empties the output of the console of a connection. The history of commands, the database and an open transaction
//! stay; a command still running stays in the output, with its reply when it arrives. Nothing is sent to the server.

use super::text;
use super::types::console_connection;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

pub use datardo_shared::state::consoles::cleared_entries;

/// Feature: console.clear — the app step `clear the output of the console of Cache local`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let connection =
        console_connection(context).and_then(|id| saved_connection(&context.state.connections, &id).cloned());
    let steps = connection
        .map(|connection| {
            vec![Step::App(AppStep {
                text: text::clear::step(&connection.saved.name),
                on_failure: None,
                group: None,
                action: "console.clear".to_owned(),
                args: json!({ "connection": connection.saved.id }),
            })]
        })
        .unwrap_or_default();
    Ok(run(Plan {
        title: text::clear::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::clear::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: console.clear.
pub const CLEAR: OperationFeature = OperationFeature { id: "console.clear", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::session::prompt_of;
    use crate::console::testing::{bulk, cache_local, console_context, console_on, console_state, plan_of, words};
    use crate::console::types::{ConsoleSession, OutputEntry, Protocol, Transaction};
    use datardo_shared::json::to_json;

    fn entry(id: u64, line: &str) -> OutputEntry {
        OutputEntry {
            id,
            prompt: "db0>".into(),
            line: line.into(),
            sent_at: 0.0,
            took_ms: Some(1.0),
            reply: None,
            protocol: Protocol::Resp3,
            refusal: None,
            failure: None,
            notes: vec![],
        }
    }

    mod console_clear {
        use super::*;

        #[test]
        fn empties_the_output_with_one_app_step_and_sends_nothing_to_the_server() {
            let context = console_context(
                "console.clear",
                console_state(vec![console_on(&cache_local())], "7.2.4"),
                &cache_local(),
            );
            let cleared = plan_of(plan(&context, &Answers::new()));
            assert_eq!(
                to_json(&cleared.steps),
                json!([{
                    "kind": "app",
                    "text": "clear the output of the console of Cache local",
                    "action": "console.clear",
                    "args": { "connection": "c-cache" },
                }])
            );
            assert_eq!(to_json(&cleared.danger), json!({ "kind": "none" }));
        }

        #[test]
        fn keeps_the_history_the_transaction_and_the_command_still_running() {
            let queued = ConsoleSession {
                transaction: Some(Transaction {
                    queued: vec![words(&["SET", "a", "1"]), words(&["INCR", "a"])],
                    rejected: false,
                }),
                ..console_on(&cache_local()).session
            };
            assert_eq!(prompt_of(&queued), "db0 (MULTI, 2 queued)>");
            let running = OutputEntry { took_ms: None, ..entry(3, "BLPOP queue 30") };
            let done = OutputEntry { reply: Some(bulk("x")), ..entry(1, "GET a") };
            assert_eq!(cleared_entries(vec![done, running.clone()]), vec![running]);
        }
    }
}
