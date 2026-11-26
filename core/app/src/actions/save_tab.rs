//! Ported from `src/main/actions/save-tab.ts`
//!
//! `tab.save`, the step of a close that saves the tab first (`tab.close`): a playground through `playground.save`, a
//! document through `document.save`, or `document.insert-from-tab` for a new one. One action for every kind of tab,
//! since an action has one area. The save of a document tab (`saveDocumentTab` of `src/main/actions/tab.ts`) and that
//! of a playground tab (`savePlaygroundTab` of `src/main/actions/playground.ts`) are here too.

use super::action;
use super::playground::playground_tab;
use super::tab::tab_of;
use crate::services::Services;
use datardo_features::playground::types::has_unsaved_changes;
use datardo_runner::Thrown;
use datardo_runner::decide::{Decided, Hook};
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{Answers, Context, StartedBy, Step};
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

/// Saves a playground tab with `playground.save`, whose plan is carried out here, inside the plan of the close that
/// asked for it, not queued behind it. A refusal stops the close; a save dialog closed, or a playground still with
/// unsaved changes after it, cancels it.
async fn save_playground_tab(services: &Services, args: &Json, cancel: &CancellationToken) -> Result<(), Thrown> {
    let id = args.get("tab").and_then(Json::as_str).ok_or_else(|| Thrown::message("The action needs tab."))?;
    let (tab, ..) = playground_tab(services, id)?;
    let Some(runner) = services.runner() else { return Err(Thrown::message("Datardo is not ready yet.")) };
    let ports = runner.ports();
    let feature = "playground.save";
    let context = Context {
        feature: feature.into(),
        now: ports.now(),
        platform: ports.platform,
        started_by: StartedBy::User,
        place: None,
        target: Target::Tab { tab: tab.id.clone() },
        state: ports.state.get(),
        zone: ports.zone,
    };
    let hook = Hook { context, cancel: cancel.clone(), answered: None };
    let mut given = Answers::new();
    given.insert("args".to_owned(), json!({ "tab": tab.id }));
    let plan = match runner.decide(&hook, feature, given).await? {
        Decided::Plan { plan, .. } => plan,
        Decided::Refused { message, .. } => return Err(Thrown::message(message)),
        Decided::Cancelled => return Err(Thrown::cancelled()),
    };
    for step in &plan.steps {
        match step {
            Step::File(step) => ports.files.write(step, cancel, Arc::new(|_| {})).await?,
            Step::App(step) => {
                if let Some(carried) = ports.app_actions.get(&step.action) {
                    carried(step.args.clone(), cancel.clone(), None).await?;
                }
            }
            _ => {}
        }
    }
    if services.state.get().playgrounds.get(tab.id.as_str()).is_some_and(has_unsaved_changes) {
        return Err(Thrown::cancelled());
    }
    Ok(())
}

/// The one `tab.save` action.
async fn save_tab(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let shown = tab_of(&services, &args).ok().map(|tab| tab.shows);
    if matches!(shown, Some(TabShows::Playground { .. })) {
        return save_playground_tab(&services, &args, &cancel).await.map(|()| Json::Null);
    }
    save_document_tab(&services, &args).await.map(|()| Json::Null)
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let saving = Arc::clone(services);
    vec![("tab.save", action(move |args, cancel, _| save_tab(Arc::clone(&saving), args, cancel)))]
}
