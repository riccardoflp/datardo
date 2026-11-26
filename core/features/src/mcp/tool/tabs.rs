//! Ported from `src/features/mcp/tool/tabs.ts`
//! What the tools that open tabs give the main process (`mcp.tab-tools`): the intent of `tab.open`, with what the tab
//! shows, its section and what it is filled with (the query bar's texts, the pipeline's stages, the pattern of the keys),
//! and the sentence the AI gets once it opened.

use super::mongo::record_of;
use super::program::{ToolResult, ToolSession};
use crate::aggregate::types::{PipelineEditor, Stage, editor_json};
use crate::mcp::types::MCP_ACTIONS;
use crate::query::restore::{kept_text, restored_query};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::tabs::{TabMemory, TabShows};
use serde_json::json;

/// What a tab is opened with.
#[derive(Clone, PartialEq, Debug)]
pub struct TabOpening {
    /// What it shows.
    pub shows: TabShows,
    /// Its section.
    pub section: Option<String>,
    /// What it is filled with.
    pub memory: Option<TabMemory>,
    /// What the page itself does once open, for the pages that start from what they are given (a search).
    pub start: Option<Json>,
}

impl TabOpening {
    /// A tab that shows this, with nothing else.
    #[must_use]
    pub fn of(shows: TabShows) -> Self {
        Self { shows, section: None, memory: None, start: None }
    }
}

/// The memory of a collection tab whose query bar holds the texts given, run at once as a restored tab's is.
#[must_use]
pub fn query_memory(filter: &str, sort: &str, projection: &str) -> TabMemory {
    let kept = restored_query(Some(
        &json!({ "mode": "find", "texts": { "filter": filter, "sort": sort, "project": projection } }),
    ));
    TabMemory { query: Some(kept_text(&kept)), ..TabMemory::default() }
}

/// The memory of a collection tab in Aggregate mode with these stages.
#[must_use]
pub fn pipeline_memory(stages: &[Stage]) -> TabMemory {
    let kept = restored_query(Some(&json!({ "mode": "aggregate" })));
    let editor = PipelineEditor { stages: stages.to_vec(), text: None, error: None, shown: None };
    TabMemory {
        query: Some(kept_text(&kept)),
        pipeline: Some(json_text(&editor_json(&editor))),
        ..TabMemory::default()
    }
}

/// A collection tab.
#[must_use]
pub fn collection_shows(connection: &ConnectionId, database: &str, collection: &str, view: bool) -> TabShows {
    TabShows::Collection {
        connection: connection.clone(),
        database: database.to_owned(),
        collection: collection.to_owned(),
        view: view.then_some(true),
    }
}

/// The sentence that ends an answer when Datardo's window is hidden in the tray.
pub const HIDDEN_IN_TRAY: &str = "Datardo's window is hidden in the tray: the user sees the tab when they open it.";

/// The intent of `tab.open` the main process starts for an opening.
#[must_use]
pub fn open_intent(opening: &TabOpening) -> Json {
    let mut args = JsonObject::new();
    args.insert("shows".to_owned(), to_json(&opening.shows));
    args.insert("background".to_owned(), Json::Bool(false));
    if let Some(section) = &opening.section {
        args.insert("section".to_owned(), Json::String(section.clone()));
    }
    if let Some(memory) = &opening.memory {
        args.insert("memory".to_owned(), to_json(memory));
    }
    if let Some(start) = &opening.start {
        args.insert("start".to_owned(), start.clone());
    }
    json!({ "feature": "tab.open", "target": { "kind": "app" }, "args": Json::Object(args) })
}

/// Opens the tab through the main process, and the sentence the AI gets, with the tray's when the window is hidden.
///
/// # Errors
/// [`super::program::Stop::Waiting`] until the main process replied.
pub fn open_tab(session: &mut ToolSession<'_>, opening: &TabOpening, sentence: &str) -> ToolResult<String> {
    let reply = session.app(MCP_ACTIONS.open_tab, json!({ "intent": open_intent(opening) }))?;
    let hidden = record_of(reply.as_ref()).get("hidden") == Some(&Json::Bool(true));
    Ok(if hidden { format!("{sentence} {HIDDEN_IN_TRAY}") } else { sentence.to_owned() })
}
