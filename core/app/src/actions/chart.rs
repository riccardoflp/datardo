//! Ported from `src/main/actions/chart.ts`
//!
//! The actions of the chart area the runner carries out for its app reads: the system's save dialog of **Save
//! picture…** (`chart.choose-file`). The filter a click on a mark puts in the bar is the action `query.set-filter`, which
//! the schema area registers.

use super::{action, text};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use datardo_features::chart::text::picture;
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::path::PathBuf;
use std::sync::Arc;

/// The user's pictures folder, as Electron's `app.getPath('pictures')` names it: `Pictures` in the home folder, or the
/// home folder itself when it has none.
fn pictures(services: &Services) -> Option<PathBuf> {
    let home = services.shell.home()?;
    let pictures = home.join("Pictures");
    Some(if pictures.is_dir() { pictures } else { home })
}

/// `chart.choose-file` `{ title, name, kind, extensions }`: the system's save dialog titled **Save chart**, in the user's
/// pictures folder with the name proposed, for files of the kind *PNG image*; the path, or null when it was closed. The
/// system asks before a file is replaced.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let name = text(&args, "name").unwrap_or("chart.png");
    let mut dialog = FileDialog::new(Choosing::SaveFile, text(&args, "title").unwrap_or(picture::TITLE));
    dialog.default_path = Some(pictures(&services).map_or_else(|| name.into(), |folder| folder.join(name)));
    let kind = text(&args, "kind").unwrap_or(picture::KIND);
    dialog.filters = vec![Filter { name: kind.to_owned(), extensions: vec!["png".to_owned()] }];
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// The actions of the chart area.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let choosing = Arc::clone(services);
    vec![("chart.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args)))]
}
