//! Ported from `src/main/actions/watch.ts`
//!
//! The actions of the Watch changes area: the streams of the pages and the app steps of their controls
//! (`watch_streams.rs`), and the system's save dialog of `watch.export`.

use super::{action, text};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::sync::Arc;

/// `watch.choose-file` `{ mode: 'save', name }`: the system's save dialog of an export; the path, or null.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let mut dialog = FileDialog::new(Choosing::SaveFile, "Export change events");
    dialog.button = Some("Export".to_owned());
    let name = text(&args, "name").unwrap_or("changes.jsonl");
    dialog.default_path = Some(services.shell.home().map_or_else(|| name.into(), |home| home.join(name)));
    dialog.filters = vec![Filter { name: "JSON Lines".to_owned(), extensions: vec!["jsonl".to_owned()] }];
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let choosing = Arc::clone(services);
    let mut actions = crate::watch_streams::actions(services);
    actions.push(("watch.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))));
    actions
}
