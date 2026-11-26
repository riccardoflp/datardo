//! Ported from `src/features/key/import.ts`
//! Feature: key.import
//!
//! Creates the keys of a file that `key.export` wrote, in the database of the tab. The file is read through
//! `key.import-parse`, which refuses any command an export would not have written, before anything is sent.

use super::import_parse::{ImportedFile, ImportedKey, imported_keys};
use super::scan::scan_call;
use super::text;
use super::types::{
    KeysPlace, UndoNote, database_at, database_name, fields_of, hex_of, keys_kept, name_text, names_of_hex, needs,
    notify_success, place_of, read_only_message, refresh_after, text_at, undo_note, words, write_step,
};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, EngineStep, NO_DANGER, OnFailure, Outcome, Plan, ReadFeature, ReadRequest,
    ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// The identifier of the read of the file: the system's open dialog, then its text.
pub const FILE_READ_ID: &str = "key.import:file";

/// The identifier of the read that says which keys of the file exist already.
pub const EXISTS_READ_ID: &str = "key.import:exists";

/// What to do with a key of the file that exists already.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum WhenExisting {
    Skip,
    Replace,
    Stop,
}

/// The file read: its path, its name and its text.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ImportFile {
    /// Its full path.
    pub path: String,
    /// Its name.
    pub name: String,
    /// Its text.
    pub text: String,
}

/// What the answer `file` holds: nothing yet, the dialog closed (`null`), or the file.
enum FileAnswer {
    Missing,
    Closed,
    File(ImportFile),
}

fn file_of(value: Option<&Json>) -> FileAnswer {
    if value == Some(&Json::Null) {
        return FileAnswer::Closed;
    }
    let fields = fields_of(value);
    match (text_at(fields, "path"), text_at(fields, "text")) {
        (Some(path), Some(text)) => FileAnswer::File(ImportFile {
            path: path.to_owned(),
            name: text_at(fields, "name").unwrap_or(path).to_owned(),
            text: text.to_owned(),
        }),
        _ => FileAnswer::Missing,
    }
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

fn existing_question() -> Outcome {
    ask(Question {
        title: text::import::EXISTING.to_owned(),
        text: None,
        button: text::import::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "existing".to_owned(),
            label: text::import::EXISTING.to_owned(),
            choices: vec![
                choice("skip", text::import::SKIP),
                choice("replace", text::import::REPLACE),
                choice("stop", text::import::STOP),
            ],
            default: Some("skip".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The steps of one key: `UNLINK <key>` first when it replaces one, then its lines; a line refused unlinks the key.
#[must_use]
pub fn key_steps(place: &KeysPlace, key: &ImportedKey, replaces: bool) -> Vec<EngineStep> {
    let mut command = words(&["UNLINK"]);
    command.push(key.name.clone());
    let unlink = write_step(place, command, None);
    let mut steps = if replaces { vec![unlink.clone()] } else { vec![] };
    steps.extend(key.commands.iter().map(|command| {
        let mut step = write_step(place, command.words.clone(), None);
        step.on_failure = Some(OnFailure::Instead { steps: vec![Step::Engine(unlink.clone())], codes: None });
        step
    }));
    steps
}

/// The keys imported, how many exist already, what is done with them, and those replaced (in hexadecimal).
struct Chosen {
    imported: Vec<ImportedKey>,
    existing: usize,
    policy: WhenExisting,
    replaced: HashSet<String>,
}

#[allow(clippy::cast_precision_loss)]
fn import_danger(place: &KeysPlace, file: &ImportFile, chosen: &Chosen, note: &UndoNote) -> Danger {
    let replacing = chosen.policy == WhenExisting::Replace;
    let fresh = (chosen.imported.len() - if replacing { chosen.existing } else { 0 }) as f64;
    let existing = chosen.existing as f64;
    let detail = if chosen.existing == 0 {
        text::import::all_new(fresh)
    } else if replacing {
        text::import::new_and_replaced(fresh, existing)
    } else {
        text::import::new_and_skipped(fresh, existing)
    };
    let total = (chosen.imported.len() + if chosen.policy == WhenExisting::Skip { chosen.existing } else { 0 }) as f64;
    let question =
        text::import::question(total, &file.name, &database_name(place.database), &place.connection.saved.name);
    let confirmation = format!("{question}\n{detail} {}", note.line);
    if replacing && chosen.existing > 0 && !note.recorded {
        Danger::Destructive {
            text: confirmation,
            button: text::import::BUTTON.to_owned(),
            name: chosen.existing.to_string(),
        }
    } else {
        Danger::Confirm { text: confirmation, button: text::import::BUTTON.to_owned() }
    }
}

#[allow(clippy::cast_precision_loss)]
fn import_plan(context: &Context, place: &KeysPlace, file: &ImportFile, chosen: &Chosen) -> Decided<Outcome> {
    let note = undo_note(context, place, chosen.imported.len())?;
    let database = database_name(place.database);
    let imported = chosen.imported.len() as f64;
    let done = if chosen.policy == WhenExisting::Skip && chosen.existing > 0 {
        text::import::done_skipped(imported, &database, chosen.existing as f64)
    } else {
        text::import::done(imported, &database)
    };
    let names: Vec<_> = chosen.imported.iter().map(|key| key.name.clone()).collect();
    Ok(run(Plan {
        title: text::import::title(&file.name),
        steps: chosen
            .imported
            .iter()
            .flat_map(|key| key_steps(place, key, chosen.replaced.contains(&hex_of(key.name.as_slice()))))
            .map(Step::Engine)
            .collect(),
        danger: if chosen.imported.is_empty() { NO_DANGER } else { import_danger(place, file, chosen, &note) },
        touches: None,
        undo: if note.recorded { keys_kept(place.database, &names) } else { Undo::Cannot { cannot: note.line } },
        publishes: false,
        after: vec![notify_success(done, vec![]), refresh_after(place)],
    }))
}

fn policy_of(value: Option<&Json>) -> Option<WhenExisting> {
    match value.and_then(Json::as_str) {
        Some("skip") => Some(WhenExisting::Skip),
        Some("replace") => Some(WhenExisting::Replace),
        Some("stop") => Some(WhenExisting::Stop),
        _ => None,
    }
}

/// Feature: key.import — the file, **When a key already exists**, `EXISTS` for each key, then the confirmation and the
/// lines of each key imported, in the order of the file.
///
/// # Errors
/// When it was not started on a database of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place =
        place_of(context, answers).ok_or_else(|| needs("key.import needs a database of a Redis connection."))?;
    if place.connection.saved.read_only {
        return Ok(refuse("key.import/read-only", read_only_message(&place)));
    }
    let file = match file_of(answers.get("file")) {
        FileAnswer::Missing => return Ok(need_read("file", FILE_READ_ID, json!({ "mode": "open" }))),
        FileAnswer::Closed => {
            return Ok(run(Plan {
                title: text::import::title(""),
                steps: vec![],
                danger: NO_DANGER,
                touches: None,
                undo: Undo::Cannot { cannot: text::undo::NOTHING.to_owned() },
                publishes: false,
                after: vec![],
            }));
        }
        FileAnswer::File(file) => file,
    };
    let keys = match imported_keys(&file.text) {
        ImportedFile::Error { message, .. } => return Ok(refuse("key.import/invalid-file", message)),
        ImportedFile::Keys { keys } => keys,
    };
    if keys.is_empty() {
        return Ok(refuse("key.import/empty", text::import::EMPTY));
    }
    let Some(policy) = policy_of(answers.get("existing")) else {
        return Ok(existing_question());
    };
    let Some(exists) = answers.get("exists").and_then(Json::as_array) else {
        return Ok(need_read(
            "exists",
            EXISTS_READ_ID,
            json!({
                "connection": place.connection_id().as_str(),
                "database": place.database,
                "keys": keys.iter().map(|key| hex_of(key.name.as_slice())).collect::<Vec<_>>(),
            }),
        ));
    };
    let does_exist = |index: usize| exists.get(index) == Some(&Json::Bool(true));
    let first = keys.iter().enumerate().find(|(index, _)| does_exist(*index)).map(|(_, key)| key);
    if let Some(first) = first.filter(|_| policy == WhenExisting::Stop) {
        return Ok(refuse(
            "key.import/exists",
            text::import::stopped(&name_text(first.name.as_slice()), &database_name(place.database)),
        ));
    }
    let existing: Vec<&ImportedKey> =
        keys.iter().enumerate().filter(|(index, _)| does_exist(*index)).map(|(_, key)| key).collect();
    let replaced: HashSet<String> = if policy == WhenExisting::Replace {
        existing.iter().map(|key| hex_of(key.name.as_slice())).collect()
    } else {
        HashSet::new()
    };
    let existing = existing.len();
    let imported = if policy == WhenExisting::Skip {
        keys.into_iter().enumerate().filter(|(index, _)| !does_exist(*index)).map(|(_, key)| key).collect()
    } else {
        keys
    };
    import_plan(context, &place, &file, &Chosen { imported, existing, policy, replaced })
}

/// The message when the server refuses a line: *Imported 40 of 1,832 keys, then at line 212: <error>*, and, for a
/// `RESTORE` refused for its payload, that the key was exported from a newer or a different server.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn failed_text(imported: usize, total: usize, line: usize, error: &str) -> String {
    let payload = regress::Regex::with_flags("payload", "iu").is_ok_and(|said| said.find(error).is_some());
    format!(
        "{}{}",
        text::import::failed_at(imported as f64, total as f64, line as f64, error),
        if payload { text::import::NEWER_SERVER } else { "" }
    )
}

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "key.read-file".to_owned(), args: args.clone() }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// `key.import:file`: the system's open dialog and the text of the file, an app read `key.read-file` that answers
/// `{ path, name, text }`; null when it was closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

fn exists_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = fields_of(Some(args));
    let connection = ConnectionId::from(text_at(fields, "connection").unwrap_or(""));
    let database = database_at(fields, "database").unwrap_or(0);
    let requests = names_of_hex(fields.get("keys"))
        .into_iter()
        .map(|name| {
            let mut command = words(&["EXISTS"]);
            command.push(name);
            scan_call(&connection, database, command)
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

#[allow(clippy::float_cmp)]
fn exists_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Array(
        replies
            .iter()
            .map(|reply| Json::Bool(matches!(reply, Reply::Redis(reply) if reply.number() == Some(1.0))))
            .collect(),
    ))
}

/// `key.import:exists`: `EXISTS <key>` for each key of the file, in its order.
pub const EXISTS_READ: ReadFeature =
    ReadFeature { id: EXISTS_READ_ID, request: exists_request, parse: exists_parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::testing::{
        EXAMPLE_FILE, answers, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_database,
        on_database_of, plan_of, recorded_replies, sent, undo_names,
    };

    fn context() -> Context {
        key_context("key.import", on_database(0))
    }

    fn file() -> Json {
        json!({
            "path": "C:\\exports\\cache-local-db0.redis",
            "name": "cache-local-db0.redis",
            "text": format!("{EXAMPLE_FILE}\n"),
        })
    }

    fn file_with(text: &str) -> Json {
        let mut file = file();
        if let Some(fields) = file.as_object_mut() {
            fields.insert("text".to_owned(), Json::from(text));
        }
        file
    }

    const EXAMPLE_NAMES: [&str; 5] = ["session:1", "user:7", "queue:mail", "board", "events"];

    fn example_hexes() -> Vec<String> {
        EXAMPLE_NAMES.iter().map(|each| hex_of(name(each).as_slice())).collect()
    }

    const NONE_EXISTS: [bool; 5] = [false; 5];
    const USER_EXISTS: [bool; 5] = [false, true, false, false, false];

    mod key_import {
        use super::*;

        #[test]
        fn asks_import_5_keys_from_into_db0_of_cache_local_and_sends_the_six_lines_of_the_example() {
            assert_json(
                &plan(&context(), &Answers::new()).unwrap(),
                &json!({ "kind": "read", "need": { "key": "file", "read": "key.import:file", "args": { "mode": "open" } } }),
            );
            assert_match(
                &plan(&context(), &answers(json!({ "file": file() }))).unwrap(),
                &json!({ "kind": "ask", "question": { "title": "When a key already exists" } }),
            );
            assert_json(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "skip" }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "exists",
                        "read": "key.import:exists",
                        "args": { "connection": "c-cache", "database": 0, "keys": example_hexes() },
                    },
                }),
            );
            let imported =
                plan(&context(), &answers(json!({ "file": file(), "existing": "skip", "exists": NONE_EXISTS })))
                    .unwrap();
            assert_json(
                &plan_of(&imported).danger,
                &json!({
                    "kind": "confirm",
                    "text": "Import 5 keys from cache-local-db0.redis into db0 of Cache local?\n5 are new. It can be undone from the Undo history.",
                    "button": "Import",
                }),
            );
            assert_eq!(
                plan_of(&imported).steps.iter().map(Step::text).collect::<Vec<_>>(),
                EXAMPLE_FILE.split('\n').collect::<Vec<_>>()
            );
        }

        #[test]
        fn reads_exists_of_each_key_and_what_the_server_answered() {
            let asked = exists_request(
                &context(),
                &json!({ "connection": "c-cache", "database": 0, "keys": [hex_of(b"orders:42")] }),
            )
            .unwrap();
            assert_eq!(sent(&asked), ["EXISTS orders:42"]);
            let replies: Vec<Reply> = recorded_replies("exists-taken")
                .into_iter()
                .chain(recorded_replies("exists-free"))
                .map(Reply::Redis)
                .collect();
            assert_json(&(EXISTS_READ.parse)(&replies, &Json::Null).unwrap(), &json!([true, false]));
        }

        #[test]
        fn skips_user_7_when_it_exists_and_skip_it_is_chosen_and_says_1_skipped() {
            let imported = plan_of(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "skip", "exists": USER_EXISTS })))
                    .unwrap(),
            );
            assert!(!imported.steps.iter().any(|step| step.text().contains("user:7")));
            assert_match(
                &imported.after[0],
                &json!({ "text": "Imported 4 keys into db0; 1 skipped because they exist." }),
            );
        }

        #[test]
        fn sends_unlink_user_7_before_hset_user_7_with_replace_it() {
            let steps = commands_of(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "replace", "exists": USER_EXISTS })))
                    .unwrap(),
            );
            let unlink = steps.iter().position(|step| step == "UNLINK user:7").unwrap();
            assert_eq!(
                Some(unlink + 1),
                steps.iter().position(|step| step == "HSET user:7 name Ada Lovelace visits 12")
            );
        }

        #[test]
        fn sends_nothing_with_stop_and_says_nothing_imported_the_key_user_7_already_exists_in_db0() {
            assert_json(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "stop", "exists": USER_EXISTS })))
                    .unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.import/exists",
                    "message": "Nothing imported: the key user:7 already exists in db0.",
                }),
            );
        }

        #[test]
        fn refuses_a_file_with_the_line_flushall_before_anything_is_sent() {
            let refused = plan(&context(), &answers(json!({ "file": file_with("SET a 1\nFLUSHALL\n") }))).unwrap();
            assert_match(&refused, &json!({ "kind": "refuse", "code": "key.import/invalid-file" }));
            let Outcome::Refuse { message, .. } = refused else { panic!("not refused") };
            assert!(message.starts_with("Line 2: ") && message.ends_with("found FLUSHALL."), "{message}");
            assert_json(
                &plan(&context(), &answers(json!({ "file": file_with("# nothing\n") }))).unwrap(),
                &json!({ "kind": "refuse", "code": "key.import/empty", "message": "The file has no keys." }),
            );
        }

        #[test]
        fn keeps_the_keys_it_imports_for_the_undo_so_the_undo_deletes_those_created_and_puts_back_those_replaced() {
            let imported = plan_of(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "replace", "exists": USER_EXISTS })))
                    .unwrap(),
            );
            assert_json(
                &imported.undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&example_hexes()) } }),
            );
        }

        #[test]
        fn cannot_be_undone_with_12_000_new_keys() {
            let many: Vec<String> = (0..12_000).map(|index| format!("SET k{index} v")).collect();
            let imported = plan_of(
                &plan(
                    &context(),
                    &answers(json!({ "file": file_with(&many.join("\n")), "existing": "skip", "exists": vec![false; 12_000] })),
                )
                .unwrap(),
            );
            let Danger::Confirm { text, .. } = &imported.danger else { panic!("not confirmed") };
            assert!(text.contains("This can't be undone: the undo history keeps operations of up to 10,000 keys."));
        }

        #[test]
        fn unlinks_the_key_of_a_line_the_server_refuses_so_the_keys_before_it_stay_and_that_key_does_not() {
            let steps = plan_of(
                &plan(&context(), &answers(json!({ "file": file(), "existing": "skip", "exists": NONE_EXISTS })))
                    .unwrap(),
            )
            .steps;
            let hset = steps.iter().find(|step| step.text().starts_with("HSET user:7"));
            assert_match(
                &hset.and_then(Step::on_failure),
                &json!({ "kind": "instead", "steps": [{ "text": "UNLINK user:7" }] }),
            );
            assert_eq!(
                failed_text(40, 1832, 212, "ERR DUMP payload version or checksum are wrong"),
                "Imported 40 of 1,832 keys, then at line 212: ERR DUMP payload version or checksum are wrong: this key was exported from a newer or a different server."
            );
        }

        #[test]
        fn asks_the_number_of_keys_replaced_to_be_typed_when_they_cannot_be_put_back() {
            let many: Vec<String> = (0..10_001).map(|index| format!("SET k{index} v")).collect();
            let mut exists = vec![false; 10_001];
            exists[0] = true;
            let imported = plan_of(
                &plan(
                    &context(),
                    &answers(json!({ "file": file_with(&many.join("\n")), "existing": "replace", "exists": exists })),
                )
                .unwrap(),
            );
            assert_match(&imported.danger, &json!({ "kind": "destructive", "name": "1" }));
        }

        #[test]
        fn has_no_import_keys_on_a_read_only_connection_and_refuses_there() {
            let read_only = cache_read_only();
            let context =
                key_context_in("key.import", on_database_of(0, &read_only), connected(&read_only, "7.4.1", vec![]));
            assert_match(&plan(&context, &Answers::new()).unwrap(), &json!({ "code": "key.import/read-only" }));
        }
    }
}
