//! Ported from `src/main/actions/relation.ts`
//!
//! The actions of the relation area the runner carries out for its app steps and app reads: selecting a box of an open
//! diagram (`relation.select-box`), the system's save dialog of **Save SVG…** (`relation.choose-file`) and **Reveal** of
//! its notification (`relation.reveal-file`). The sample of a Relationship diagram (`relation.sample`) waits for
//! `relation.read`, as does `relation.detect`, which the MCP tool `describe_relations` asks.

use super::{action, at_once, fields, not_yet_ported, text};
use crate::relations::select_box;
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use crate::stores::lock;
use datardo_features::relation::text::svg;
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::feature::Platform;
use datardo_shared::json::Json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The writer of the file steps of **Save SVG…** (`svgWriter`).
pub const SVG_WRITER: &str = "relation.svg";

/// `relation.choose-file` `{ title, name, kind, extensions }`: the system's save dialog, in the user's home folder with
/// the name given; the path, or null when it was closed. The system asks before replacing a file.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let name = text(&args, "name").unwrap_or("diagram.svg");
    let extensions: Vec<String> = match fields(&args).get("extensions") {
        Some(Json::Array(given)) => given.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => vec!["svg".to_owned()],
    };
    let mut dialog = FileDialog::new(Choosing::SaveFile, text(&args, "title").unwrap_or(svg::DIALOG));
    dialog.default_path = Some(services.shell.home().map_or_else(|| name.into(), |home| home.join(name)));
    dialog.filters = vec![Filter { name: text(&args, "kind").unwrap_or(svg::KIND).to_owned(), extensions }];
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// A path as files written are compared: absolute, and in one case on Windows.
fn key_of(path: &Path, platform: Platform) -> String {
    let resolved = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned();
    if platform == Platform::Windows { resolved.to_lowercase() } else { resolved }
}

/// Whether a step of this session wrote the file with one of the writers named (`wroteThisSession`).
#[must_use]
pub fn wrote_this_session(services: &Services, path: &str, writers: &[&str]) -> bool {
    if path.is_empty() {
        return false;
    }
    let key = key_of(Path::new(path), services.platform);
    lock(&services.written)
        .iter()
        .rev()
        .find(|(written, _)| key_of(written, services.platform) == key)
        .is_some_and(|(_, writer)| writers.contains(&writer.as_str()))
}

/// `relation.reveal-file` `{ path }`: the diagram shown in its folder, never opened: a browser would run the scripts an
/// SVG may hold. Only a file **Save SVG…** wrote in this session is shown (R14.10, T24). The folder is opened by the
/// system's file manager: the shell has no way yet to select the file in it.
///
/// # Errors
/// *Datardo shows only a file it has just written: …*, or the system's error.
pub fn reveal_file(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let path = text(args, "path").unwrap_or_default();
    if !wrote_this_session(services, path, &[SVG_WRITER]) {
        return Err(Thrown::message(svg::not_written(path)));
    }
    let folder = Path::new(path).parent().map_or_else(PathBuf::new, Path::to_path_buf);
    services.shell.open_path(&folder.to_string_lossy()).map_err(Thrown::message)?;
    Ok(Json::Null)
}

/// The actions of the relation area.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let selecting = Arc::clone(services);
    let choosing = Arc::clone(services);
    let revealing = Arc::clone(services);
    vec![
        // Waits for `relation.read` (`src/main/relation-read.ts`, `src/features/relation/read.ts`).
        ("relation.sample", not_yet_ported("relation.sample")),
        ("relation.select-box", at_once(move |args| select_box(&selecting, args))),
        ("relation.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))),
        ("relation.reveal-file", at_once(move |args| reveal_file(&revealing, args))),
    ]
}
