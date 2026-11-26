//! Ported from `src/features/playground/open-file.ts`
//! Feature: playground.open-file
//!
//! Opens a file of mongosh code as a playground, with the connection and the database it had the last time. They are
//! kept in Datardo's data by the file's path, never in the file. Opening a file runs nothing of it. Ported from the
//! README's section **Desktop app** of Mongoster and `src/playground/playground.ts` (`TARGETS_KEY`, `setTarget`).

use super::open::CONNECTION_DATABASE;
use super::plans::common::{app_plan, app_step, mongo_connection, mongo_connections};
use super::target::{TargetChoice, TargetFeature, chosen_target, refuse_no_connection};
use super::text::open_file as text;
use super::types::{json_object, playground_of, start_args, text_argument};
use crate::tab::activate::activation_steps;
use crate::tab::open::same_tab;
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, OperationFeature, Outcome, ReadFeature, ReadRequest, ReadStart, Reply,
    need_read, refuse,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A file over 5 MB is not opened as a playground (Datardo's choice).
pub const LARGEST_FILE: u64 = 5 * 1024 * 1024;

/// The read of the file to open, with the system's open dialog: the path, or null when it was closed.
pub const FILE_READ_ID: &str = "playground.open-file:file";

/// The read of the file's text, as UTF-8.
pub const TEXT_READ_ID: &str = "playground.open-file:text";

/// The read of the connection and the database Datardo remembers for a path.
pub const REMEMBERED_READ_ID: &str = "playground.open-file:remembered";

/// The extensions of the filter **Playgrounds** of the open dialog.
pub const OPEN_EXTENSIONS: [&str; 2] = ["mongodb.js", "js"];

/// What the read of a file answers.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileText {
    /// Its text.
    Text {
        /// The text.
        text: String,
    },
    /// No file at the path.
    Missing,
    /// Over [`LARGEST_FILE`].
    TooLarge,
    /// Not UTF-8.
    NotText,
    /// It could not be read.
    Failed {
        /// Why.
        error: String,
    },
}

/// The file's name, from its path: `report.mongodb.js`.
#[must_use]
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The bytes of a file as text, when they are UTF-8 (a byte order mark is left out); `None` otherwise. As
/// `new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })` reads them.
#[must_use]
pub fn decoded_text(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(text).to_owned())
}

/// The first reply when it is a text, else `null`.
fn text_or_null(replies: &[Reply]) -> Json {
    match replies.first().map(Reply::to_json) {
        Some(Json::String(text)) => Json::String(text),
        _ => Json::Null,
    }
}

fn file_request(_context: &Context, _args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App {
        action: "playground.choose-file".to_owned(),
        args: json!({
            "mode": "open",
            "title": text::DIALOG,
            "filters": [
                { "name": text::FILTER, "extensions": OPEN_EXTENSIONS },
                { "name": text::ALL_FILES, "extensions": ["*"] },
            ],
        }),
    }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(text_or_null(replies))
}

/// The system's open dialog, titled **Open playground**, with the filters **Playgrounds** and **All files**.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

fn text_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.read-file".to_owned(), args: args.clone() }))
}

/// The first reply as it is; `null` when there is none.
fn first_reply(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// The file's text: the main process refuses a file over [`LARGEST_FILE`] before reading it.
pub const TEXT_READ: ReadFeature =
    ReadFeature { id: TEXT_READ_ID, request: text_request, parse: first_reply, after: None };

fn remembered_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.remembered".to_owned(), args: args.clone() }))
}

/// The connection and the database remembered for a path, or null.
pub const REMEMBERED_READ: ReadFeature =
    ReadFeature { id: REMEMBERED_READ_ID, request: remembered_request, parse: first_reply, after: None };

fn refusal_of(found: &FileText, path: &str) -> Option<Outcome> {
    let file = file_name(path);
    match found {
        FileText::Text { .. } => None,
        FileText::Missing => Some(refuse("playground.open-file/no-file", text::no_file(path))),
        FileText::TooLarge => Some(refuse("playground.open-file/too-large", text::too_large(file))),
        FileText::NotText => Some(refuse("playground.open-file/not-text", text::not_text(file))),
        FileText::Failed { error } => Some(refuse("playground.open-file/open-failed", text::open_failed(file, error))),
    }
}

/// The database of the active tab, when it shows one, for a file Datardo never opened.
fn active_database(state: &AppState) -> Option<&str> {
    let active = active_tab_of(&state.tabs)?;
    match &active.shows {
        TabShows::Collection { database, .. } | TabShows::Document { database, .. } => Some(database),
        TabShows::Page { database, .. } => database.as_deref(),
        TabShows::Playground { .. } => {
            playground_of(state, &active.id).map(|playground| playground.default_database.as_str())
        }
        TabShows::App { .. } | TabShows::Keys { .. } | TabShows::Key { .. } | TabShows::Console { .. } => None,
    }
}

/// The connection and the database a file opens on, when Datardo can tell them without asking.
struct KnownTarget {
    connection: ConnectionId,
    database: String,
}

/// The connection and the database it opens on, when Datardo can tell them without asking.
fn known_target(state: &AppState, remembered: Option<&Json>) -> Option<KnownTarget> {
    let kept = json_object(remembered);
    let kept_connection = mongo_connection(
        state,
        Some(kept.and_then(|kept| kept.get("connection")).and_then(Json::as_str).unwrap_or("")),
    );
    let kept_database = kept.and_then(|kept| kept.get("database")).and_then(Json::as_str);
    if let (Some(connection), Some(database)) = (kept_connection, kept_database) {
        return Some(KnownTarget { connection: connection.saved.id.clone(), database: database.to_owned() });
    }
    let current = mongo_connection(state, state.nav.current.as_ref().map(ConnectionId::as_str))?;
    Some(KnownTarget {
        connection: current.saved.id.clone(),
        database: active_database(state).unwrap_or(CONNECTION_DATABASE).to_owned(),
    })
}

/// What the read of the text answered: the answer, or `None` for an answer that is not one (nothing is opened).
///
/// # Errors
/// For `null`, as the TypeScript threw reading its `kind`.
fn found_of(found: &Json) -> Decided<Option<FileText>> {
    if found.is_null() {
        return Err(Failure::new("Cannot read properties of null (reading 'kind')"));
    }
    Ok(serde_json::from_value(found.clone()).ok())
}

/// Feature: playground.open-file — the file (`args.path`, or the system's dialog), its text, and the connection and
/// database remembered for it, or asked; then `open the playground <path>`, an app step. A file already open in a tab
/// makes that tab active instead.
///
/// # Errors
/// When the answer of a read is not what the read gives.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    if mongo_connections(state).is_empty() {
        return Ok(refuse_no_connection(TargetFeature::OpenFile));
    }
    let args = start_args(answers);
    let path = match text_argument(&args, "path") {
        Some(path) => Json::String(path.to_owned()),
        None => match answers.get("file") {
            None => return Ok(need_read("file", FILE_READ_ID, Json::Null)),
            Some(file) => file.clone(),
        },
    };
    let Some(path) = path.as_str() else {
        return Ok(app_plan(text::TITLE, Vec::new(), text::CANNOT_UNDO, Vec::new()));
    };
    // A saved playground is the same tab by its path alone, whatever its connection (`tab.same-target`).
    let shows =
        TabShows::Playground { connection: ConnectionId::from(""), title: String::new(), file: Some(path.to_owned()) };
    if let Some(open) = same_tab(state, &shows) {
        let steps =
            if state.tabs.active.as_ref() == Some(&open.id) { Vec::new() } else { activation_steps(state, open) };
        return Ok(app_plan(text::TITLE, steps, text::CANNOT_UNDO, Vec::new()));
    }
    let Some(found) = answers.get("text") else {
        return Ok(need_read("text", TEXT_READ_ID, json!({ "path": path, "largest": LARGEST_FILE })));
    };
    let found = found_of(found)?;
    if let Some(refusal) = found.as_ref().and_then(|found| refusal_of(found, path)) {
        return Ok(refusal);
    }
    let Some(FileText::Text { text: script }) = found else {
        return Ok(app_plan(text::TITLE, Vec::new(), text::CANNOT_UNDO, Vec::new()));
    };
    if !answers.contains_key("remembered") {
        return Ok(need_read("remembered", REMEMBERED_READ_ID, json!({ "path": path })));
    }
    let target = match known_target(state, answers.get("remembered")) {
        Some(target) => target,
        None => match chosen_target(state, answers, None, TargetFeature::OpenFile)? {
            TargetChoice::Outcome(outcome) => return Ok(outcome),
            TargetChoice::Chosen { connection, database } => {
                KnownTarget { connection: connection.saved.id.clone(), database }
            }
        },
    };
    let step = app_step(
        text::step(path),
        "playground.open",
        json!({
            "connection": target.connection,
            "database": target.database,
            "file": path,
            "title": file_name(path),
            "text": script,
            "caret": "start",
        }),
    );
    Ok(app_plan(text::TITLE, vec![step], text::CANNOT_UNDO, Vec::new()))
}

/// playground.open-file.
pub const OPEN_FILE: OperationFeature = OperationFeature { id: "playground.open-file", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::playground::testing::{
        Setup, answers, args_of, cache, context_of, local, plan_of, playground_file_tab_of, playground_of,
        playground_tab_of, production, question_of, state_of,
    };
    use datardo_shared::feature::Step;
    use datardo_shared::ids::TabId;
    use datardo_shared::state::Record;

    const PATH: &str = "C:/work/report.mongodb.js";

    fn found_text() -> Json {
        json!({ "kind": "text", "text": "db.dropDatabase()" })
    }

    fn context(state: AppState) -> Context {
        context_of("playground.open-file", state)
    }

    fn with_current(mut state: AppState, connection: &datardo_shared::connection::ConnectionView) -> AppState {
        state.nav.current = Some(connection.saved.id.clone());
        state
    }

    mod playground_open_file {
        use super::*;

        #[test]
        fn asks_for_the_file_then_reads_its_text_and_what_datardo_remembers_of_it() {
            let state = state_of(Setup::default());
            assert_json(
                &plan(&context(state.clone()), &Answers::new()).unwrap(),
                &json!({ "kind": "read", "need": { "key": "file", "read": "playground.open-file:file", "args": null } }),
            );
            assert_json(
                &plan(&context(state.clone()), &answers(json!({ "file": PATH }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "text",
                        "read": "playground.open-file:text",
                        "args": { "path": PATH, "largest": 5 * 1024 * 1024 },
                    },
                }),
            );
            assert_json(
                &plan(&context(state), &answers(json!({ "file": PATH, "text": found_text() }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": { "key": "remembered", "read": "playground.open-file:remembered", "args": { "path": PATH } },
                }),
            );
        }

        #[test]
        fn opens_a_file_again_on_the_connection_and_database_it_had_without_a_question() {
            let found = plan_of(
                plan(
                    &context(state_of(Setup::default())),
                    &answers(json!({
                        "file": PATH,
                        "text": found_text(),
                        "remembered": { "connection": production().saved.id, "database": "shop" },
                    })),
                )
                .unwrap(),
            );
            assert_eq!(found.steps[0].text(), format!("open the playground {PATH}"));
            assert_json(
                &args_of(&found, "playground.open"),
                &json!({
                    "connection": production().saved.id,
                    "database": "shop",
                    "file": PATH,
                    "title": "report.mongodb.js",
                    "text": "db.dropDatabase()",
                    "caret": "start",
                }),
            );
        }

        #[test]
        fn opens_a_file_never_opened_on_the_current_connection_with_the_database_of_the_active_tab_else_test() {
            let asked = answers(json!({ "file": PATH, "text": found_text(), "remembered": null }));
            let on_test = plan_of(plan(&context(with_current(state_of(Setup::default()), &local())), &asked).unwrap());
            assert_match(
                &args_of(&on_test, "playground.open"),
                &json!({ "connection": local().saved.id, "database": "test" }),
            );
            let mut archive = playground_of("");
            archive.default_database = "archive".to_owned();
            let mut playgrounds = Record::new();
            playgrounds.insert("t1", archive);
            let with_tab = with_current(
                state_of(Setup {
                    tabs: vec![playground_tab_of("t1", "Playground 1", &local())],
                    playgrounds,
                    ..Setup::default()
                }),
                &local(),
            );
            assert_match(
                &args_of(&plan_of(plan(&context(with_tab), &asked).unwrap()), "playground.open"),
                &json!({ "database": "archive" }),
            );
        }

        #[test]
        fn asks_for_the_connection_with_a_redis_connection_current_or_a_remembered_one_removed() {
            let state = with_current(state_of(Setup { saved: vec![local(), cache()], ..Setup::default() }), &cache());
            let asked = answers(json!({ "file": PATH, "text": found_text(), "remembered": null }));
            assert_eq!(question_of(plan(&context(state.clone()), &asked).unwrap()).title, "Playground connection");
            let removed = answers(json!({
                "file": PATH,
                "text": found_text(),
                "remembered": { "connection": "c-gone", "database": "shop" },
            }));
            assert_eq!(question_of(plan(&context(state), &removed).unwrap()).title, "Playground connection");
        }

        #[test]
        fn opens_nothing_when_the_dialog_is_closed() {
            let found = plan_of(plan(&context(state_of(Setup::default())), &answers(json!({ "file": null }))).unwrap());
            assert!(found.steps.is_empty());
        }

        #[test]
        fn makes_the_tab_of_a_file_already_open_active_instead_of_opening_it_twice() {
            let state = state_of(Setup {
                tabs: vec![
                    playground_tab_of("t1", "Playground 1", &local()),
                    playground_file_tab_of("t2", "report.mongodb.js", &local(), PATH),
                ],
                active: Some(TabId::from("t1")),
                ..Setup::default()
            });
            let found = plan_of(plan(&context(state), &answers(json!({ "file": PATH }))).unwrap());
            assert!(
                !found.steps.iter().any(|each| matches!(each, Step::App(step) if step.action == "playground.open"))
            );
            assert!(!found.steps.is_empty());
        }

        #[test]
        fn refuses_a_file_that_is_missing_too_large_not_text_or_cannot_be_read() {
            let refusal = |found: Json| {
                plan(&context(state_of(Setup::default())), &answers(json!({ "file": PATH, "text": found }))).unwrap()
            };
            assert_json(
                &refusal(json!({ "kind": "missing" })),
                &json!({
                    "kind": "refuse",
                    "code": "playground.open-file/no-file",
                    "message": format!("The file {PATH} doesn't exist."),
                }),
            );
            assert_json(
                &refusal(json!({ "kind": "too-large" })),
                &json!({
                    "kind": "refuse",
                    "code": "playground.open-file/too-large",
                    "message": "report.mongodb.js is too large to open as a playground (over 5 MB).",
                }),
            );
            assert_match(&refusal(json!({ "kind": "not-text" })), &json!({ "code": "playground.open-file/not-text" }));
            assert_match(
                &refusal(json!({ "kind": "failed", "error": "EBUSY" })),
                &json!({ "code": "playground.open-file/open-failed", "message": "Could not open report.mongodb.js: EBUSY" }),
            );
        }

        #[test]
        fn refuses_with_no_mongodb_connection_saved() {
            let state = state_of(Setup { saved: vec![cache()], connected: Vec::new(), ..Setup::default() });
            assert_match(
                &plan(&context(state), &Answers::new()).unwrap(),
                &json!({ "code": "playground.open-file/no-connection" }),
            );
        }

        #[test]
        fn reads_utf_8_text_only_and_names_the_file_by_its_path() {
            assert_eq!(decoded_text("é".as_bytes()).as_deref(), Some("é"));
            assert_eq!(decoded_text(&[0xff, 0xfe, 0x00]), None);
            assert_eq!(file_name("C:\\work\\a.js"), "a.js");
            let args = json!({ "path": PATH, "largest": 1 });
            let ReadStart::Request(request) = (TEXT_READ.request)(&context(state_of(Setup::default())), &args).unwrap()
            else {
                panic!("Expected a request");
            };
            assert_json(&request, &json!({ "kind": "app", "action": "playground.read-file", "args": args }));
        }
    }
}
