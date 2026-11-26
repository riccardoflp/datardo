//! The actions of the nav area the runner carries out for app steps and app reads: they change the nav state through
//! the one reducer, and copy to the clipboard. Ported from `src/main/actions/nav.ts`, with the pins of `nav.pin`
//! (`nav.add-pin`, `nav.remove-pin`, `nav.move-pin`).

use super::{at_once, fields, text};
use crate::areas::query_pane_width_of;
use crate::services::Services;
use crate::tabs::{Opening, Visiting, activate_tab, open_tab};
use datardo_features::nav::pin::{with_pin, with_pin_moved, without_pin};
use datardo_features::tab::same_target::target_key;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::nav::{InspectorView, IslandWidths, NavChange, NavEvent, NavHistory, Pin};
use datardo_shared::state::tabs::{TabSeed, TabShows};
use std::sync::Arc;

/// A text field the action needs.
fn text_field<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    text(args, name).ok_or_else(|| Thrown::message(format!("The action needs the text {name}.")))
}

fn change(services: &Services, nav: NavChange) {
    services.state.dispatch(AppEvent::Nav(NavEvent::Changed { nav }));
}

fn app_page(page: &str) -> TabSeed {
    TabSeed {
        shows: TabShows::App { page: page.to_owned(), edits: None, engine: None, folder: None },
        section: None,
        memory: None,
        draft: None,
    }
}

/// Changes the pins of the connection the arguments name (`{ connection, pin }`), through a pure function of
/// `nav.pin`.
fn change_pins(services: &Services, args: &Json, edit: impl FnOnce(&[Pin], &Pin) -> Vec<Pin>) -> Result<(), Thrown> {
    let connection = text_field(args, "connection")?;
    let pin: Pin = fields(args)
        .get("pin")
        .and_then(|pin| serde_json::from_value(pin.clone()).ok())
        .ok_or_else(|| Thrown::message("The action needs a pin."))?;
    let mut all = services.state.get().nav.pins.clone();
    let edited = edit(all.get(connection).map_or(&[], Vec::as_slice), &pin);
    all.insert(connection, edited);
    change(services, NavChange { pins: Some(all), ..NavChange::default() });
    Ok(())
}

/// Moves in the places visited, without adding to them, and shows the place (`nav.back`): its tab is made active, or
/// opened again as it was when it closed.
fn go_to_place(services: &Services, args: &Json) -> Result<(), Thrown> {
    let state = services.state.get();
    let index = fields(args).get("index").and_then(Json::as_f64);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let place = index.filter(|index| *index >= 0.0).and_then(|index| state.nav.history.places.get(index as usize));
    let (Some(index), Some(place)) = (index, place) else {
        return Err(Thrown::message("There is no such place to go to."));
    };
    #[allow(clippy::cast_possible_truncation)]
    let history = NavHistory { places: state.nav.history.places.clone(), index: index as i64 };
    change(services, NavChange { history: Some(history), ..NavChange::default() });
    let platform = state.app.platform;
    let open = state.tabs.tabs.iter().find(|tab| target_key(&tab.shows, platform) == place.shows);
    let closed = state.tabs.closed.iter().find(|each| each.key == place.shows);
    let without = Opening { background: false, place: None, visiting: Visiting::WithoutVisit };
    if let Some(open) = open {
        activate_tab(services, open.id.clone(), Visiting::WithoutVisit);
    } else if let Some(closed) = closed {
        let seed = TabSeed {
            shows: closed.shows.clone(),
            section: place.section.clone(),
            memory: closed.memory.clone(),
            draft: None,
        };
        open_tab(services, seed, Opening { place: Some(closed.place), ..without });
    } else if let Some(page) = &place.page {
        open_tab(services, app_page(page), without);
    }
    Ok(())
}

/// The widths of the islands (`nav.resize`), and of the query pane (`queryPane`, `query.position`).
fn widths(services: &Services, args: &Json) {
    let now = services.state.get().nav.widths;
    let fields = fields(args);
    let explorer = fields.get("explorer").and_then(Json::as_f64).unwrap_or(now.explorer);
    let inspector = fields.get("inspector").and_then(Json::as_f64).unwrap_or(now.inspector);
    let query_pane_width =
        fields.get("queryPane").filter(|value| value.is_number()).map(|value| query_pane_width_of(Some(value)));
    change(
        services,
        NavChange { widths: Some(IslandWidths { explorer, inspector }), query_pane_width, ..NavChange::default() },
    );
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    vec![
        (
            "nav.set-explorer",
            with(|services, args| {
                let hidden = fields(args).get("hidden") == Some(&Json::Bool(true));
                change(services, NavChange { explorer_hidden: Some(hidden), ..NavChange::default() });
                Ok(())
            }),
        ),
        (
            "nav.set-inspector",
            with(|services, args| {
                let hidden = fields(args).get("hidden") == Some(&Json::Bool(true));
                let view = match fields(args).get("view").and_then(Json::as_str) {
                    Some("formatting") => Some(InspectorView::Formatting),
                    Some("selection") => Some(InspectorView::Selection),
                    _ => None,
                };
                change(
                    services,
                    NavChange { inspector_hidden: Some(hidden), inspector_view: view, ..NavChange::default() },
                );
                Ok(())
            }),
        ),
        (
            "nav.set-widths",
            with(|services, args| {
                widths(services, args);
                Ok(())
            }),
        ),
        // A page of the app in the main island: its tab is opened, or made active (`tab.open`).
        (
            "nav.show-page",
            with(|services, args| {
                open_tab(services, app_page(text_field(args, "page")?), Opening::shown());
                Ok(())
            }),
        ),
        ("nav.go-to-place", with(go_to_place)),
        (
            "nav.make-current",
            with(|services, args| {
                let current = ConnectionId::from(text_field(args, "connection")?);
                change(services, NavChange { current: Some(current), ..NavChange::default() });
                Ok(())
            }),
        ),
        ("nav.add-pin", with(|services, args| change_pins(services, args, with_pin))),
        ("nav.remove-pin", with(|services, args| change_pins(services, args, without_pin))),
        (
            "nav.move-pin",
            with(|services, args| {
                let to = fields(args).get("to").and_then(Json::as_f64).unwrap_or(0.0);
                change_pins(services, args, |pins, pin| with_pin_moved(pins, pin, to))
            }),
        ),
        (
            "nav.copy",
            with(|services, args| services.shell.write_clipboard(text_field(args, "text")?).map_err(Thrown::message)),
        ),
        // The pins of a removed connection go (`connection.remove`).
        (
            "nav.forget-pins",
            with(|services, args| {
                let gone = text_field(args, "connection")?;
                let mut pins = services.state.get().nav.pins.clone();
                pins.remove(gone);
                change(services, NavChange { pins: Some(pins), ..NavChange::default() });
                Ok(())
            }),
        ),
    ]
}
