//! What each area does in the core when Datardo starts, before the window opens: load its stored files into the app's
//! state and keep them written after each change. Ported from `src/main/areas.ts` and the `start` of
//! `src/main/settings.ts`, `nav.ts`, `formatting.ts`, `known-hosts.ts` and `window-place.ts`.

use crate::services::Services;
use crate::stores::Flushable;
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::StateHolder;
use datardo_shared::feature::{Level, NotificationAction};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::nav::{InspectorView, IslandWidths, NavChange, NavEvent, NavState};
use datardo_shared::state::runner::LogKind;
use datardo_shared::state::settings::SettingsEvent;
use datardo_shared::state::table::TableEvent;
use datardo_shared::target::Target;
use datardo_storage::Found;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// The narrowest query pane, as `query.position` keeps it.
const QUERY_PANE_MINIMUM: f64 = 260.0;

/// The widest query pane, as `query.position` keeps it.
const QUERY_PANE_MAXIMUM: f64 = 900.0;

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Says how a file was found when it is not as this version writes it: written by a newer Datardo (never written
/// again), damaged and set aside, or not readable. `holds` is what the file holds, `the connections`.
pub fn tell_how_found(services: &Services, found: io::Result<Found>, holds: &str, feature: &str) {
    match found {
        Ok(Found::Newer { .. }) => services.notify(Notice::new(
            feature,
            Level::Warning,
            format!(
                "This data was written by a newer version of Datardo. Changes to {holds} are not saved until Datardo is updated."
            ),
        )),
        Ok(Found::Damaged { set_aside_as }) => {
            let mut notice = Notice::new(
                feature,
                Level::Warning,
                format!("{} could not be read and was set aside as {}.", capitalized(holds), file_name(&set_aside_as)),
            );
            notice.actions = Some(vec![NotificationAction {
                label: "Open data folder".to_owned(),
                element: None,
                feature: "window.open-data-folder".into(),
                target: Target::App,
                args: None,
            }]);
            services.notify(notice);
        }
        Ok(_) => {}
        // An unreadable data folder never stops Datardo (data.md): it starts with nothing of the file, and says why.
        Err(error) => services.notify(Notice::new(
            feature,
            Level::Error,
            format!("{} could not be read: {error}", capitalized(holds)),
        )),
    }
}

/// Loads `settings.json` into the app's state, and says when it was set aside or written by a newer Datardo.
pub fn load_settings(services: &Arc<Services>) {
    tell_how_found(services, services.settings.load(), "the settings", "settings.page");
    services.state.dispatch(AppEvent::Settings(SettingsEvent::Loaded {
        stored: services.settings.get(),
        writable: services.settings.is_writable(),
    }));
    services.stores.add(Arc::clone(&services.settings) as Arc<dyn Flushable>);
}

/// Writes one setting: `null` removes it, which puts its default back.
///
/// # Errors
/// When `settings.json` was written by a newer Datardo, which is never overwritten (R15.3).
pub fn write_setting(services: &Services, name: &str, value: Json) -> Result<(), Thrown> {
    let kept = services.settings.change(|stored| {
        let kept = stored.clone().without(name);
        if value.is_null() { kept } else { kept.with(name, value.clone()) }
    });
    if !kept {
        return Err(Thrown::message("The settings were written by a newer version of Datardo and are not saved."));
    }
    let value = (!value.is_null()).then_some(value);
    services.state.dispatch(AppEvent::Settings(SettingsEvent::Changed { name: name.to_owned(), value }));
    Ok(())
}

fn log_line(services: &Services, source: &str, text: String) {
    services.log(source, LogKind::Info, text);
}

/// Loads `pins.json` into the state, and writes it again after each change of the pins.
pub fn load_pins(services: &Arc<Services>) {
    match services.pins.load() {
        Ok(Found::Damaged { set_aside_as }) => log_line(
            services,
            "nav.pin",
            format!("The pins could not be read and were set aside as {}.", set_aside_as.display()),
        ),
        Err(error) => log_line(services, "nav.pin", format!("The pins could not be read: {error}")),
        Ok(_) => {}
    }
    let pins = services.pins.get();
    services
        .state
        .dispatch(AppEvent::Nav(NavEvent::Changed { nav: NavChange { pins: Some(pins), ..NavChange::default() } }));
    let store = Arc::clone(&services.pins);
    services.state.listen(Arc::new(move |event, state| {
        if let AppEvent::Nav(NavEvent::Changed { nav }) = event
            && nav.pins.is_some()
        {
            store.set(state.nav.pins.clone());
        }
    }));
    services.stores.add(Arc::clone(&services.pins) as Arc<dyn Flushable>);
}

/// Loads `formatting.json` into the state, and writes it again after each change of the rules.
pub fn load_formatting(services: &Arc<Services>) {
    match services.formatting.load() {
        Ok(Found::Damaged { set_aside_as }) => log_line(
            services,
            "table.formatting",
            format!("The formatting rules could not be read and were set aside as {}.", set_aside_as.display()),
        ),
        Err(error) => {
            log_line(services, "table.formatting", format!("The formatting rules could not be read: {error}"))
        }
        Ok(_) => {}
    }
    let formatting = services.formatting.get();
    services.state.dispatch(AppEvent::Table(TableEvent::FormattingChanged { formatting }));
    let store = Arc::clone(&services.formatting);
    services.state.listen(Arc::new(move |event, state| {
        if let AppEvent::Table(TableEvent::FormattingChanged { .. }) = event {
            store.set(state.table.formatting.clone());
        }
    }));
    services.stores.add(Arc::clone(&services.formatting) as Arc<dyn Flushable>);
}

/// Loads `known-hosts.json`.
pub fn load_known_hosts(services: &Arc<Services>) {
    if let Err(error) = services.known_hosts.load() {
        services.notify(Notice::new(
            "connection.trust-host-key",
            Level::Error,
            format!("The known hosts could not be read: {error}"),
        ));
    }
    services.stores.add(Arc::clone(&services.known_hosts) as Arc<dyn Flushable>);
}

/// The width of the query pane `window.json` holds (`query.position`): one that is not a number counts as 380 px, and
/// one outside 260 to 900 px is brought to the nearest of the two.
#[must_use]
pub fn query_pane_width_of(stored: Option<&Json>) -> f64 {
    match stored.and_then(Json::as_f64) {
        Some(width) if width.is_finite() => js_round(width.clamp(QUERY_PANE_MINIMUM, QUERY_PANE_MAXIMUM)),
        _ => datardo_shared::state::nav::DEFAULT_QUERY_PANE_WIDTH,
    }
}

/// `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The fields of `window.json` that remember the islands, the view of the inspector island (`nav.inspector`) and the
/// width of the query pane (`query.position`).
#[must_use]
pub fn island_fields(nav: &NavState) -> JsonObject {
    let mut fields = JsonObject::new();
    let number = |value: f64| datardo_shared::json::js_number(value);
    fields.insert("explorerWidth".to_owned(), number(nav.widths.explorer));
    fields.insert("inspectorWidth".to_owned(), number(nav.widths.inspector));
    fields.insert("explorerHidden".to_owned(), Json::Bool(nav.explorer_hidden));
    fields.insert("inspectorHidden".to_owned(), Json::Bool(nav.inspector_hidden));
    fields.insert("queryPaneWidth".to_owned(), number(nav.query_pane_width));
    fields.insert("inspectorView".to_owned(), datardo_shared::json::to_json(&nav.inspector_view));
    fields
}

/// What the fields of `window.json` say of the islands; a field missing or of the wrong type is left at its default.
#[must_use]
pub fn islands_of(fields: &JsonObject, nav: &NavState) -> NavChange {
    let width = |name: &str, fallback: f64| {
        fields.get(name).and_then(Json::as_f64).filter(|value| value.is_finite()).map_or(fallback, js_round)
    };
    let flag = |name: &str, fallback: bool| fields.get(name).and_then(Json::as_bool).unwrap_or(fallback);
    NavChange {
        widths: Some(IslandWidths {
            explorer: width("explorerWidth", nav.widths.explorer),
            inspector: width("inspectorWidth", nav.widths.inspector),
        }),
        explorer_hidden: Some(flag("explorerHidden", nav.explorer_hidden)),
        inspector_hidden: Some(flag("inspectorHidden", nav.inspector_hidden)),
        query_pane_width: Some(query_pane_width_of(fields.get("queryPaneWidth"))),
        // An optional field of version 1 (M41): absent or unknown, the Selection view (`nav.inspector`).
        inspector_view: Some(if fields.get("inspectorView").and_then(Json::as_str) == Some("formatting") {
            InspectorView::Formatting
        } else {
            InspectorView::Selection
        }),
        ..NavChange::default()
    }
}

/// Loads `window.json`: the placement the window opens with, and the islands, kept again after each change of them.
pub fn load_window_file(services: &Arc<Services>) {
    match services.window_file.load() {
        Ok(Found::Damaged { set_aside_as }) => log_line(
            services,
            "window.remember",
            format!("window.json could not be read and was set aside as {}", set_aside_as.display()),
        ),
        Err(error) => log_line(services, "window.remember", format!("window.json could not be read: {error}")),
        Ok(_) => {}
    }
    let others = services.window_file.read(|file| file.others.clone());
    let nav = islands_of(&others, &services.state.get().nav);
    services.state.dispatch(AppEvent::Nav(NavEvent::Changed { nav }));
    let store = Arc::clone(&services.window_file);
    services.state.listen(Arc::new(move |event, state| {
        if !matches!(event, AppEvent::Nav(_)) {
            return;
        }
        let fields = island_fields(&state.nav);
        let differs = store.read(|file| fields.iter().any(|(key, value)| file.others.get(key) != Some(value)));
        if differs {
            store.change(|file| {
                let mut changed = file.clone();
                for (key, value) in &fields {
                    changed.others.insert(key.clone(), value.clone());
                }
                changed
            });
        }
    }));
    services.stores.add(Arc::clone(&services.window_file) as Arc<dyn Flushable>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::state::nav::initial_nav_state;
    use serde_json::json;

    mod the_islands {
        use super::*;

        #[test]
        fn are_read_from_window_json_with_their_defaults_and_the_query_pane_within_its_bounds() {
            let fields = json!({ "explorerWidth": 300.4, "inspectorHidden": true, "queryPaneWidth": 2000,
                "inspectorView": "formatting", "explorerHidden": "no" });
            let nav = islands_of(fields.as_object().unwrap_or(&JsonObject::new()), &initial_nav_state());
            assert_eq!(nav.widths.map(|widths| widths.explorer), Some(300.0));
            assert_eq!(nav.inspector_hidden, Some(true));
            assert_eq!(nav.explorer_hidden, Some(false));
            assert_eq!(nav.query_pane_width, Some(900.0));
            assert_eq!(nav.inspector_view, Some(InspectorView::Formatting));
            assert_eq!(query_pane_width_of(Some(&json!("wide"))), 380.0);
        }
    }
}
