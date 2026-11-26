//! Ported from `src/main/actions/gridfs.ts`
//!
//! The actions of the GridFS area: the system's dialogs of an upload and of a download (`gridfs.choose-file`), the
//! private folder of the copies in the system's temporary folder (`gridfs.temporary-folder`), the check of the files
//! of an upload (`gridfs.check-files`, `gridfs.rs`), and those of `gridfs_upload.rs`: the chunks of an upload
//! (`gridfs.write-chunks`) and the opening of a copy with the system's application (`gridfs.open-copy`).

use super::{action, at_once};
use crate::files::io_thrown;
use crate::gridfs::{check_files, copies_folder};
use crate::gridfs_upload::{open_copy, write_chunks};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog};
use datardo_engines::mongodb::new_object_id;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use serde_json::json;
use std::sync::Arc;

fn text_in(args: &Json, name: &str) -> Option<String> {
    args.as_object().and_then(|fields| fields.get(name)).and_then(Json::as_str).map(str::to_owned)
}

/// `gridfs.choose-file`: `{ mode: 'save', title, name }`, the path chosen or null; or `{ mode: 'open', title, button,
/// many: true }`, the files chosen, each with its size and the `_id` of its files document, or null.
fn choose_file(services: &Arc<Services>) -> AppAction {
    let services = Arc::clone(services);
    action(move |args, _cancel, _progress| {
        let services = Arc::clone(&services);
        async move {
            let title = text_in(&args, "title").unwrap_or_default();
            if text_in(&args, "mode").as_deref() == Some("save") {
                let name = text_in(&args, "name").unwrap_or_else(|| "file".to_owned());
                let mut dialog = FileDialog::new(Choosing::SaveFile, title);
                dialog.default_path =
                    Some(services.shell.home().map_or_else(|| name.clone().into(), |home| home.join(&name)));
                let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
                return Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())));
            }
            let mut dialog = FileDialog::new(Choosing::OpenFile, title);
            dialog.button = text_in(&args, "button");
            let Some(paths) = services.shell.choose_many(dialog).await else {
                return Ok(Json::Null);
            };
            let mut chosen = Vec::new();
            for path in paths {
                let size = tokio::fs::metadata(&path).await.map_err(|error| io_thrown(&error))?.len();
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                chosen
                    .push(json!({ "path": path.to_string_lossy(), "name": name, "size": size, "id": new_object_id() }));
            }
            Ok(Json::Array(chosen))
        }
    })
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let folder = Arc::clone(services);
    let writing = Arc::clone(services);
    let opening = Arc::clone(services);
    vec![
        ("gridfs.choose-file", choose_file(services)),
        (
            "gridfs.temporary-folder",
            action(move |_args, _cancel, _progress| {
                let services = Arc::clone(&folder);
                async move {
                    let made = copies_folder(&services, &std::env::temp_dir()).map_err(|error| io_thrown(&error))?;
                    Ok(Json::from(made.to_string_lossy().into_owned()))
                }
            }),
        ),
        (
            "gridfs.check-files",
            action(|args, _cancel, _progress| async move { check_files(&args).await.map(|()| Json::Null) }),
        ),
        (
            "gridfs.write-chunks",
            action(move |args, cancel, progress| write_chunks(Arc::clone(&writing), args, cancel, progress)),
        ),
        ("gridfs.open-copy", at_once(move |args| open_copy(&opening, args))),
    ]
}
