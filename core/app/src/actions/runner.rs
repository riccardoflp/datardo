//! The actions of the runner area the runner carries out for app steps and app reads: copying a text to the clipboard
//! (what follows a plan), and the request of the check for a newer version (`window.fetch-latest-release`, in
//! `check_update.rs`), the only one Datardo sends to the network by itself (R14.9). Ported from
//! `src/main/actions/runner.ts`.

use super::{at_once, text};
use crate::services::Services;
use datardo_features::window::check_update::FETCH_RELEASE_ACTION;
use datardo_runner::Thrown;
use datardo_runner::after::COPY_ACTION;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::sync::Arc;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let services = Arc::clone(services);
    vec![
        (
            COPY_ACTION,
            at_once(move |args| {
                services.shell.write_clipboard(text(args, "text").unwrap_or_default()).map_err(Thrown::message)?;
                Ok(Json::Null)
            }),
        ),
        (FETCH_RELEASE_ACTION, crate::check_update::fetch_latest_release()),
    ]
}
