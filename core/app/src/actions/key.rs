//! Ported from `src/main/actions/key.ts`
//!
//! The actions of the keys area: the scans of `key_scans.rs` (`key.scan-all`, `key.unlink-scanned`) through the
//! connections' clients, and the system's dialogs of the file of an export and of an import.

use super::{action, fields};
use crate::files::io_thrown;
use crate::key_scans::{redis_sender, scan_all, unlink_scanned_on};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use serde_json::json;
use std::sync::Arc;

/// The largest file `key.import` reads, in bytes (Datardo's choice; R14.4).
pub const LARGEST_IMPORT: u64 = 512 * 1024 * 1024;

fn filter(name: &str, extensions: &[&str]) -> Filter {
    Filter { name: name.to_owned(), extensions: extensions.iter().map(|each| (*each).to_owned()).collect() }
}

/// `key.choose-file` `{ mode: 'save', name }`: the system's save dialog for an export; the path, or null.
fn choose_file(services: &Arc<Services>) -> AppAction {
    let services = Arc::clone(services);
    action(move |args, _cancel, _progress| {
        let services = Arc::clone(&services);
        async move {
            let name = fields(&args).get("name").and_then(Json::as_str).unwrap_or("keys.redis").to_owned();
            let mut dialog = FileDialog::new(Choosing::SaveFile, "Export keys");
            dialog.button = Some("Export".to_owned());
            dialog.default_path =
                Some(services.shell.home().map_or_else(|| name.clone().into(), |home| home.join(&name)));
            dialog.filters = vec![filter("Redis commands", &["redis"])];
            let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
            Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
        }
    })
}

/// `key.read-file` `{ mode: 'open' }`: the system's open dialog for an import; `{ path, name, text }`, or null.
fn read_keys_file(services: &Arc<Services>) -> AppAction {
    let services = Arc::clone(services);
    action(move |_args, _cancel, _progress| {
        let services = Arc::clone(&services);
        async move {
            let mut dialog = FileDialog::new(Choosing::OpenFile, "Import keys");
            dialog.button = Some("Import".to_owned());
            dialog.filters = vec![filter("Redis commands", &["redis", "txt"]), filter("All files", &["*"])];
            let Some(path) = services.shell.choose(dialog).await else {
                return Ok(Json::Null);
            };
            let size = tokio::fs::metadata(&path).await.map_err(|error| io_thrown(&error))?.len();
            if size > LARGEST_IMPORT {
                return Err(Thrown::message("The file is larger than 512 MB: Datardo does not import it."));
            }
            let bytes = tokio::fs::read(&path).await.map_err(|error| io_thrown(&error))?;
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            Ok(json!({
                "path": path.to_string_lossy(),
                "name": name,
                "text": String::from_utf8_lossy(&bytes),
            }))
        }
    })
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let scanning = Arc::clone(services);
    let unlinking = Arc::clone(services);
    vec![
        (
            "key.scan-all",
            action(move |args, cancel, _| {
                let send = redis_sender(&scanning);
                async move { scan_all(&send, &args, &cancel).await }
            }),
        ),
        ("key.unlink-scanned", action(move |args, cancel, _| unlink_scanned_on(Arc::clone(&unlinking), args, cancel))),
        ("key.choose-file", choose_file(services)),
        ("key.read-file", read_keys_file(services)),
    ]
}
