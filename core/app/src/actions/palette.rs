//! Ported from `src/main/actions/palette.ts`
//!
//! The actions of Go to the runner carries out: the recent places (`palette.recent`, read; `palette.remember-place`,
//! `palette.forget-places`, written by `tab.activate` and `home.forget-recent`), opening Go to in the window from the
//! core (`palette.show`, for the menu bar on macOS), and running a command chosen in it (`palette.run-command`).

use super::{at_once, fields};
use crate::services::{Services, spawn};
use datardo_features::palette::recent::{with_place, without_places};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::bridge::Intent;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::palette::{PaletteEvent, RecentPlace};
use datardo_shared::state::tabs::Tab;
use std::sync::Arc;

/// Makes the place of a tab of a connection the most recent one (`palette.recent`); other tabs are not places.
pub fn remember_place(services: &Services, tab: &Tab) {
    let state = services.state.get();
    let place = RecentPlace { shows: tab.shows.clone(), section: tab.section.clone(), at: services.now() };
    let recent = with_place(&state.palette.recent, place, state.app.platform);
    if recent != state.palette.recent {
        services.state.dispatch(AppEvent::Palette(PaletteEvent::RecentChanged { recent }));
    }
}

fn remember(services: &Services, args: &Json) {
    let id = fields(args).get("tab").and_then(Json::as_str);
    let state = services.state.get();
    if let Some(tab) = state.tabs.tabs.iter().find(|each| Some(each.id.as_str()) == id) {
        remember_place(services, tab);
    }
}

fn forget(services: &Services, args: &Json) {
    let state = services.state.get();
    let recent = if fields(args).get("all") == Some(&Json::Bool(true)) {
        Vec::new()
    } else {
        let keys: Vec<String> = fields(args)
            .get("keys")
            .and_then(Json::as_array)
            .map(|keys| keys.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        without_places(&state.palette.recent, &keys, state.app.platform)
    };
    services.state.dispatch(AppEvent::Palette(PaletteEvent::RecentChanged { recent }));
}

fn show(services: &Services, args: &Json) {
    let prefix = fields(args).get("prefix").and_then(Json::as_str).unwrap_or_default().to_owned();
    services.state.dispatch(AppEvent::Palette(PaletteEvent::GoToAsked { prefix }));
}

/// Starts the command's own feature; the step does not wait for it, which may ask and confirm on its own.
fn run_command(services: &Arc<Services>, args: &Json) -> Result<(), Thrown> {
    if fields(args).get("feature").and_then(Json::as_str).is_none() {
        return Err(Thrown::message("The action needs the command to run."));
    }
    let intent: Intent =
        serde_json::from_value(args.clone()).map_err(|_| Thrown::message("The action needs the command to run."))?;
    let services = Arc::clone(services);
    spawn(async move {
        services.start(intent).await;
    });
    Ok(())
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Arc<Services>, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    let listing = Arc::clone(services);
    vec![
        ("palette.recent", at_once(move |_| Ok(to_json(&listing.state.get().palette.recent)))),
        (
            "palette.remember-place",
            with(|services, args| {
                remember(services, args);
                Ok(())
            }),
        ),
        (
            "palette.forget-places",
            with(|services, args| {
                forget(services, args);
                Ok(())
            }),
        ),
        (
            "palette.show",
            with(|services, args| {
                show(services, args);
                Ok(())
            }),
        ),
        ("palette.run-command", with(run_command)),
    ]
}
