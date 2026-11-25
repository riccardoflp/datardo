//! Ported from `src/features/playground/plans/common.ts`
//! What the Operations of the playground area build their plans from: an app step, a plan that changes nothing on a
//! deployment, and the MongoDB connections a playground can run on.

use crate::tree::types::locale_compare_en;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, AppStep, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;

/// An app step: a change to Datardo's own data that the core carries out under `action`.
#[must_use]
pub fn app_step(words: String, action: &str, args: Json) -> Step {
    Step::App(AppStep { text: words, on_failure: None, group: None, action: action.to_owned(), args })
}

/// A plan that writes nothing to a deployment and cannot be undone, for the reason given.
#[must_use]
pub fn app_plan(title: &str, steps: Vec<Step>, cannot_undo: &str, after: Vec<After>) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot_undo.to_owned() },
        publishes: false,
        after,
    })
}

/// The saved MongoDB connections, as Datardo lists them: those in no folder first, then by folder.
#[must_use]
pub fn mongo_connections(state: &AppState) -> Vec<&ConnectionView> {
    let mongo: Vec<&ConnectionView> =
        state.connections.saved.iter().filter(|each| each.saved.engine == EngineName::Mongodb).collect();
    let mut folders: Vec<&str> = Vec::new();
    for folder in mongo.iter().filter_map(|each| each.saved.folder.as_deref()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders.sort_by(|one, other| locale_compare_en(one, other));
    let loose = mongo.iter().copied().filter(|each| each.saved.folder.is_none());
    let foldered = folders
        .iter()
        .flat_map(|folder| mongo.iter().copied().filter(move |each| each.saved.folder.as_deref() == Some(*folder)));
    loose.chain(foldered).collect()
}

/// A saved MongoDB connection by its identifier, when there is one.
#[must_use]
pub fn mongo_connection<'a>(state: &'a AppState, id: Option<&str>) -> Option<&'a ConnectionView> {
    let id = id?;
    mongo_connections(state).into_iter().find(|each| each.saved.id == id)
}
