//! The part of the app's state about the playgrounds (playground.md): for each playground tab, its text, the text of
//! its file as last saved, its default database, the run in progress and the result of the last run. The main process
//! keeps it; one run at a time, across every playground tab (D51). The results are not kept when the tab closes or
//! Datardo restarts. A tab closed while its playground runs keeps its playground until the run ends, so that no other
//! playground runs before (`playground.stop`). Ported from `src/shared/state/playgrounds.ts`.

use super::record::Record;
use crate::ids::{ConnectionId, TabId};
use crate::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// What a run runs: the whole script, the selected text, or one statement.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum RunPart {
    All,
    Selection,
    Statement,
}

/// A range of the text, as offsets: a selection of the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TextRange {
    /// Where it starts.
    pub from: u64,
    /// Where it ends.
    pub to: u64,
}

/// A run in progress (glossary, "run"; `PlaygroundRun`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaygroundRun {
    /// The tab of the playground.
    pub tab: TabId,
    /// `Playground 1`, `Playground 1 (lines 3–5)`.
    pub title: String,
    /// The connection.
    pub connection: ConnectionId,
    /// The connection's name.
    pub connection_name: String,
    /// The database.
    pub database: String,
    /// When it started, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub started_at: f64,
    /// The line of the script on which the text run starts, from 1.
    pub first_line: u64,
    /// While the run waits at a drop for the user's answer (`playground.writes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for_drop: Option<bool>,
}

/// An error of a run: its message, and its line in the script when it is known.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RunError {
    /// Its message.
    pub message: String,
    /// Its line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

/// The value of the last expression of a run, as the process sends it: documents (of a cursor, or an array whose
/// every element is a document) as canonical Extended JSON; any other value as canonical Extended JSON, or as the
/// text JavaScript gives it when it cannot be BSON (a function, a cycle, the connection); or nothing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RunValue {
    /// Documents.
    Documents {
        /// The documents.
        documents: Vec<Json>,
        /// Whether there are more.
        more: bool,
    },
    /// A value.
    Value {
        /// The value.
        value: Json,
    },
    /// A text.
    Text {
        /// The text.
        text: String,
    },
    /// Nothing.
    None,
}

/// What a run left: shown under the editor until the next run (`playground.results`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    /// The title of the run.
    pub title: String,
    /// The connection's name.
    pub connection_name: String,
    /// The database current when the script ended.
    pub database: String,
    /// How long it took.
    #[serde(serialize_with = "serialize_js_number")]
    pub duration_ms: f64,
    /// The value of the last expression.
    pub value: RunValue,
    /// The lines the script printed, in order, and the notes of `playground.sessions`.
    pub output: Vec<String>,
    /// Its error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RunError>,
    /// The run was stopped (`playground.stop`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<bool>,
}

/// How the documents of a result are shown; the choice is kept for the next runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ResultLayout {
    Table,
    Json,
}

/// A playground as the main process keeps it, by its tab.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaygroundState {
    /// Its tab.
    pub tab: TabId,
    /// The database it runs on until its script calls `use("…")` (glossary, "default database").
    pub default_database: String,
    /// The text of the editor.
    pub text: String,
    /// The text of its file as last saved, or for one never saved the text it opened with.
    pub saved_text: String,
    /// The selection and the caret the editor last reported, for **Run selection** and **Run statement** from Go to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<TextRange>,
    /// The run in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<PlaygroundRun>,
    /// The result of the last run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<RunResult>,
    /// The line marked after a run that failed with a line, until the text changes or another run starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_line: Option<u64>,
    /// How the documents of a result are shown.
    pub layout: ResultLayout,
    /// Its tab was closed while it ran: it goes when the run ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
}

/// The playgrounds, by tab.
pub type PlaygroundsState = Record<PlaygroundState>;

/// No playground open.
#[must_use]
pub fn initial_playgrounds_state() -> PlaygroundsState {
    Record::new()
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum PlaygroundsEvent {
    /// A playground was opened.
    Opened {
        /// The playground.
        playground: Box<PlaygroundState>,
    },
    /// Its text was edited.
    Edited {
        /// Its tab.
        tab: TabId,
        /// The text.
        text: String,
        /// The selection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<TextRange>,
    },
    /// Its default database was set.
    TargetSet {
        /// Its tab.
        tab: TabId,
        /// The database.
        database: String,
    },
    /// It was saved.
    Saved {
        /// Its tab.
        tab: TabId,
        /// The text saved.
        text: String,
    },
    /// A run started.
    RunStarted {
        /// The run.
        run: PlaygroundRun,
    },
    /// A run waits, or no longer waits, at a drop.
    RunWaiting {
        /// Its tab.
        tab: TabId,
        /// Whether it waits.
        waiting: bool,
    },
    /// A run ended.
    RunEnded {
        /// Its tab.
        tab: TabId,
        /// What it left.
        result: RunResult,
    },
    /// The layout of the results was chosen, for every playground.
    LayoutChosen {
        /// The tab it was chosen in.
        tab: TabId,
        /// The layout.
        layout: ResultLayout,
    },
    /// Its tab was closed.
    Closed {
        /// Its tab.
        tab: TabId,
    },
}

/// A run that ended: its result, the line it failed on, and a tab closed while it ran goes.
fn ended(playground: PlaygroundState, result: &RunResult) -> Option<PlaygroundState> {
    if playground.closed == Some(true) {
        return None;
    }
    let line = if result.stopped == Some(true) { None } else { result.error.as_ref().and_then(|error| error.line) };
    Some(PlaygroundState { run: None, result: Some(result.clone()), failed_line: line, ..playground })
}

fn edited(playground: PlaygroundState, text: &str, selection: Option<TextRange>) -> PlaygroundState {
    let failed_line = if text == playground.text { playground.failed_line } else { None };
    PlaygroundState { text: text.to_owned(), failed_line, selection, ..playground }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_playgrounds(mut state: PlaygroundsState, event: &PlaygroundsEvent) -> PlaygroundsState {
    match event {
        PlaygroundsEvent::Opened { playground } => state.insert(playground.tab.as_str(), (**playground).clone()),
        PlaygroundsEvent::Edited { tab, text, selection } => {
            state.change(tab.as_str(), |playground| Some(edited(playground, text, *selection)));
        }
        PlaygroundsEvent::TargetSet { tab, database } => {
            state.change(tab.as_str(), |playground| {
                Some(PlaygroundState { default_database: database.clone(), ..playground })
            });
        }
        PlaygroundsEvent::Saved { tab, text } => {
            state.change(tab.as_str(), |playground| Some(PlaygroundState { saved_text: text.clone(), ..playground }));
        }
        PlaygroundsEvent::RunStarted { run } => {
            state.change(run.tab.as_str(), |playground| {
                Some(PlaygroundState { failed_line: None, run: Some(run.clone()), ..playground })
            });
        }
        PlaygroundsEvent::RunWaiting { tab, waiting } => {
            state.change(tab.as_str(), |playground| {
                let run = playground.run.map(|run| PlaygroundRun { waiting_for_drop: Some(*waiting), ..run });
                Some(PlaygroundState { run, ..playground })
            });
        }
        PlaygroundsEvent::RunEnded { tab, result } => {
            state.change(tab.as_str(), |playground| ended(playground, result));
        }
        PlaygroundsEvent::LayoutChosen { layout, .. } => {
            for playground in state.values_mut() {
                playground.layout = *layout;
            }
        }
        PlaygroundsEvent::Closed { tab } => {
            state.change(tab.as_str(), |playground| {
                if playground.run.is_some() { Some(PlaygroundState { closed: Some(true), ..playground }) } else { None }
            });
        }
    }
    state
}
