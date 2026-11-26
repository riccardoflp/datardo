//! Ported from `src/main/actions/transfer.ts`
//!
//! The actions of the transfer and backup areas: the system's dialogs of a file or a folder (`transfer.choose-path`,
//! `backup.choose-path`), each starting in the folder last chosen in its area, then in the home folder; **Open** and
//! **Reveal** of a file or a folder; and the reads of files of `src/main/transfer-files.ts`.
//! `backup.read-archive-list` and `backup.list-folder` are not yet ported (`transfer_files.rs` says why).

use super::{action, at_once, fields};
use crate::opened_files::{OpenedAs, opened_as};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use crate::stores::lock;
use crate::transfer_files::{list_folder, list_names, read_archive_list, read_import_file, read_metadata, text_arg_of};
use datardo_features::transfer::text::export_text;
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::path::PathBuf;
use std::sync::Arc;

/// The folder last chosen in an area (`backup`, `transfer`), else the home folder: where a dialog starts.
#[must_use]
pub fn last_folder_of(services: &Services, area: &str) -> PathBuf {
    lock(&services.last_folders).get(area).cloned().or_else(|| services.shell.home()).unwrap_or_default()
}

fn filters_of(args: &Json) -> Vec<Filter> {
    let list = fields(args).get("filters").and_then(Json::as_array).cloned().unwrap_or_default();
    list.iter()
        .filter_map(|each| {
            let name = text_arg_of(each, "name");
            let extensions = fields(each)
                .get("extensions")
                .and_then(Json::as_array)
                .map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            (!name.is_empty()).then_some(Filter { name, extensions })
        })
        .collect()
}

/// `<area>.choose-path` `{ mode, title, button, name?, filters? }`: the system's save, open or folder dialog; the path
/// chosen, or null when it was closed.
fn choose_path(services: &Arc<Services>, area: &'static str) -> AppAction {
    let services = Arc::clone(services);
    action(move |args, _cancel, _progress| {
        let services = Arc::clone(&services);
        async move {
            let mode = text_arg_of(&args, "mode");
            let folder = last_folder_of(&services, area);
            let choosing = match mode.as_str() {
                "save" => Choosing::SaveFile,
                "folder" => Choosing::Folder,
                _ => Choosing::OpenFile,
            };
            let mut dialog = FileDialog::new(choosing, text_arg_of(&args, "title"));
            dialog.button = Some(text_arg_of(&args, "button"));
            if choosing == Choosing::SaveFile {
                dialog.default_path = Some(folder.join(text_arg_of(&args, "name")));
            } else {
                dialog.default_path = Some(folder);
            }
            if choosing != Choosing::Folder {
                dialog.filters = filters_of(&args);
            }
            let Some(chosen) = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty()) else {
                return Ok(Json::Null);
            };
            let last = if choosing == Choosing::Folder {
                chosen.clone()
            } else {
                chosen.parent().map(PathBuf::from).unwrap_or_default()
            };
            lock(&services.last_folders).insert(area.to_owned(), last);
            Ok(Json::from(chosen.to_string_lossy().into_owned()))
        }
    })
}

/// The extensions an export's file is opened with: its formats' own (`transfer.export`).
const EXPORTED_TYPES: [&str; 3] = ["json", "jsonl", "csv"];

/// `transfer.open-path` `{ path }`: the file of an export in the system's application for it, only when an export of
/// this session wrote it, and only when its extension is its format's own; a file the user named otherwise
/// (`orders.html`) is shown in its folder instead, and any other path is refused (R14.10, T24).
fn open_path(services: &Arc<Services>) -> AppAction {
    let services = Arc::clone(services);
    at_once(move |args| {
        let path = text_arg_of(args, "path");
        match opened_as(&services, &path, &["transfer.export"], &EXPORTED_TYPES) {
            OpenedAs::Refuse => Err(Thrown::message(export_text::not_written(&path))),
            OpenedAs::Show => services.shell.reveal(&path).map(|()| Json::Null).map_err(Thrown::message),
            OpenedAs::Open => services.shell.open_path(&path).map(|()| Json::Null).map_err(Thrown::message),
        }
    })
}

/// `transfer.reveal-path` `{ path }`: the file or the folder in the system's file manager.
fn reveal_path(services: &Arc<Services>) -> AppAction {
    let services = Arc::clone(services);
    at_once(move |args| {
        // Electron's `showItemInFolder` says nothing of a path it cannot show.
        let _ = services.shell.reveal(&text_arg_of(args, "path"));
        Ok(Json::Null)
    })
}

/// The actions of the transfer area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    vec![
        ("transfer.choose-path", choose_path(services, "transfer")),
        ("transfer.open-path", open_path(services)),
        ("transfer.reveal-path", reveal_path(services)),
        (
            "transfer.read-file",
            action(|args, _cancel, _progress| async move {
                // `Number(most)`: a missing or wrong limit compares as NaN, which no size is larger than.
                let most = fields(&args).get("most").and_then(Json::as_f64).unwrap_or(f64::NAN);
                Ok(read_import_file(&text_arg_of(&args, "path"), most).await)
            }),
        ),
    ]
}

/// The actions of the backup area, by name.
pub fn backup_actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    vec![
        ("backup.choose-path", choose_path(services, "backup")),
        (
            "backup.list-names",
            action(|args, _cancel, _progress| async move {
                Ok(Json::from(list_names(&text_arg_of(&args, "folder")).await))
            }),
        ),
        (
            "backup.read-archive-list",
            action(|args, _cancel, _progress| async move { Ok(read_archive_list(text_arg_of(&args, "path")).await) }),
        ),
        (
            "backup.list-folder",
            action(|args, _cancel, _progress| async move { Ok(list_folder(text_arg_of(&args, "path")).await) }),
        ),
        (
            "backup.read-metadata",
            action(|args, _cancel, _progress| async move {
                let paths = fields(&args)
                    .get("paths")
                    .and_then(Json::as_array)
                    .map(|list| list.iter().filter_map(Json::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                Ok(Json::from(read_metadata(paths).await))
            }),
        ),
    ]
}
