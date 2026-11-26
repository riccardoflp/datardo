//! Ported from `src/main/aggregate.ts`
//!
//! What the aggregate area does in the core: a collection tab keeps its pipeline (`TabMemory.pipeline`), its stages,
//! the disabled ones and the stage shown, which `tab.restore` brings back at the next start (`aggregate.show`). The
//! pipeline is set by the app step of the editor's Operations (`aggregate.set-pipeline`), and kept as it was run once
//! `aggregate.run` read a page (`keepTabPipeline`), with the mode `query.restore` writes.

use crate::services::Services;
use datardo_features::aggregate::types::{kept_pipeline, read_editor};
use datardo_features::query::restore::{kept_text, restored_query};
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{Tab, TabMemory, TabShows, TabsEvent};

fn field<'a>(args: &'a Json, name: &str) -> Option<&'a Json> {
    crate::actions::fields(args).get(name)
}

/// The collection tab named by `args.tab`, or the open tab of the collection `args` names.
#[must_use]
pub fn tab_of(tabs: &[Tab], args: &Json) -> Option<Tab> {
    let is_collection = |tab: &Tab| matches!(tab.shows, TabShows::Collection { .. });
    if let Some(named) = field(args, "tab").and_then(Json::as_str) {
        return tabs.iter().find(|each| each.id == named && is_collection(each)).cloned();
    }
    let text = |name: &str| field(args, name).and_then(Json::as_str);
    tabs.iter()
        .find(|each| {
            matches!(&each.shows, TabShows::Collection { connection, database, collection, .. }
                if Some(connection.as_str()) == text("connection")
                    && Some(database.as_str()) == text("database")
                    && Some(collection.as_str()) == text("collection"))
        })
        .cloned()
}

/// Keeps the pipeline of a tab, and the query with its mode when given, unless it keeps them already.
fn keep(services: &Services, tab: &Tab, pipeline: String, query: Option<String>) {
    let memory = tab.memory.clone().unwrap_or_default();
    if memory.pipeline.as_ref() == Some(&pipeline) && (query.is_none() || memory.query == query) {
        return;
    }
    let query = query.or_else(|| memory.query.clone());
    let memory = TabMemory { pipeline: Some(pipeline), query, ..memory };
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: tab.id.clone(),
        section: None,
        memory: Some(memory),
        unsaved: None,
        draft: None,
    }));
}

/// Keeps the pipeline of a collection tab, and its mode, after `aggregate.run` read a page of its output.
pub fn keep_tab_pipeline(services: &Services, intent: &Intent, result: &IntentResult) {
    if intent.feature.as_str() != "aggregate.run" || !matches!(result, IntentResult::Read { .. }) {
        return;
    }
    let args = intent.args.clone().unwrap_or(Json::Null);
    let editor = read_editor(field(&args, "pipeline"));
    let tab = tab_of(&services.state.get().tabs.tabs, &args);
    let (Some(editor), Some(tab)) = (editor, tab) else { return };
    let query = match field(&args, "keep") {
        Some(Json::String(kept)) => Some(kept_text(&restored_query(Some(&Json::String(kept.clone()))))),
        _ => None,
    };
    keep(services, &tab, kept_pipeline(&editor), query);
}

/// `aggregate.set-pipeline`: the app step of the editor's Operations, which sets the pipeline of a tab.
///
/// # Errors
/// *The step needs the pipeline to set.*
pub fn set_pipeline(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let editor = read_editor(field(args, "pipeline"));
    let tab = tab_of(&services.state.get().tabs.tabs, args);
    let Some(editor) = editor else { return Err(Thrown::message("The step needs the pipeline to set.")) };
    // A tab closed meanwhile has no pipeline left to set: the step did what it could and says nothing more.
    if let Some(tab) = tab {
        // Told to the window even when the pipeline is the same: it waits for this change before it reads it back.
        let memory = TabMemory { pipeline: Some(kept_pipeline(&editor)), ..tab.memory.clone().unwrap_or_default() };
        services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
            tab: tab.id.clone(),
            section: None,
            memory: Some(memory),
            unsaved: None,
            draft: None,
        }));
    }
    Ok(Json::Null)
}
