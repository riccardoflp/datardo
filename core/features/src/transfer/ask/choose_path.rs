//! Ported from `src/features/transfer/ask/choose-path.ts`
//! The system's dialogs of a file or a folder that an export, an import, a backup and a restore ask with, as app reads
//! the main process answers (`transfer.choose-path`, `backup.choose-path`): the path chosen, or `null` when the dialog
//! was closed. Each dialog starts in the folder last chosen in its area. And the steps of **Open** and **Reveal** in a
//! notification: the file in the system's application for it, or in the system's file manager.

use datardo_shared::feature::{AppStep, Danger, Decided, Plan, ReadRequest, ReadStart, Reply, Undo};
use datardo_shared::json::{Json, to_json};
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What a dialog chooses.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum PathMode {
    Save,
    Open,
    Folder,
}

/// A filter of a dialog: its name and the extensions it shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PathFilter {
    /// Its name.
    pub name: String,
    /// The extensions, without their dot.
    pub extensions: Vec<String>,
}

/// What a dialog is: save, open or folder, its title and button, the name it proposes, its filters.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PathDialog {
    /// Save, open or folder.
    pub mode: PathMode,
    /// Its title.
    pub title: String,
    /// Its button.
    pub button: String,
    /// The name a save dialog proposes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its filters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<PathFilter>>,
}

/// A dialog as the arguments of its read.
#[must_use]
pub fn dialog_args(dialog: &PathDialog) -> Json {
    to_json(dialog)
}

/// The request of a read that shows a dialog through the app action `action` (`transfer.choose-path`), with the
/// dialog's arguments. The TypeScript's `pathRead(id, action)` makes a whole Read; a Read of the Rust core is made of
/// plain functions, so each area writes its own, whose `request` calls this and whose `parse` is [`path_parse`].
#[must_use]
pub fn path_request(action: &str, args: &Json) -> ReadStart {
    ReadStart::Request(ReadRequest::App { action: action.to_owned(), args: args.clone() })
}

/// The path chosen in a dialog, or `null`.
///
/// # Errors
/// Never: a reply that is not a path is `null`.
pub fn path_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(path)) if !path.is_empty() => Json::String(path),
        _ => Json::Null,
    })
}

/// The answer of a dialog.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ChosenPath {
    /// The path chosen.
    Path(String),
    /// The dialog was closed (`null`).
    Closed,
    /// The dialog was not shown yet (`undefined`).
    NotShown,
}

/// The answer of a dialog: the path, closed when it was, not shown before it was.
#[must_use]
pub fn chosen_path(answer: Option<&Json>) -> ChosenPath {
    match answer {
        Some(Json::Null) => ChosenPath::Closed,
        Some(Json::String(text)) if !js_trim(text).is_empty() => ChosenPath::Path(js_trim(text).to_owned()),
        _ => ChosenPath::NotShown,
    }
}

/// A plan that does nothing: a dialog closed ends the feature there.
#[must_use]
pub fn nothing(title: &str, cannot: &str) -> Plan {
    Plan {
        title: title.to_owned(),
        steps: Vec::new(),
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// What a step does with a path.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathAction {
    /// **Open**: in the system's application for it.
    Open,
    /// **Reveal**: in the system's file manager.
    Reveal,
}

/// The step of **Open** (`transfer.open-path`) or **Reveal** (`transfer.reveal-path`) of a file or a folder.
#[must_use]
pub fn path_step(what: PathAction, path: &str) -> AppStep {
    match what {
        PathAction::Open => AppStep {
            text: format!("open {path}"),
            on_failure: None,
            group: None,
            action: "transfer.open-path".to_owned(),
            args: json!({ "path": path }),
        },
        PathAction::Reveal => AppStep {
            text: format!("reveal {path}"),
            on_failure: None,
            group: None,
            action: "transfer.reveal-path".to_owned(),
            args: json!({ "path": path }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_dialog_as_the_arguments_of_its_read() {
        let dialog = PathDialog {
            mode: PathMode::Save,
            title: "Export orders".into(),
            button: "Export".into(),
            name: Some("orders.json".into()),
            filters: Some(vec![PathFilter { name: "JSON".into(), extensions: vec!["json".into()] }]),
        };
        assert_eq!(
            dialog_args(&dialog),
            json!({
                "mode": "save",
                "title": "Export orders",
                "button": "Export",
                "name": "orders.json",
                "filters": [{ "name": "JSON", "extensions": ["json"] }],
            })
        );
        let plain = PathDialog { name: None, filters: None, mode: PathMode::Folder, ..dialog };
        assert_eq!(dialog_args(&plain), json!({ "mode": "folder", "title": "Export orders", "button": "Export" }));
    }

    #[test]
    fn gives_the_path_chosen_or_null() {
        let path = path_parse(&[Reply::App(json!("/tmp/a.json"))], &Json::Null);
        assert_eq!(path, Ok(json!("/tmp/a.json")));
        assert_eq!(path_parse(&[Reply::App(json!(""))], &Json::Null), Ok(Json::Null));
        assert_eq!(path_parse(&[], &Json::Null), Ok(Json::Null));
        assert_eq!(chosen_path(Some(&json!(" /a "))), ChosenPath::Path("/a".into()));
        assert_eq!(chosen_path(Some(&Json::Null)), ChosenPath::Closed);
        assert_eq!(chosen_path(Some(&json!("  "))), ChosenPath::NotShown);
        assert_eq!(chosen_path(None), ChosenPath::NotShown);
    }

    #[test]
    fn opens_and_reveals_a_path() {
        let step = path_step(PathAction::Reveal, "/tmp/a.json");
        assert_eq!(
            to_json(&datardo_shared::feature::Step::App(step)),
            json!({ "kind": "app", "text": "reveal /tmp/a.json", "action": "transfer.reveal-path", "args": { "path": "/tmp/a.json" } })
        );
        assert_eq!(path_step(PathAction::Open, "/a").action, "transfer.open-path");
    }
}
