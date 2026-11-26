//! The actions of the settings area the runner carries out for app steps and app reads. Ported from
//! `src/main/actions/settings.ts`.
//!
//! `settings.write` writes one setting, `{ name, value }`; a `value` of `null` removes it from `settings.json`, which
//! puts its default back. It is what `settings.change` and `settings.reset` plan, and what the features with a control
//! of their own for one setting plan too (the theme, the zoom).

use super::{at_once, fields};
use crate::areas::write_setting;
use crate::services::Services;
use datardo_features::settings::change::WRITE_SETTING_ACTION;
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let services = Arc::clone(services);
    vec![(
        WRITE_SETTING_ACTION,
        at_once(move |args| {
            let record = fields(args);
            let Some(name) = record.get("name").and_then(Json::as_str) else {
                return Err(Thrown::message("settings.write needs the name of a setting."));
            };
            write_setting(&services, name, record.get("value").cloned().unwrap_or(Json::Null))?;
            Ok(Json::Null)
        }),
    )]
}
