//! Ported from `src/main/query.ts`
//!
//! What the query area does in the core: a collection tab keeps its query as it was last run (`query.restore`), in
//! `TabMemory.query`, which the session saves (`tab.restore`). The window starts `query.run` with the tab and what it
//! keeps (`args.tab`, `args.keep`, the text `kept_text` writes); once the read gave documents, the tab keeps it.

use crate::services::Services;
use datardo_features::query::restore::{kept_text, restored_query};
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{TabMemory, TabShows, TabsEvent};

/// A field of an intent's arguments, when they are an object.
pub(crate) fn argument<'a>(intent: &'a Intent, name: &str) -> Option<&'a Json> {
    intent.args.as_ref().and_then(Json::as_object).and_then(|args| args.get(name))
}

/// Keeps the query of a collection tab after `query.run` read its documents.
pub fn keep_tab_query(services: &Services, intent: &Intent, result: &IntentResult) {
    if intent.feature.as_str() != "query.run" || !matches!(result, IntentResult::Read { .. }) {
        return;
    }
    let (Some(tab), Some(Json::String(keep))) = (argument(intent, "tab"), argument(intent, "keep")) else { return };
    let state = services.state.get();
    let Some(open) = state.tabs.tabs.iter().find(|each| Some(each.id.as_str()) == tab.as_str()) else { return };
    if !matches!(open.shows, TabShows::Collection { .. }) {
        return;
    }
    let query = kept_text(&restored_query(Some(&Json::String(keep.clone()))));
    if open.memory.as_ref().and_then(|memory| memory.query.as_ref()) == Some(&query) {
        return;
    }
    let memory = TabMemory { query: Some(query), ..open.memory.clone().unwrap_or_default() };
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: open.id.clone(),
        section: None,
        memory: Some(memory),
        unsaved: None,
        draft: None,
    }));
}
