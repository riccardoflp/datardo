//! Ported from `src/main/actions/compare.ts`
//!
//! The actions of the compare and structure areas: the comparison of two collections (`compare.compare`, made in
//! `compare_reads.rs`, the pairing on a blocking thread), the read of two structures (`structure.read-both`, in
//! `structure_reads.rs`), and what a comparison's tab keeps (`compare.keep`, `structure.keep`): its title and the
//! choices of its page in its memory.

use super::{action, at_once, fields};
use crate::compare_reads::compare_sides;
use crate::services::Services;
use crate::structure_reads::read_both_sides;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::TabId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::record::Record;
use datardo_shared::state::tabs::{TabMemory, TabShows, TabsEvent};
use std::sync::Arc;

/// The choices of a page: its text fields.
#[must_use]
pub fn choices_of(value: Option<&Json>) -> Record<String> {
    let mut choices = Record::new();
    if let Some(Json::Object(given)) = value {
        for (key, value) in given {
            if let Json::String(text) = value {
                choices.insert(key.clone(), text.clone());
            }
        }
    }
    choices
}

/// `compare.keep`, `structure.keep` `{ tab, title, choices }`: the tab of a comparison takes the title of its sides and
/// keeps the choices of its page in its memory; nothing when the tab is gone.
///
/// # Errors
/// None: a tab that is gone changes nothing.
pub fn keep(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let given = fields(args);
    let Some(id) = given.get("tab").and_then(Json::as_str).map(TabId::from) else { return Ok(Json::Null) };
    let state = services.state.get();
    let Some(tab) = state.tabs.tabs.iter().find(|each| each.id == id) else { return Ok(Json::Null) };
    if let (TabShows::Page { title: shown, .. }, Some(title)) = (&tab.shows, given.get("title").and_then(Json::as_str))
        && title != shown
    {
        let mut shows = tab.shows.clone();
        if let TabShows::Page { title: kept, .. } = &mut shows {
            title.clone_into(kept);
        }
        services.state.dispatch(AppEvent::Tabs(TabsEvent::ShowsChanged { tab: tab.id.clone(), shows }));
    }
    let memory =
        TabMemory { choices: Some(choices_of(given.get("choices"))), ..tab.memory.clone().unwrap_or_default() };
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: tab.id.clone(),
        section: None,
        memory: Some(memory),
        unsaved: None,
        draft: None,
    }));
    Ok(Json::Null)
}

/// The actions of these areas, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let comparing = Arc::clone(services);
    let keeping = Arc::clone(services);
    let keeping_structure = Arc::clone(services);
    let reading = Arc::clone(services);
    vec![
        (
            "compare.compare",
            action(move |args, cancel, progress| {
                let services = Arc::clone(&comparing);
                async move { compare_sides(&services, &args, &cancel, progress).await }
            }),
        ),
        ("compare.keep", at_once(move |args| keep(&keeping, args))),
        (
            "structure.read-both",
            action(move |args, cancel, progress| read_both_sides(Arc::clone(&reading), args, cancel, progress)),
        ),
        ("structure.keep", at_once(move |args| keep(&keeping_structure, args))),
    ]
}
