//! Writes lines in the Log (`runner.log`): each step with the identifier of the feature that planned it, each refusal
//! with its code (R4.3). The runner writes the prefix, not each feature. The Log is kept in memory only. Ported from
//! `src/runner/log.ts`.

use crate::ports::{Clock, StateHolder};
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{LogKind, NewLogLine, RunnerEvent};

/// What is written, by whom, on which connection.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LogEntry {
    /// The feature, or **MCP**, **Tasks**, **Playground**, **Console**.
    pub feature: String,
    /// The kind of line.
    pub kind: LogKind,
    /// The text, without the prefix.
    pub text: String,
    /// The connection's name.
    pub connection: Option<String>,
}

impl LogEntry {
    /// A line of a feature.
    #[must_use]
    pub fn new(feature: impl Into<String>, kind: LogKind, text: impl Into<String>) -> Self {
        Self { feature: feature.into(), kind, text: text.into(), connection: None }
    }

    /// The same line, on a connection.
    #[must_use]
    pub fn on(self, connection: Option<String>) -> Self {
        Self { connection, ..self }
    }
}

/// Adds lines to the Log, as `[<feature>] <text>`.
pub fn write_log(state: &dyn StateHolder, clock: &dyn Clock, entries: Vec<LogEntry>) {
    let time = clock.now();
    let lines = entries
        .into_iter()
        .map(|entry| NewLogLine {
            time,
            text: format!("[{}] {}", entry.feature, entry.text),
            source: entry.feature,
            kind: entry.kind,
            connection: entry.connection,
        })
        .collect();
    state.dispatch(AppEvent::Runner(RunnerEvent::Logged { lines }));
}
