//! Ported from `src/features/console/stop.ts`
//! Feature: console.stop
//!
//! Ends the wait for a command that takes too long. A command that was sent cannot be taken back, so the one way to
//! stop waiting is to close the console's connection and open it again (`console.connect`): a blocking command is
//! dropped by the server with its connection and pops nothing; a script or a `KEYS` goes on until it ends. The
//! database is selected again, and an open transaction is discarded.

use super::connect::connect_steps;
use super::output::duration_text;
use super::text;
use super::types::{console_connection, console_of};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::consoles::ConsoleStatus;
use serde_json::json;

/// The note under a stopped command: *Stopped after 12.4 s. …*
#[must_use]
pub fn stopped_note(waited_ms: f64) -> String {
    text::stop::stopped(&duration_text(waited_ms))
}

/// Feature: console.stop — close the console's connection, then the steps of `console.connect`; nothing when idle.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = console_connection(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let console = id.as_ref().and_then(|id| console_of(&context.state, id));
    let mut steps = vec![];
    if let (Some(connection), Some(console)) = (connection, console)
        && console.status == ConsoleStatus::Running
    {
        steps.push(Step::App(AppStep {
            text: text::stop::close(&connection.saved.name),
            on_failure: None,
            group: None,
            action: "console.close".to_owned(),
            args: json!({ "connection": connection.saved.id }),
        }));
        steps.extend(connect_steps(connection, console.session.database));
    }
    Ok(run(Plan {
        title: text::stop::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::stop::NOTHING_TO_PUT_BACK.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: console.stop.
pub const STOP: OperationFeature = OperationFeature { id: "console.stop", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, console_context, console_on, console_state, plan_of};
    use crate::console::types::{ConsoleSession, ConsoleState};

    mod console_stop {
        use super::*;

        #[test]
        fn closes_the_console_s_connection_and_opens_it_again_on_the_same_database() {
            let running = ConsoleState {
                status: ConsoleStatus::Running,
                running: Some("BLPOP".into()),
                session: ConsoleSession { database: 2, ..console_on(&cache_local()).session },
                ..console_on(&cache_local())
            };
            let context = console_context("console.stop", console_state(vec![running], "7.2.4"), &cache_local());
            let stopped = plan_of(plan(&context, &Answers::new()));
            assert_eq!(
                stopped.steps.iter().map(Step::text).collect::<Vec<_>>(),
                [
                    "close the console's connection to Cache local",
                    "open a connection to cache:6379 for the console",
                    "HELLO 3 SETNAME datardo-console",
                    "SELECT 2",
                ]
            );
            assert_eq!(
                stopped_note(12_400.0),
                "Stopped after 12.4 s. The console's connection was closed and opened again; the server may still finish the command."
            );
        }

        #[test]
        fn does_nothing_with_no_command_running() {
            let context = console_context(
                "console.stop",
                console_state(vec![console_on(&cache_local())], "7.2.4"),
                &cache_local(),
            );
            assert!(plan_of(plan(&context, &Answers::new())).steps.is_empty());
        }
    }
}
