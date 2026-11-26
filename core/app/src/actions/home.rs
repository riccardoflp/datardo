//! Ported from `src/main/actions/home.ts`
//!
//! The actions of Home the runner carries out: what the page remembers across starts, the engine chosen in its filter
//! (`home.filter`) and the folders collapsed (`home.connections`), kept in `home.json`.

use super::{at_once, fields};
use crate::services::Services;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::palette::{EngineChoice, HomeChange, PaletteEvent};
use std::sync::Arc;

fn choose_engine(services: &Services, args: &Json) -> Result<(), Thrown> {
    let engine = match fields(args).get("engine").and_then(Json::as_str) {
        Some("all") => EngineChoice::All,
        Some("mongodb") => EngineChoice::Mongodb,
        Some("redis") => EngineChoice::Redis,
        _ => return Err(Thrown::message("The action needs an engine: all, mongodb or redis.")),
    };
    let home = HomeChange { engine: Some(engine), collapsed: None };
    services.state.dispatch(AppEvent::Palette(PaletteEvent::HomeChanged { home }));
    Ok(())
}

fn collapse_folder(services: &Services, args: &Json) -> Result<(), Thrown> {
    let Some(folder) = fields(args).get("folder").and_then(Json::as_str) else {
        return Err(Thrown::message("The action needs the name of a folder."));
    };
    let mut collapsed: Vec<String> =
        services.state.get().palette.home.collapsed.iter().filter(|&each| each != folder).cloned().collect();
    if fields(args).get("collapsed") == Some(&Json::Bool(true)) {
        collapsed.push(folder.to_owned());
        // `Array.prototype.sort`: by UTF-16 code units.
        collapsed.sort_by(|one, other| datardo_shared::js::utf16_cmp(one, other));
    }
    let home = HomeChange { engine: None, collapsed: Some(collapsed) };
    services.state.dispatch(AppEvent::Palette(PaletteEvent::HomeChanged { home }));
    Ok(())
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    vec![("home.choose-engine", with(choose_engine)), ("home.collapse-folder", with(collapse_folder))]
}
