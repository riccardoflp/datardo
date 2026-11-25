//! Ported from `src/features/playground/stop.ts`
//! Feature: playground.stop — ends the run of a playground at once, whatever its script is doing: the core ends the
//! process of the run without waiting for the script, then aborts the transactions the run left open, ends its sessions
//! (`playground.sessions`) and closes its cursors. No operation is killed on the server. While the run waits for the
//! answer to a drop, the confirmation closes and the drop is not sent. Ported from Mongoster's
//! `src/playground/playground.ts` (`Playgrounds.run`, the cancellation) and `src/playground/shell.ts`
//! (`Shell.closeSessions`); ending the process is new in Datardo.

use super::plans::common::{app_plan, app_step};
use super::text::{results as text_results, stop as text_stop};
use super::types::run_in_progress;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::state::playgrounds::{RunError, RunResult, RunValue};
use serde_json::json;

/// Feature: playground.stop — `stop the run of <title>`, an app step, for the run in progress, from whichever tab (one
/// runs at a time, D51); nothing when no playground is running.
///
/// # Errors
/// Never: the plan is always made.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let steps = run_in_progress(&context.state)
        .map(|running| {
            app_step(
                text_stop::step(&running.title),
                "playground.stop",
                json!({ "tab": running.tab, "title": running.title }),
            )
        })
        .into_iter()
        .collect();
    Ok(app_plan(text_stop::TITLE, steps, text_stop::CANNOT_UNDO, Vec::new()))
}

/// playground.stop.
pub const STOP: OperationFeature = OperationFeature { id: "playground.stop", plan };

/// What a run that was stopped has gathered: a [`RunResult`] without its error, value and stop.
#[derive(Clone, PartialEq, Debug)]
pub struct StoppedRun {
    /// The title of the run.
    pub title: String,
    /// The connection's name.
    pub connection_name: String,
    /// The database.
    pub database: String,
    /// How long it ran.
    pub duration_ms: f64,
    /// The lines it printed.
    pub output: Vec<String>,
}

/// The result of a run that was stopped: the output up to the stop and the notes of what was aborted, with the error
/// *Cancelled. Operations already sent may still complete on the server.*
#[must_use]
pub fn stopped_result(result: StoppedRun, notes: &[String]) -> RunResult {
    let mut output = result.output;
    output.extend(notes.iter().cloned());
    RunResult {
        title: result.title,
        connection_name: result.connection_name,
        database: result.database,
        duration_ms: result.duration_ms,
        value: RunValue::None,
        output,
        error: Some(RunError { message: text_results::CANCELLED.to_owned(), line: None }),
        stopped: Some(true),
    }
}

#[cfg(test)]
mod tests {
    mod playground_stop {
        use super::super::*;
        use crate::playground::testing::{
            Setup, answers, args_of, context_of, first_tab, local, plan_of, playground_of, playground_tab_of, state_of,
            with_playground,
        };
        use datardo_shared::feature::{Danger, Step, refuse};
        use datardo_shared::ids::{ConnectionId, TabId};
        use datardo_shared::state::Record;
        use datardo_shared::state::playgrounds::PlaygroundRun;

        fn run() -> PlaygroundRun {
            PlaygroundRun {
                tab: first_tab(),
                title: "Playground 1".into(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".into(),
                database: "shop".into(),
                started_at: 0.0,
                first_line: 1,
                waiting_for_drop: None,
            }
        }

        #[test]
        fn stops_the_run_in_progress_from_any_tab() {
            let mut playgrounds = Record::new();
            let mut first = playground_of("sleep(600000)");
            first.run = Some(run());
            playgrounds.insert("t1", first);
            let mut second = playground_of("");
            second.tab = TabId::from("t2");
            playgrounds.insert("t2", second);
            let state = state_of(Setup {
                tabs: vec![
                    playground_tab_of("t1", "Playground 1", &local()),
                    playground_tab_of("t2", "Playground 2", &local()),
                ],
                active: Some(TabId::from("t2")),
                playgrounds,
                ..Setup::default()
            });
            let found = plan_of(
                plan(&context_of("playground.stop", state), &answers(json!({})))
                    .unwrap_or_else(|failure| refuse("failure", failure.message)),
            );
            assert_eq!(found.steps.first().map(Step::text), Some("stop the run of Playground 1"));
            assert_eq!(args_of(&found, "playground.stop"), json!({ "tab": "t1", "title": "Playground 1" }));
            assert_eq!(found.danger, Danger::None);
        }

        #[test]
        fn does_nothing_when_no_playground_is_running() {
            let found = plan(&context_of("playground.stop", with_playground("a")), &answers(json!({})));
            assert_eq!(found.map(|outcome| plan_of(outcome).steps.len()).ok(), Some(0));
        }

        #[test]
        fn ends_with_the_output_the_notes_and_cancelled() {
            let note = "Note: The transaction still open was aborted because the run was cancelled: nothing of it was committed (session.commitTransaction() commits).";
            let stopped = stopped_result(
                StoppedRun {
                    title: "Playground 1".into(),
                    connection_name: "Local".into(),
                    database: "shop".into(),
                    duration_ms: 900.0,
                    output: vec!["a".into()],
                },
                &[note.to_owned()],
            );
            assert_eq!(
                serde_json::to_value(stopped).ok(),
                Some(json!({
                    "title": "Playground 1",
                    "connectionName": "Local",
                    "database": "shop",
                    "durationMs": 900,
                    "value": { "kind": "none" },
                    "output": ["a", note],
                    "error": { "message": "Cancelled. Operations already sent may still complete on the server." },
                    "stopped": true,
                }))
            );
        }
    }
}
