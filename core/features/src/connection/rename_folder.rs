//! Ported from `src/features/connection/rename-folder.ts`
//! Feature: connection.rename-folder — gives a folder another name, for every connection in it. Started from the menu
//! of a folder, with the folder in its arguments.

use super::text::organize_text;
use super::types::{app_step, arguments_of, folders_in_use, nothing_to_do, plan_that_cannot_undo};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step, ask};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// The folder a feature of the menu of a folder was started on, from its arguments.
#[must_use]
pub fn folder_of(answers: &Answers) -> Option<&str> {
    arguments_of(answers).get("folder").and_then(Json::as_str).filter(|folder| !folder.is_empty())
}

/// Feature: connection.rename-folder — asks the new name, then `rename the folder <folder> to <new name>`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let folders = folders_in_use(&context.state);
    let Some(folder) = folder_of(answers).filter(|folder| folders.iter().any(|each| each == folder)) else {
        return Ok(nothing_to_do("Rename folder", organize_text::CANNOT_UNDO_RENAME));
    };
    let Some(typed) = answers.get("name").and_then(Json::as_str) else {
        return Ok(ask(Question {
            title: organize_text::rename_title(folder),
            text: None,
            button: organize_text::RENAME.to_owned(),
            fields: vec![Field::Text(TextField {
                key: "name".to_owned(),
                label: organize_text::FOLDER_NAME.to_owned(),
                default: Some(folder.to_owned()),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![
                    TextRule::NotEmpty { message: organize_text::ENTER_A_NAME.to_owned() },
                    TextRule::NotOneOf {
                        values: folders.iter().filter(|each| *each != folder).cloned().collect(),
                        message: organize_text::FOLDER_EXISTS.to_owned(),
                    },
                ]),
            })],
            element: None,
            about: None,
            key: None,
        }));
    };
    let name = js_trim(typed);
    let title = organize_text::rename_title(folder);
    if name == folder || name.is_empty() || folders.iter().any(|each| each == name) {
        return Ok(nothing_to_do(&title, organize_text::CANNOT_UNDO_RENAME));
    }
    let step = app_step(
        "connection.rename-folder",
        json!({ "folder": folder, "name": name }),
        organize_text::rename_folder(folder, name),
    );
    Ok(plan_that_cannot_undo(title, vec![Step::App(step)], NO_DANGER, organize_text::CANNOT_UNDO_RENAME))
}

/// Feature: connection.rename-folder.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.rename-folder", plan };

#[cfg(test)]
mod connection_rename_folder {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_json, assert_match, decided, mongo_connection, plan_of, question_of,
        redis_connection, state_of,
    };
    use serde_json::{Value, json};

    fn outcome(name: Option<&str>) -> Value {
        let state = state_of(&[
            mongo_connection(&json!({ "folder": "Work" })),
            redis_connection(&json!({ "folder": "Clients" })),
        ]);
        let mut given = json!({ "args": { "folder": "Work" } });
        if let (Some(name), Some(fields)) = (name, given.as_object_mut()) {
            fields.insert("name".to_owned(), json!(name));
        }
        decided(plan(&app_context("connection.rename-folder", state), &answers(given)))
    }

    #[test]
    fn moves_every_connection_of_the_folder_to_the_trimmed_name() {
        assert_match(
            &plan_of(&outcome(Some("  Office ")))["steps"][0],
            &json!({ "action": "connection.rename-folder", "args": { "folder": "Work", "name": "Office" } }),
        );
    }

    #[test]
    fn changes_nothing_for_the_same_name() {
        assert_json(&plan_of(&outcome(Some("Work")))["steps"], &json!([]));
    }

    #[test]
    fn refuses_the_name_of_another_folder_with_this_folder_already_exists() {
        let field = question_of(&outcome(None))["fields"][0].clone();
        assert_match(&field, &json!({ "default": "Work" }));
        let rule = json!({ "kind": "not-one-of", "values": ["Clients"], "message": "This folder already exists" });
        assert!(field["rules"].as_array().is_some_and(|rules| rules.contains(&rule)), "{field}");
        assert_json(&plan_of(&outcome(Some("Clients")))["steps"], &json!([]));
    }
}
