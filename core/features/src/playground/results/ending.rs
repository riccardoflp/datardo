//! Ported from `src/features/playground/results/ending.ts`
//! The result of a run once it has ended (`playground.run`, `playground.results`): from the last message of its
//! process, or from the process ending before the script did, with the lines it printed and the notes of the sessions
//! closed for it (`playground.sessions`). And the lines the Log writes under the source **Playground**.

use crate::playground::text::{results as text_results, run as text_run};
use datardo_shared::state::playgrounds::{PlaygroundRun, RunError, RunResult, RunValue};
use serde::{Deserialize, Serialize};

/// How a run ended: the process's last message (`done`, `failed`), or the process gone before it (killed, out of
/// memory).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RunEnd {
    /// The script ended with a value.
    Done {
        /// The value of its last expression.
        value: RunValue,
        /// The script's current database at its end.
        database: String,
    },
    /// The script ended with an error.
    Failed {
        /// The error.
        error: RunError,
        /// The script's current database at its end.
        database: String,
    },
    /// The process is gone.
    ProcessEnded,
}

/// What a run has gathered when it ends.
#[derive(Clone, PartialEq, Debug)]
pub struct RunEnding<'a> {
    /// The run.
    pub run: &'a PlaygroundRun,
    /// When it ended, in milliseconds since 1970.
    pub ended_at: f64,
    /// The lines it printed.
    pub output: &'a [String],
    /// The notes of the sessions and transactions closed at the end (`playground.sessions`).
    pub notes: &'a [String],
    /// How it ended.
    pub end: &'a RunEnd,
}

fn error_of(end: &RunEnd) -> Option<RunError> {
    match end {
        RunEnd::Done { .. } => None,
        RunEnd::Failed { error, .. } => Some(error.clone()),
        RunEnd::ProcessEnded => Some(RunError { message: text_results::OUT_OF_MEMORY.to_owned(), line: None }),
    }
}

/// The result of a run that ended. The database is the one current when the script ended.
#[must_use]
pub fn ended_result(ending: &RunEnding<'_>) -> RunResult {
    let RunEnding { run, end, .. } = ending;
    let database = match end {
        RunEnd::ProcessEnded => run.database.clone(),
        RunEnd::Done { database, .. } | RunEnd::Failed { database, .. } => database.clone(),
    };
    let value = match end {
        RunEnd::Done { value, .. } => value.clone(),
        _ => RunValue::None,
    };
    RunResult {
        title: run.title.clone(),
        connection_name: run.connection_name.clone(),
        database,
        duration_ms: (ending.ended_at - run.started_at).max(0.0),
        value,
        output: ending.output.iter().chain(ending.notes).cloned().collect(),
        error: error_of(end),
        stopped: None,
    }
}

/// The first line of a run in the Log: `▶ Playground 1 on Local › shop`.
#[must_use]
pub fn start_line(title: &str, connection_name: &str, database: &str) -> String {
    text_run::log_start(title, connection_name, database)
}

/// The last line of a run that failed, in the Log: `✖ <message> (line <n>)`; none for a run that did not fail.
#[must_use]
pub fn failed_line(result: &RunResult) -> Option<String> {
    result.error.as_ref().map(|error| text_run::log_failed(&error.message, error.line))
}

/// The line of an error thrown while the script ran, in the script: the line of the rewritten text the error reports
/// (which is the line of the text run), moved to where that text starts in the script.
#[must_use]
pub fn script_line(line_in_text: Option<u64>, first_line: u64) -> Option<u64> {
    line_in_text.map(|line| (first_line + line).saturating_sub(1))
}

/// The message of an error thrown by the script: its name first when it is not a plain `Error`, *TypeError: u is
/// null*, unless the message already starts with it.
#[must_use]
pub fn error_message(name: &str, message: &str) -> String {
    if !name.is_empty() && name != "Error" && !message.starts_with(name) {
        format!("{name}: {message}")
    } else {
        message.to_owned()
    }
}

#[cfg(test)]
mod tests {
    mod playground_results {
        use super::super::*;
        use datardo_shared::ids::{ConnectionId, TabId};
        use serde_json::json;

        fn run() -> PlaygroundRun {
            PlaygroundRun {
                tab: TabId::from("t1"),
                title: "Playground 1".into(),
                connection: ConnectionId::from("c-local"),
                connection_name: "Local".into(),
                database: "shop".into(),
                started_at: 1000.0,
                first_line: 1,
                waiting_for_drop: None,
            }
        }

        #[test]
        fn starts_an_error_with_its_name_unless_it_is_a_plain_error() {
            assert_eq!(error_message("TypeError", "u is null"), "TypeError: u is null");
            assert_eq!(error_message("Error", "boom"), "boom");
            assert_eq!(error_message("SyntaxError", "SyntaxError: Unexpected token"), "SyntaxError: Unexpected token");
        }

        #[test]
        fn ends_a_run_with_the_database_current_at_the_end_and_the_notes_after_the_output() {
            let run = run();
            let end = RunEnd::Done { value: RunValue::Value { value: json!(3) }, database: "archive".into() };
            let ended = ended_result(&RunEnding {
                run: &run,
                ended_at: 1038.0,
                output: &["a".to_owned()],
                notes: &["Note: a session left open was ended.".to_owned()],
                end: &end,
            });
            assert_eq!(
                serde_json::to_value(ended).ok(),
                Some(json!({
                    "title": "Playground 1",
                    "connectionName": "Local",
                    "database": "archive",
                    "durationMs": 38,
                    "value": { "kind": "value", "value": 3 },
                    "output": ["a", "Note: a session left open was ended."],
                }))
            );
        }

        #[test]
        fn says_the_process_ended_before_the_script_when_it_is_gone() {
            let run = run();
            let ended = ended_result(&RunEnding {
                run: &run,
                ended_at: 2000.0,
                output: &[],
                notes: &[],
                end: &RunEnd::ProcessEnded,
            });
            assert_eq!(
                ended.error.map(|error| error.message).as_deref(),
                Some("The playground's process ended before the script did: it may have run out of memory.")
            );
        }

        #[test]
        fn moves_the_line_of_an_error_to_the_line_of_the_script() {
            assert_eq!(script_line(Some(2), 3), Some(4));
            assert_eq!(script_line(None, 3), None);
            let failed = RunResult {
                title: "Playground 1".into(),
                connection_name: "Local".into(),
                database: "shop".into(),
                duration_ms: 0.0,
                value: RunValue::None,
                output: Vec::new(),
                error: Some(RunError { message: "boom".into(), line: Some(4) }),
                stopped: None,
            };
            assert_eq!(failed_line(&failed).as_deref(), Some("✖ boom (line 4)"));
            assert_eq!(start_line("Playground 1", "Local", "shop"), "▶ Playground 1 on Local › shop");
        }
    }
}
