//! Ported from `src/main/actions/table.ts`
//!
//! The actions of the table area the runner carries out for app steps and app reads: remembering the columns of a
//! collection (`table.expand`, `table.collapse`, `table.arrange-columns`), in the app's state and in
//! `state/<connection id>.json`; the formatting rules, in `formatting.json` (`table.add-format-rule`,
//! `table.edit-format-rule`, `table.edit-field-rule`, `table.move-format-rule`, `table.import-formatting`,
//! `table.toggle-formatting`, `connection.remove`); and the system's dialogs of **Export formatting…** and **Import
//! formatting…** (`table.choose-formatting-file`, `table.read-formatting-file`).

use super::{action, at_once, text};
use crate::formatting::{
    forget_connection_formatting, save_collection_rules, set_formatting_hidden, set_formatting_off,
};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog, Filter};
use crate::table::save_columns;
use datardo_features::table::formatting_file::LARGEST_FORMATTING_FILE;
use datardo_features::table::parts::formatting_text::{export_file, import_file};
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

/// `table.choose-formatting-file` `{ name }`: the system's save dialog **Export formatting**, in the user's home folder
/// with the name given; the path, or null when it was closed. The system asks before replacing a file.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let name = text(&args, "name").unwrap_or("formatting.datardo-formatting.json");
    let mut dialog = FileDialog::new(Choosing::SaveFile, export_file::TITLE);
    dialog.button = Some(export_file::BUTTON.to_owned());
    dialog.default_path = Some(services.shell.home().map_or_else(|| PathBuf::from(name), |home| home.join(name)));
    dialog.filters = vec![Filter { name: export_file::KIND.to_owned(), extensions: vec!["json".to_owned()] }];
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// The file chosen, read: `{ name, text }`; `{ tooLarge: true }` past 1 MB, which is not read; `{ error }` when it
/// cannot be read.
async fn read_file(path: PathBuf) -> Json {
    let read = async {
        let size = tokio::fs::metadata(&path).await?.len();
        if usize::try_from(size).map_or(true, |size| size > LARGEST_FORMATTING_FILE) {
            return Ok(json!({ "tooLarge": true }));
        }
        let bytes = tokio::fs::read(&path).await?;
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Ok::<Json, std::io::Error>(json!({ "name": name, "text": String::from_utf8_lossy(&bytes) }))
    };
    read.await.unwrap_or_else(|error| json!({ "error": error.to_string() }))
}

/// `table.read-formatting-file`: the system's open dialog **Import formatting**, then the file chosen read; null when
/// the dialog was closed.
async fn read_chosen_file(services: Arc<Services>) -> Result<Json, Thrown> {
    let mut dialog = FileDialog::new(Choosing::OpenFile, import_file::TITLE);
    dialog.button = Some(import_file::BUTTON.to_owned());
    dialog.filters = vec![
        Filter { name: import_file::KIND.to_owned(), extensions: vec!["json".to_owned()] },
        Filter { name: import_file::ALL_FILES.to_owned(), extensions: vec!["*".to_owned()] },
    ];
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    match chosen {
        None => Ok(Json::Null),
        Some(path) => Ok(read_file(path).await),
    }
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Arc<Services>, &Json) -> Result<(), Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args).map(|()| Json::Null))
    };
    let choosing = Arc::clone(services);
    let reading = Arc::clone(services);
    vec![
        ("table.save-columns", with(save_columns)),
        ("table.save-formatting", with(|services, args| save_collection_rules(services, args))),
        ("table.set-formatting-off", with(|services, args| set_formatting_off(services, args))),
        (
            "table.set-formatting-hidden",
            with(|services, args| {
                set_formatting_hidden(services, args);
                Ok(())
            }),
        ),
        ("table.forget-formatting", with(|services, args| forget_connection_formatting(services, args))),
        ("table.choose-formatting-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))),
        ("table.read-formatting-file", action(move |_, _, _| read_chosen_file(Arc::clone(&reading)))),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_formatting_file_read {
        use super::*;

        #[tokio::test]
        async fn is_its_name_and_text_or_too_large_or_an_error() {
            let folder = tempfile::tempdir().unwrap();
            let small = folder.path().join("rules.datardo-formatting.json");
            std::fs::write(&small, "{\"version\":1}").unwrap();
            assert_eq!(
                read_file(small).await,
                json!({ "name": "rules.datardo-formatting.json", "text": "{\"version\":1}" })
            );
            let large = folder.path().join("large.json");
            std::fs::write(&large, vec![b' '; LARGEST_FORMATTING_FILE + 1]).unwrap();
            assert_eq!(read_file(large).await, json!({ "tooLarge": true }));
            let missing = read_file(folder.path().join("missing.json")).await;
            assert!(missing["error"].is_string());
        }
    }
}
