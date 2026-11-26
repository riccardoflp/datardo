//! Ported from `src/features/playground/save.ts`
//! Feature: playground.save
//!
//! Writes the script to its file; a playground that has none yet, and **Save as…**, ask where with the system's save
//! dialog. Datardo then remembers the connection and the database of the file's path, so that it opens on them again
//! (`playground.open-file`). Saving runs nothing and sends nothing to the deployment.

use super::open_file::file_name;
use super::plans::common::{app_plan, app_step};
use super::text::save as text;
use super::types::{PlaygroundTab, has_unsaved_changes, json_object, playground_of, start_args, started_tab};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::feature::{
    Answers, Context, Decided, FileAction, FileContent, FileStep, OperationFeature, Outcome, ReadFeature, ReadRequest,
    ReadStart, Reply, Step, need_read, refuse,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The read of the file to save to, with the system's save dialog: the path, or null when it was closed.
pub const FILE_READ_ID: &str = "playground.save:file";

/// The extension a playground is saved with.
pub const PLAYGROUND_EXTENSION: &str = ".mongodb.js";

/// The first reply when it is a text, else `null`.
fn text_or_null(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(text)) => Json::String(text),
        _ => Json::Null,
    })
}

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let name = json_object(Some(args)).and_then(|args| args.get("name")).filter(|name| !name.is_null());
    Ok(ReadStart::Request(ReadRequest::App {
        action: "playground.choose-file".to_owned(),
        args: json!({
            "mode": "save",
            "title": text::DIALOG,
            "name": name.cloned().unwrap_or_else(|| Json::String(String::new())),
            "filters": [{ "name": text::FILTER, "extensions": ["mongodb.js"] }],
        }),
    }))
}

/// The system's save dialog, titled **Save playground**, offering a name and the filter **Playgrounds**.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: text_or_null, after: None };

/// The read that tries the file before it is written: null when it can be written, or why it cannot.
pub const WRITABLE_READ_ID: &str = "playground.save:writable";

fn writable_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.writable".to_owned(), args: args.clone() }))
}

/// `playground.save:writable`: an app read that opens the file for writing without changing it.
pub const WRITABLE_READ: ReadFeature =
    ReadFeature { id: WRITABLE_READ_ID, request: writable_request, parse: text_or_null, after: None };

/// A path whose name was typed without an extension gets `.mongodb.js`: `report` is saved as `report.mongodb.js`.
#[must_use]
pub fn with_extension(path: &str) -> String {
    if file_name(path).contains('.') { path.to_owned() } else { format!("{path}{PLAYGROUND_EXTENSION}") }
}

/// The name the dialog offers: the file's own name, or `Playground 1.mongodb.js`.
#[must_use]
pub fn offered_name(tab: &PlaygroundTab<'_>) -> String {
    match tab.file {
        None => format!("{}{PLAYGROUND_EXTENSION}", tab.title),
        Some(file) => file_name(file).to_owned(),
    }
}

/// `write <path>`: the text of the editor as UTF-8, with the line endings it has.
#[must_use]
pub fn write_step(path: &str, script: &str) -> FileStep {
    FileStep {
        text: step_text(StepToWrite::File { action: FileAction::Write, path }, None),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent { writer: "playground.text".to_owned(), args: json!({ "text": script }) }),
    }
}

/// *Could not save <file>: <error>*, which the writer of the file step gives when the file cannot be written.
#[must_use]
pub fn save_failed_message(path: &str, error: &str) -> String {
    text::failed(file_name(path), error)
}

/// Whether **Save as…** was asked: `args` `as`, or `args.as` true.
fn asked(answers: &Answers) -> bool {
    answers.get("args").and_then(Json::as_str) == Some("as") || start_args(answers).get("as") == Some(&Json::Bool(true))
}

/// Feature: playground.save — `write <path>`, then `remember the connection and the database of <path>`. A playground
/// without a file, and **Save as…** (`args` `as`), ask for the file first; a dialog closed saves nothing. The file is
/// tried first: one that cannot be written is refused with why (`/save-failed`), and nothing is written.
///
/// # Errors
/// Never: the plan is decided from the state and the answers.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let tab = started_tab(context, &start_args(answers));
    let playground = tab.and_then(|tab| playground_of(&context.state, tab.id()));
    let title = if asked(answers) { text::TITLE_AS } else { text::TITLE };
    let (Some(tab), Some(playground)) = (tab, playground) else {
        return Ok(app_plan(title, Vec::new(), text::CANNOT_UNDO, Vec::new()));
    };
    let save_as = asked(answers) || tab.file.is_none();
    if !save_as && !has_unsaved_changes(playground) {
        return Ok(app_plan(title, Vec::new(), text::CANNOT_UNDO, Vec::new()));
    }
    let chosen =
        if save_as { answers.get("file").cloned() } else { tab.file.map(|file| Json::String(file.to_owned())) };
    let Some(chosen) = chosen else {
        return Ok(need_read("file", FILE_READ_ID, json!({ "name": offered_name(&tab) })));
    };
    let Some(chosen) = chosen.as_str() else {
        return Ok(app_plan(title, Vec::new(), text::CANNOT_UNDO, Vec::new()));
    };
    let path = with_extension(chosen);
    let Some(writable) = answers.get("writable") else {
        return Ok(need_read("writable", WRITABLE_READ_ID, json!({ "path": path })));
    };
    if let Some(error) = writable.as_str() {
        // The text stays in the tab, with its dot; a close or a quit that asked for the save stops here.
        return Ok(refuse("playground.save/save-failed", save_failed_message(&path, error)));
    }
    let remember = app_step(
        text::remember(&path),
        "playground.remember",
        json!({
            "tab": tab.id(),
            "path": path,
            "connection": tab.connection,
            "database": playground.default_database,
            "text": playground.text,
        }),
    );
    Ok(app_plan(title, vec![Step::File(write_step(&path, &playground.text)), remember], text::CANNOT_UNDO, Vec::new()))
}

/// playground.save.
pub const SAVE: OperationFeature = OperationFeature { id: "playground.save", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::playground::testing::{
        Setup, answers, args_of, context_of, local, plan_of, playground_file_tab_of, playground_of, state_of,
        with_playground,
    };
    use datardo_shared::state::{AppState, Record};

    const SAVED: &str = "C:/work/report.mongodb.js";

    fn on_file(text: &str, saved_text: &str) -> AppState {
        let mut playground = playground_of(text);
        saved_text.clone_into(&mut playground.saved_text);
        let mut playgrounds = Record::new();
        playgrounds.insert("t1", playground);
        state_of(Setup {
            tabs: vec![playground_file_tab_of("t1", "report.mongodb.js", &local(), SAVED)],
            playgrounds,
            ..Setup::default()
        })
    }

    fn context(state: AppState) -> Context {
        context_of("playground.save", state)
    }

    mod playground_save {
        use super::*;

        #[test]
        fn asks_for_the_file_of_a_playground_that_has_none_offering_playground_1_mongodb_js() {
            assert_json(
                &plan(&context(with_playground("a = 1")), &Answers::new()).unwrap(),
                &json!({
                    "kind": "read",
                    "need": { "key": "file", "read": "playground.save:file", "args": { "name": "Playground 1.mongodb.js" } },
                }),
            );
        }

        #[test]
        fn saves_report_as_report_mongodb_js_then_remembers_its_connection_and_database() {
            let found = plan_of(
                plan(
                    &context(with_playground("a = 1")),
                    &answers(json!({ "file": "C:/work/report", "writable": null })),
                )
                .unwrap(),
            );
            let texts: Vec<&str> = found.steps.iter().map(Step::text).collect();
            assert_eq!(texts.len(), 2);
            assert!(texts[0].contains("C:/work/report.mongodb.js"));
            assert_eq!(texts[1], "remember the connection and the database of C:/work/report.mongodb.js");
            assert_match(
                &found.steps[0],
                &json!({
                    "kind": "file",
                    "action": "write",
                    "path": "C:/work/report.mongodb.js",
                    "content": { "writer": "playground.text", "args": { "text": "a = 1" } },
                }),
            );
            assert_json(
                &args_of(&found, "playground.remember"),
                &json!({
                    "tab": "t1",
                    "path": "C:/work/report.mongodb.js",
                    "connection": local().saved.id,
                    "database": "shop",
                    "text": "a = 1",
                }),
            );
            assert_json(&found.danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn writes_a_playground_with_a_file_without_a_question() {
            let found =
                plan_of(plan(&context(on_file("a = 2", "a = 1")), &answers(json!({ "writable": null }))).unwrap());
            assert_match(&found.steps[0], &json!({ "kind": "file", "path": SAVED }));
        }

        #[test]
        fn does_nothing_for_a_file_without_changes() {
            assert!(plan_of(plan(&context(on_file("a = 1", "a = 1")), &Answers::new()).unwrap()).steps.is_empty());
        }

        #[test]
        fn asks_for_a_second_file_with_save_as_offering_the_file_s_own_name() {
            assert_json(
                &plan(&context(on_file("a = 1", "a = 1")), &answers(json!({ "args": "as" }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": { "key": "file", "read": "playground.save:file", "args": { "name": "report.mongodb.js" } },
                }),
            );
            let found = plan_of(
                plan(
                    &context(on_file("a = 1", "a = 1")),
                    &answers(json!({ "args": "as", "file": "C:/w/copy.js", "writable": null })),
                )
                .unwrap(),
            );
            assert_eq!(found.title, "Save playground as…");
            assert_match(&found.steps[0], &json!({ "path": "C:/w/copy.js" }));
        }

        #[test]
        fn saves_nothing_when_the_dialog_is_closed() {
            let found = plan_of(plan(&context(with_playground("a = 1")), &answers(json!({ "file": null }))).unwrap());
            assert!(found.steps.is_empty());
        }

        #[test]
        fn tries_the_file_before_it_writes_it_and_refuses_one_that_cannot_be_written_with_why_writing_nothing() {
            assert_json(
                &plan(&context(on_file("a = 2", "a = 1")), &Answers::new()).unwrap(),
                &json!({
                    "kind": "read",
                    "need": { "key": "writable", "read": "playground.save:writable", "args": { "path": SAVED } },
                }),
            );
            assert_json(
                &plan(
                    &context(on_file("a = 2", "a = 1")),
                    &answers(json!({ "writable": "EACCES: permission denied" })),
                )
                .unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "playground.save/save-failed",
                    "message": "Could not save report.mongodb.js: EACCES: permission denied",
                }),
            );
        }

        #[test]
        fn keeps_an_extension_that_was_typed_and_says_why_a_save_failed() {
            assert_eq!(with_extension("C:/w/report.js"), "C:/w/report.js");
            assert_eq!(with_extension("C:/w.d/report"), "C:/w.d/report.mongodb.js");
            assert_eq!(
                save_failed_message("C:/w/report.mongodb.js", "EACCES"),
                "Could not save report.mongodb.js: EACCES"
            );
        }
    }
}
