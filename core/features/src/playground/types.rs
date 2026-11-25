//! Ported from `src/features/playground/types.ts`
//! What the cards of the playground area share: a playground as the core keeps it, a run in progress and the result of
//! the last one, and the reading of the playgrounds from the app's state.
//!
//! The playgrounds are the part of the app's state named `playgrounds` (`datardo_shared::state::playgrounds`), by tab,
//! which the core keeps (D51: one run at a time, across every playground tab). The types the TypeScript re-exports
//! from there are used from there.

use datardo_shared::feature::{Answers, Context};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::playgrounds::{PlaygroundRun, PlaygroundState, PlaygroundsState};
use datardo_shared::state::tabs::{Tab, TabShows};

/// The playgrounds in the app's state (the part named `playgrounds`).
#[must_use]
pub fn playgrounds_of(state: &AppState) -> &PlaygroundsState {
    &state.playgrounds
}

/// The playground of a tab, when the tab is one.
#[must_use]
pub fn playground_of<'a>(state: &'a AppState, tab: &TabId) -> Option<&'a PlaygroundState> {
    playgrounds_of(state).get(tab.as_str())
}

/// The run in progress, in whichever playground tab (D51: one at a time).
#[must_use]
pub fn run_in_progress(state: &AppState) -> Option<&PlaygroundRun> {
    playgrounds_of(state).iter().find_map(|(_, each)| each.run.as_ref())
}

/// A playground tab: its tab, with what it shows (`Tab & { shows: { kind: 'playground' } }`).
#[derive(Clone, Copy, Debug)]
pub struct PlaygroundTab<'a> {
    /// The tab.
    pub tab: &'a Tab,
    /// Its connection.
    pub connection: &'a ConnectionId,
    /// **Playground 1**, or the name of its file.
    pub title: &'a str,
    /// The full path of its file, once saved.
    pub file: Option<&'a str>,
}

impl PlaygroundTab<'_> {
    /// The tab's identifier.
    #[must_use]
    pub fn id(&self) -> &TabId {
        &self.tab.id
    }
}

/// The tab as a playground tab, when it shows a playground.
#[must_use]
pub fn as_playground_tab(tab: &Tab) -> Option<PlaygroundTab<'_>> {
    match &tab.shows {
        TabShows::Playground { connection, title, file } => {
            Some(PlaygroundTab { tab, connection, title, file: file.as_deref() })
        }
        _ => None,
    }
}

/// The playground tab with this identifier, when it is open.
#[must_use]
pub fn playground_tab<'a>(state: &'a AppState, tab: Option<&TabId>) -> Option<PlaygroundTab<'a>> {
    let tab = tab?;
    state.tabs.tabs.iter().find(|each| &each.id == tab).and_then(as_playground_tab)
}

/// The active tab, when it is a playground tab.
#[must_use]
pub fn active_playground(state: &AppState) -> Option<PlaygroundTab<'_>> {
    playground_tab(state, state.tabs.active.as_ref())
}

/// Whether a playground has unsaved changes: its text differs from its file, or from the text it opened with.
#[must_use]
pub fn has_unsaved_changes(playground: &PlaygroundState) -> bool {
    playground.text != playground.saved_text
}

/// The arguments an Operation was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonObject {
    json_object(answers.get("args")).cloned().unwrap_or_default()
}

/// A value as an object of fields, when it is one.
#[must_use]
pub fn json_object(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// A text argument, when it is one.
#[must_use]
pub fn text_argument<'a>(args: &'a JsonObject, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Json::as_str)
}

/// The playground tab a feature was started for: the tab named by its arguments, else the active one.
#[must_use]
pub fn started_tab<'a>(context: &'a Context, args: &JsonObject) -> Option<PlaygroundTab<'a>> {
    match text_argument(args, "tab") {
        None => active_playground(&context.state),
        Some(named) => playground_tab(&context.state, Some(&TabId::from(named))),
    }
}

/// The button of a playground: `Local › shop`, followed by `(read-only)` on a read-only connection.
#[must_use]
pub fn target_label(connection: &str, database: &str, read_only: bool) -> String {
    format!("{connection} › {database}{}", if read_only { " (read-only)" } else { "" })
}
