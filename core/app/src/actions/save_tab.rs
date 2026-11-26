//! Ported from `src/main/actions/save-tab.ts`
//!
//! `tab.save`, the step of a close that saves the tab first (`tab.close`): a playground through `playground.save`, a
//! document through `document.save`, or `document.insert-from-tab` for a new one. One action for every kind of tab,
//! since an action has one area. The save of a document tab (`saveDocumentTab` of `src/main/actions/tab.ts`) is here
//! too; that of a playground waits for the feature `playground.save`.

use super::action;
use super::tab::tab_of;
use crate::services::Services;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{TabShows, TabsEvent};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

/// Saves a document tab: `document.save`, or `document.insert-from-tab` for a new document. A refusal or a failure
/// stops the plan of the close, and the tab stays open with its changes.
async fn save_document_tab(services: &Services, args: &Json) -> Result<(), Thrown> {
    let tab = tab_of(services, args)?;
    let TabShows::Document { connection, database, collection, new_document, .. } = &tab.shows else {
        return Err(Thrown::message("Datardo cannot save this tab."));
    };
    let feature = if new_document.is_none() { "document.save" } else { "document.insert-from-tab" };
    let intent = Intent {
        feature: feature.into(),
        target: Target::Collection {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
        },
        place: None,
        args: Some(json!({ "tab": tab.id })),
    };
    match services.start(intent).await {
        IntentResult::Done => {}
        IntentResult::Failed { message, .. } | IntentResult::Refused { message, .. } => {
            return Err(Thrown::message(message));
        }
        _ => return Err(Thrown::message("Not saved.")),
    }
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: tab.id,
        section: None,
        memory: None,
        unsaved: Some(false),
        draft: Some(None),
    }));
    Ok(())
}

/// The one `tab.save` action.
async fn save_tab(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let shown = tab_of(&services, &args).ok().map(|tab| tab.shows);
    if matches!(shown, Some(TabShows::Playground { .. })) {
        return Err(Thrown::message("Not yet ported: playground.save"));
    }
    save_document_tab(&services, &args).await.map(|()| Json::Null)
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let saving = Arc::clone(services);
    vec![("tab.save", action(move |args, _, _| save_tab(Arc::clone(&saving), args)))]
}
