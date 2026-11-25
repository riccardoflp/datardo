//! Ported from `src/features/connection/move-to-folder.ts`
//! Feature: connection.move-to-folder — groups connections in folders, on the Home page and in the connection
//! switcher. A folder exists only while a connection is in it.

use super::text::organize_text;
use super::types::{app_step, arguments_of, folders_in_use, nothing_to_do, plan_that_cannot_undo, target_or_current};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step, ask};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// The value of **New folder…** in a list of folders.
pub const NEW_FOLDER_CHOICE: &str = "new-folder";

/// The value of **No folder** in a list of folders.
pub const NO_FOLDER_CHOICE: &str = "no-folder";

/// The value of a folder in a list of folders: never one of the two above.
#[must_use]
pub fn folder_choice(folder: &str) -> String {
    format!("folder:{folder}")
}

/// The folder of a value of a list of folders, or `None` for another value.
#[must_use]
pub fn folder_of_choice(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).and_then(|value| value.strip_prefix("folder:"))
}

/// The question of **New folder…**: a name, which is not empty.
#[must_use]
pub fn new_folder_question(key: &str) -> Question {
    Question {
        title: organize_text::NEW_FOLDER_TITLE.to_owned(),
        text: None,
        button: organize_text::MOVE.to_owned(),
        fields: vec![Field::Text(TextField {
            key: key.to_owned(),
            label: organize_text::FOLDER_NAME.to_owned(),
            default: None,
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::NotEmpty { message: organize_text::ENTER_A_NAME.to_owned() }]),
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn choice(value: String, label: &str) -> Choice {
    Choice { value, label: label.to_owned(), description: None, color: None, element: None }
}

fn which_folder(connection: &ConnectionView, folders: &[String]) -> Outcome {
    let mut choices: Vec<Choice> = folders
        .iter()
        .filter(|each| Some(*each) != connection.saved.folder.as_ref())
        .map(|folder| choice(folder_choice(folder), folder))
        .collect();
    choices.push(choice(NEW_FOLDER_CHOICE.to_owned(), organize_text::NEW_FOLDER));
    if connection.saved.folder.is_some() {
        choices.push(choice(NO_FOLDER_CHOICE.to_owned(), organize_text::NO_FOLDER));
    }
    ask(Question {
        title: organize_text::move_title(&connection.saved.name),
        text: None,
        button: organize_text::MOVE.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "folder".to_owned(),
            label: organize_text::move_title(&connection.saved.name),
            choices,
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The folder chosen, or the question to ask.
enum Chosen {
    /// A folder's name, or `None` for no folder.
    Folder(Option<String>),
    /// The question to ask first.
    Ask(Outcome),
}

fn chosen(connection: &ConnectionView, answers: &Answers, folders: &[String]) -> Chosen {
    if let Some(given) = arguments_of(answers).get("folder").and_then(Json::as_str) {
        let given = js_trim(given);
        return Chosen::Folder((!given.is_empty()).then(|| given.to_owned()));
    }
    let Some(picked) = answers.get("folder") else {
        return Chosen::Ask(which_folder(connection, folders));
    };
    match picked.as_str() {
        Some(NO_FOLDER_CHOICE) => Chosen::Folder(None),
        Some(NEW_FOLDER_CHOICE) => match answers.get("folderName").and_then(Json::as_str) {
            Some(typed) => Chosen::Folder(Some(js_trim(typed).to_owned())),
            None => Chosen::Ask(ask(new_folder_question("folderName"))),
        },
        _ => Chosen::Folder(folder_of_choice(Some(picked)).map(str::to_owned)),
    }
}

/// Feature: connection.move-to-folder — `move <name> to the folder <folder>`, or `move <name> out of its folder`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do("Move to folder", organize_text::CANNOT_UNDO_MOVE));
    };
    let folder = match chosen(connection, answers, &folders_in_use(&context.state)) {
        Chosen::Ask(question) => return Ok(question),
        Chosen::Folder(folder) => folder,
    };
    let title = organize_text::move_title(&connection.saved.name);
    if folder == connection.saved.folder || folder.as_deref() == Some("") {
        return Ok(nothing_to_do(&title, organize_text::CANNOT_UNDO_MOVE));
    }
    let text = match &folder {
        None => organize_text::move_out(&connection.saved.name),
        Some(folder) => organize_text::move_to(&connection.saved.name, folder),
    };
    let step = app_step("connection.set-folder", json!({ "connection": connection.saved.id, "folder": folder }), text);
    Ok(plan_that_cannot_undo(title, vec![Step::App(step)], NO_DANGER, organize_text::CANNOT_UNDO_MOVE))
}

/// Feature: connection.move-to-folder.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.move-to-folder", plan };

#[cfg(test)]
mod connection_move_to_folder {
    use super::*;
    use crate::connection::testing::{
        answers, assert_match, context_of, decided, mongo_connection, on, plan_of, question_of, redis_connection,
        state_of,
    };
    use serde_json::{Value, json};

    fn work() -> ConnectionView {
        mongo_connection(&json!({ "folder": "Work" }))
    }

    fn context(saved: &[ConnectionView]) -> Context {
        context_of("connection.move-to-folder", state_of(saved), on(&work()))
    }

    fn both() -> Context {
        context(&[work(), redis_connection(&json!({ "folder": "Clients" }))])
    }

    fn outcome(context: &Context, given: Value) -> Value {
        decided(plan(context, &answers(given)))
    }

    #[test]
    fn does_not_offer_the_current_folder_and_offers_no_folder_to_a_connection_in_one() {
        let labels: Vec<Value> = question_of(&outcome(&both(), json!({})))["fields"][0]["choices"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|each| each["label"].clone())
            .collect();
        assert_eq!(labels, [json!("Clients"), json!("New folder…"), json!("No folder")]);
    }

    #[test]
    fn moves_into_a_folder_in_use_of_either_engine() {
        assert_match(
            &plan_of(&outcome(&both(), json!({ "folder": "folder:Clients" })))["steps"][0],
            &json!({ "args": { "connection": "c-local", "folder": "Clients" }, "text": "move Local to the folder Clients" }),
        );
    }

    #[test]
    fn asks_the_name_of_a_new_folder_one_with_the_name_of_a_folder_in_use_moves_into_it() {
        assert_match(
            &question_of(&outcome(&both(), json!({ "folder": "new-folder" })))["fields"][0],
            &json!({ "key": "folderName", "rules": [{ "kind": "not-empty", "message": "Enter a name" }] }),
        );
        assert_match(
            &plan_of(&outcome(&both(), json!({ "folder": "new-folder", "folderName": " Clients " })))["steps"][0],
            &json!({ "args": { "folder": "Clients" } }),
        );
    }

    #[test]
    fn moves_out_of_its_folder_with_no_folder() {
        assert_match(
            &plan_of(&outcome(&context(&[work()]), json!({ "folder": "no-folder" })))["steps"][0],
            &json!({ "args": { "folder": null }, "text": "move Local out of its folder" }),
        );
    }
}
