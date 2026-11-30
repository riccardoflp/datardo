//! The actions of the tab area the runner carries out for app steps: they change the tabs through the one reducer, and
//! make the rest of the window follow the active tab. Ported from `src/main/actions/tab.ts`; the save of a document tab
//! (`saveDocumentTab`) comes with the document area.

use super::{at_once, fields};
use crate::services::Services;
use crate::tabs::{
    Opening, Remembered, Visiting, activate_tab, close_tab, draft_of, open_saved_tabs, open_tab, read_memory,
    read_tab_shows,
};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{Tab, TabSeed, TabsEvent};
use std::sync::Arc;

/// The open tab the arguments name (`tab`).
///
/// # Errors
/// *That tab is not open.*
pub fn tab_of(services: &Services, args: &Json) -> Result<Tab, Thrown> {
    let id = fields(args).get("tab").and_then(Json::as_str);
    services
        .state
        .get()
        .tabs
        .tabs
        .iter()
        .find(|tab| Some(tab.id.as_str()) == id)
        .cloned()
        .ok_or_else(|| Thrown::message("That tab is not open."))
}

fn seed_of(args: &Json) -> Result<TabSeed, Thrown> {
    let fields = fields(args);
    let shows =
        read_tab_shows(fields.get("shows")).ok_or_else(|| Thrown::message("The action needs what the tab shows."))?;
    Ok(TabSeed {
        shows,
        section: fields.get("section").and_then(Json::as_str).map(str::to_owned),
        memory: read_memory(fields.get("memory")),
        draft: draft_of(fields.get("draft")),
    })
}

fn place_of(args: &Json) -> Option<i64> {
    #[allow(clippy::cast_possible_truncation)]
    fields(args).get("place").and_then(Json::as_f64).map(|place| place as i64)
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    vec![
        (
            "tab.open",
            with(|services, args| {
                let background = fields(args).get("background") == Some(&Json::Bool(true));
                open_tab(
                    services,
                    seed_of(args)?,
                    Opening { background, place: place_of(args), visiting: Visiting::Visit },
                );
                Ok(())
            }),
        ),
        (
            "tab.activate",
            with(|services, args| {
                let tab = tab_of(services, args)?;
                let section = fields(args).get("section").and_then(Json::as_str).map(str::to_owned);
                let memory = read_memory(fields(args).get("memory"));
                if let Some(shows) = read_tab_shows(fields(args).get("shows"))
                    && shows != tab.shows
                {
                    services.state.dispatch(AppEvent::Tabs(TabsEvent::ShowsChanged { tab: tab.id.clone(), shows }));
                }
                if section.is_some() || memory.is_some() {
                    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
                        tab: tab.id.clone(),
                        section,
                        memory,
                        unsaved: None,
                        draft: None,
                    }));
                }
                activate_tab(services, tab.id, Visiting::Visit);
                Ok(())
            }),
        ),
        (
            "tab.close",
            with(|services, args| {
                let forget = fields(args).get("forget") == Some(&Json::Bool(true));
                close_tab(
                    services,
                    &tab_of(services, args)?,
                    if forget { Remembered::Forget } else { Remembered::Remember },
                );
                Ok(())
            }),
        ),
        (
            "tab.move",
            with(|services, args| {
                #[allow(clippy::cast_possible_truncation)]
                let to = fields(args).get("to").and_then(Json::as_f64).map_or(0, |to| to as i64);
                let tab = tab_of(services, args)?;
                services.state.dispatch(AppEvent::Tabs(TabsEvent::Moved { tab: tab.id, to }));
                Ok(())
            }),
        ),
        (
            "tab.collapse",
            with(|services, args| {
                let Some(connection) = fields(args).get("connection").and_then(Json::as_str) else {
                    return Err(Thrown::message("The action needs the connection of the group."));
                };
                services.state.dispatch(AppEvent::Tabs(TabsEvent::Collapsed {
                    connection: ConnectionId::from(connection),
                    collapsed: fields(args).get("collapsed") == Some(&Json::Bool(true)),
                }));
                Ok(())
            }),
        ),
        (
            "tab.save-session",
            with(|services, _| services.session.save_now().map_err(|error| crate::files::io_thrown(&error))),
        ),
        (
            "tab.keep-draft",
            with(|services, args| {
                let tab = tab_of(services, args)?;
                let draft = draft_of(fields(args).get("draft"));
                services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
                    tab: tab.id,
                    section: None,
                    memory: None,
                    unsaved: Some(draft.is_some()),
                    draft: Some(draft),
                }));
                Ok(())
            }),
        ),
        (
            "tab.open-saved",
            with(|services, _| {
                open_saved_tabs(services);
                Ok(())
            }),
        ),
    ]
}
