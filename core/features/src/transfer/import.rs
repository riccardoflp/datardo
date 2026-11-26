//! Ported from `src/features/transfer/import.ts`
//! Feature: transfer.import
//!
//! Inserts the documents of a JSON, JSON Lines or CSV file, or of a file in mongosh syntax, into a collection, in
//! batches of 1,000, recorded in the undo history as one operation that keeps the `_id`s of the inserted documents.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use crate::task::types::nothing_to_do;
use crate::transfer::ask::choose_path::{
    ChosenPath, PathDialog, PathFilter, PathMode, chosen_path, dialog_args, nothing, path_parse, path_request,
};
use crate::transfer::generate_values::new_object_ids;
use crate::transfer::import_files::{LARGEST_IMPORT, parse_import};
use crate::transfer::text::{counted, import_text as text};
use crate::transfer::types::{BATCH_SIZE, Fed, FedMethod, JsonDocument, Namespace, fed_step, insert_undo};
use crate::tree::types::{is_object, text_arg};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo,
    need_read, refuse, run,
};
use datardo_shared::feed::{DocumentsFeed, FedWork};
use datardo_shared::js::utf16_length;
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde_json::json;

/// The name of a file, without its folder.
#[must_use]
pub fn file_name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The documents, each without `_id` given a new `ObjectId`, so that the undo can delete it.
#[must_use]
pub fn with_ids(documents: &[JsonDocument], ids: &[Json]) -> Vec<JsonDocument> {
    let mut next = 0;
    documents
        .iter()
        .map(|document| {
            if document.contains_key("_id") {
                return document.clone();
            }
            let id = ids.get(next).cloned().unwrap_or(Json::Null);
            next += 1;
            let mut with_id = JsonDocument::new();
            with_id.insert("_id".to_owned(), id);
            for (key, value) in datardo_shared::js::js_entries(document) {
                with_id.insert(key.clone(), value.clone());
            }
            with_id
        })
        .collect()
}

/// The batches of an import: `insertMany([<1,000 documents>], { ordered: false })` each, the documents fed to the
/// runner (`DocumentsFeed` of kind `documents`), so that a document refused, its `_id` already there, is counted and
/// the next ones are still inserted, and so that the status line says *1,000 of 2,500*.
fn batches(on: &Namespace, documents: &[JsonDocument], context: &Context, file: &str) -> Vec<Step> {
    documents
        .chunks(BATCH_SIZE)
        .enumerate()
        .map(|(number, batch)| {
            let first = number * BATCH_SIZE;
            let last = first + batch.len();
            let from =
                format!("documents {}–{} of {file}", group_thousands((first + 1) as f64), group_thousands(last as f64));
            let feed = DocumentsFeed::Documents { documents: batch.iter().cloned().map(Json::Object).collect() };
            let fed = Fed {
                method: FedMethod::InsertMany,
                options: json!({ "ordered": false }).as_object().cloned().unwrap_or_default(),
                from,
                feed,
            };
            let work = FedWork {
                title: text::progress_title(file),
                total: Some(documents.len() as u64),
                unit: Some(String::new()),
                before: Some(first as u64),
            };
            Step::Engine(fed_step(on, fed, &context.target, Some(work)))
        })
        .collect()
}

/// The read file: its text, or why it could not be read; `None` when the answer is neither.
fn read_file(value: Option<&Json>) -> Option<(Option<&str>, Option<&str>)> {
    let value = value.filter(|value| is_object(value))?;
    let text = value.get("text").and_then(Json::as_str);
    let error = value.get("error").and_then(Json::as_str);
    if text.is_none() && error.is_none() { None } else { Some((text, error)) }
}

/// Whether the collection is a view, from the database's contents.
fn is_view(contents: &Json, collection: &str) -> bool {
    let entries = if is_object(contents) { contents.get("entries").and_then(Json::as_array) } else { None };
    entries.is_some_and(|entries| {
        entries.iter().any(|entry| {
            is_object(entry)
                && entry.get("name").and_then(Json::as_str) == Some(collection)
                && entry.get("kind").and_then(Json::as_str) == Some("view")
        })
    })
}

/// The system's open dialog of an import.
fn ask_file(namespace: &str) -> Outcome {
    let filters = vec![
        PathFilter {
            name: text::FILTER.to_owned(),
            extensions: ["json", "jsonl", "ndjson", "csv"].map(str::to_owned).to_vec(),
        },
        PathFilter { name: text::ALL_FILES.to_owned(), extensions: vec!["*".to_owned()] },
    ];
    let dialog = PathDialog {
        mode: PathMode::Open,
        title: text::title(namespace),
        button: text::OPEN.to_owned(),
        name: None,
        filters: Some(filters),
    };
    need_read("file", FILE_DIALOG_ID, dialog_args(&dialog))
}

/// The documents of the file read, or its refusal: it cannot be read, or holds none.
fn parsed_of(text_read: Option<&str>, error: Option<&str>, file: &str) -> Result<Vec<JsonDocument>, Outcome> {
    let parsed = match error {
        Some(error) => Err(error.to_owned()),
        None => parse_import(text_read.unwrap_or_default(), file).map_err(|failure| failure.message),
    };
    match parsed {
        Err(message) => Err(refuse("transfer.import/unreadable", text::unreadable(file, &message))),
        Ok(parsed) if parsed.is_empty() => Err(refuse("transfer.import/empty", text::empty(file))),
        Ok(parsed) => Ok(parsed),
    }
}

/// Feature: transfer.import — on a collection: the file, read and parsed; then its documents in batches.
///
/// # Errors
/// When a setting of the undo history is not declared, which the schema rules out.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Target::Collection { connection: target_connection, database, collection } = &context.target else {
        return Ok(nothing_to_do(text::COMMAND.to_owned(), ""));
    };
    let namespace = format!("{database}.{collection}");
    let connection = match saved_connection(&context.state.connections, target_connection) {
        Some(connection) if !connection.saved.read_only => connection,
        _ => return Ok(refuse("transfer.import/read-only", text::read_only(&namespace))),
    };
    let Some(contents) = answers.get("contents") else {
        let args = json!({ "connection": target_connection, "database": database });
        return Ok(need_read("contents", "tree.list-collections", args));
    };
    if is_view(contents, collection) {
        return Ok(refuse("transfer.import/view", text::read_only(&namespace)));
    }
    let path = match chosen_path(answers.get("file")) {
        ChosenPath::NotShown => return Ok(ask_file(&namespace)),
        ChosenPath::Closed => return Ok(run(nothing(&text::undo_title(""), ""))),
        ChosenPath::Path(path) => path,
    };
    let Some((text_read, error)) = read_file(answers.get("read")) else {
        return Ok(need_read("read", "transfer.import:read", json!({ "path": path })));
    };
    let file = file_name_of(&path);
    let parsed = match parsed_of(text_read, error, file) {
        Ok(parsed) => parsed,
        Err(refusal) => return Ok(refusal),
    };
    let on =
        Namespace { connection: target_connection.clone(), database: database.clone(), collection: collection.clone() };
    let title = text::undo_title(file);
    let undo = insert_undo(context, connection, parsed.len(), &on, &title, None)?;
    let lacking = parsed.iter().filter(|document| !document.contains_key("_id")).count();
    let salt = format!("{path}\n{}", utf16_length(text_read.unwrap_or_default()));
    let documents = if matches!(undo, Undo::Keeps { .. }) {
        with_ids(&parsed, &new_object_ids(lacking, context.now, &salt))
    } else {
        parsed.clone()
    };
    let having = parsed.len() - lacking;
    let lines = [
        text::confirm(parsed.len() as f64, file, &namespace),
        if having > 0 { text::with_ids(having as f64) } else { text::NEW_IDS.to_owned() },
    ];
    Ok(run(Plan {
        title,
        steps: batches(&on, &documents, context, file),
        danger: Danger::Confirm { text: lines.join("\n"), button: text::BUTTON.to_owned() },
        touches: Some(counted(parsed.len() as f64, "document", None)),
        undo,
        publishes: false,
        after: vec![After::Refresh { connection: Some(target_connection.clone()) }],
    }))
}

/// The read of the open dialog of an import.
pub const FILE_DIALOG_ID: &str = "transfer.import:file";

fn file_dialog_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(path_request("transfer.choose-path", args))
}

/// `transfer.import:file` (`fileDialog`): the system's open dialog, which answers the path, or null when it was closed.
pub const FILE_DIALOG: ReadFeature =
    ReadFeature { id: FILE_DIALOG_ID, request: file_dialog_request, parse: path_parse, after: None };

fn file_read_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App {
        action: "transfer.read-file".to_owned(),
        args: json!({ "path": text_arg(args, "path", ""), "most": LARGEST_IMPORT }),
    }))
}

fn file_read_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    if let Some(Json::String(text)) = reply {
        return Ok(json!({ "text": text }));
    }
    let error = reply
        .as_ref()
        .filter(|reply| is_object(reply))
        .and_then(|reply| reply.get("error"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    Ok(json!({ "error": error.unwrap_or_else(|| text::not_read(&text_arg(args, "path", ""))) }))
}

/// `transfer.import:read` (`fileRead`): the text of the file at `args.path`, read by the main process up to
/// [`LARGEST_IMPORT`].
pub const FILE_READ: ReadFeature =
    ReadFeature { id: "transfer.import:read", request: file_read_request, parse: file_read_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::transfer::testing::{
        adding, connection_with, context_on, local, mongo_of, next, orders_on, plan_of, production, staging, state_with,
    };
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;

    const PATH: &str = "D:\\data\\orders.jsonl";

    fn contents() -> Json {
        json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "collection", "system": false }] })
    }

    fn lines(count: usize, with_ids: bool) -> String {
        (0..count)
            .map(
                |index| {
                    if with_ids { format!("{{\"_id\":{index},\"n\":{index}}}") } else { format!("{{\"n\":{index}}}") }
                },
            )
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn answers(more: &[(&str, Json)]) -> Answers {
        let mut answers = adding(&first_answers(Json::Null), more);
        answers.remove("args");
        answers
    }

    fn all_state() -> AppState {
        state_with(&[local(), production(), staging()], &[])
    }

    fn importing_with(answers: &Answers, state: AppState) -> Outcome {
        let on = if answers.get("on").and_then(Json::as_str) == Some("prod") { production() } else { local() };
        plan(&context_on(orders_on(&on), "transfer.import", state), answers).unwrap()
    }

    fn importing(answers: &Answers) -> Outcome {
        importing_with(answers, all_state())
    }

    fn reading(text: &str) -> Answers {
        answers(&[("contents", contents()), ("file", json!(PATH)), ("read", json!({ "text": text }))])
    }

    /// The documents a fed step of an import holds.
    fn documents_of(step: Option<&Step>) -> Vec<Json> {
        match step.and_then(datardo_shared::feed::fed_step) {
            Some((_, fed)) => match &fed.feed {
                DocumentsFeed::Documents { documents } => documents.clone(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    mod transfer_import {
        use super::*;

        #[test]
        fn inserts_2_500_documents_in_3_batches_of_insert_many_ordered_false() {
            let imported = plan_of(Ok(importing(&reading(&lines(2500, false)))));
            assert_eq!(imported.steps.len(), 3);
            let sizes: Vec<usize> = imported.steps.iter().map(|step| documents_of(Some(step)).len()).collect();
            assert_eq!(sizes, [1000, 1000, 500]);
            let request = mongo_of(imported.steps.first());
            assert_eq!((request.method.as_str(), request.collection.as_deref()), ("insertMany", Some("orders")));
            assert_eq!(request.arguments[1], json!({ "ordered": false }));
            let texts: Vec<&str> = imported.steps.iter().map(Step::text).collect();
            assert_eq!(
                texts,
                [
                    "db.orders.insertMany([<documents 1–1,000 of orders.jsonl>], { ordered: false })",
                    "db.orders.insertMany([<documents 1,001–2,000 of orders.jsonl>], { ordered: false })",
                    "db.orders.insertMany([<documents 2,001–2,500 of orders.jsonl>], { ordered: false })",
                ]
            );
            let works: Vec<Json> = imported.steps.iter().map(|step| to_json(step)["work"].clone()).collect();
            let expected: Vec<Json> = [0, 1000, 2000]
                .iter()
                .map(|before| json!({ "title": "Importing orders.jsonl", "total": 2500, "unit": "", "before": before }))
                .collect();
            assert_eq!(works, expected);
            assert!(!imported.publishes);
        }

        #[test]
        fn gives_each_document_without_id_a_new_object_id_while_the_undo_history_records_all_different() {
            let imported = plan_of(Ok(importing(&reading(&lines(3, false)))));
            let documents = documents_of(imported.steps.first());
            let firsts: Vec<&str> = documents
                .iter()
                .map(|document| document.as_object().unwrap().keys().next().unwrap().as_str())
                .collect();
            assert_eq!(firsts, ["_id", "_id", "_id"]);
            let ids: std::collections::HashSet<&str> =
                documents.iter().map(|document| document["_id"]["$oid"].as_str().unwrap()).collect();
            assert_eq!(ids.len(), 3);
            assert_eq!(
                to_json(&imported.undo),
                json!({ "keeps": {
                    "kind": "inserted",
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "title": "Import orders.jsonl",
                } })
            );
            assert_eq!(
                to_json(&imported.danger),
                json!({
                    "kind": "confirm",
                    "text": "Import 3 documents from orders.jsonl into shop.orders?\nNew _id values will be generated.",
                    "button": "Import",
                })
            );
        }

        #[test]
        fn says_how_many_have_an_id_those_already_there_are_skipped() {
            let imported = plan_of(Ok(importing(&reading(&lines(10, true)))));
            let Danger::Confirm { text, .. } = imported.danger else { panic!("Expected a confirmation") };
            assert!(text.contains("10 of them have an _id: documents whose _id already exists are skipped."));
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_on_a_view_before_any_dialog() {
            assert_eq!(
                to_json(&importing(&answers(&[("on", json!("prod"))]))),
                json!({ "kind": "refuse", "code": "transfer.import/read-only", "message": "shop.orders is read-only." })
            );
            let view = json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "view", "system": false }] });
            assert_eq!(
                to_json(&importing(&answers(&[("contents", view)]))),
                json!({ "kind": "refuse", "code": "transfer.import/view", "message": "shop.orders is read-only." })
            );
        }

        #[test]
        fn says_a_file_of_20_000_documents_cannot_be_undone() {
            let imported = plan_of(Ok(importing(&reading(&lines(20000, false)))));
            assert_eq!(
                to_json(&imported.undo),
                json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 10,000 documents." })
            );
        }

        #[test]
        fn keeps_the_documents_as_they_are_when_the_undo_history_is_off() {
            let quiet = state_with(&[connection_with("c-local", "Local", |each| each.saved.keeps_undo = false)], &[]);
            let imported = plan_of(Ok(importing_with(&reading(&lines(1, false)), quiet)));
            assert_eq!(documents_of(imported.steps.first()), [json!({ "n": { "$numberInt": "0" } })]);
            assert_eq!(
                to_json(&imported.undo),
                json!({ "cannot": "The undo history is off for this connection: this can't be undone." })
            );
        }

        #[test]
        fn says_an_empty_file_contains_no_documents_and_asks_nothing_more() {
            assert_eq!(
                to_json(&importing(&reading("  \n "))),
                json!({
                    "kind": "refuse",
                    "code": "transfer.import/empty",
                    "message": "orders.jsonl contains no documents.",
                })
            );
        }

        #[test]
        fn says_a_file_that_does_not_parse_and_one_that_cannot_be_read() {
            let Outcome::Refuse { code, message } = importing(&reading("{ \"a\": 1 }\n{ oops")) else {
                panic!("Expected a refusal");
            };
            assert_eq!(code.as_str(), "transfer.import/unreadable");
            assert!(message.starts_with("Can't import orders.jsonl: Line 2: "), "{message}");
            let denied = answers(&[
                ("contents", contents()),
                ("file", json!(PATH)),
                ("read", json!({ "error": "Access denied" })),
            ]);
            let Outcome::Refuse { message, .. } = importing(&denied) else { panic!("Expected a refusal") };
            assert_eq!(message, "Can't import orders.jsonl: Access denied");
        }

        #[test]
        fn asks_the_file_in_a_dialog_titled_import_into_database_collection_then_reads_it() {
            let Outcome::Read { need } = importing(&answers(&[("contents", contents())])) else {
                panic!("Expected a read");
            };
            assert_eq!(
                to_json(&need),
                json!({
                    "key": "file",
                    "read": "transfer.import:file",
                    "args": {
                        "mode": "open",
                        "title": "Import into shop.orders",
                        "button": "Import",
                        "filters": [
                            { "name": "JSON, JSON Lines, CSV", "extensions": ["json", "jsonl", "ndjson", "csv"] },
                            { "name": "All files", "extensions": ["*"] },
                        ],
                    },
                })
            );
            let closed = plan_of(Ok(importing(&answers(&[("contents", contents()), ("file", Json::Null)]))));
            assert!(closed.steps.is_empty());
            assert_eq!(next(&importing(&answers(&[("contents", contents()), ("file", json!(PATH))]))), "read:read");
            let context = context_on(orders_on(&local()), "x", all_state());
            let ReadStart::Request(request) = (FILE_READ.request)(&context, &json!({ "path": PATH })).unwrap() else {
                panic!("Expected a request");
            };
            assert_eq!(
                to_json(&request),
                json!({
                    "kind": "app",
                    "action": "transfer.read-file",
                    "args": { "path": PATH, "most": 256 * 1024 * 1024 },
                })
            );
            let parsed = (FILE_READ.parse)(&[Reply::App(json!("{\"a\":1}"))], &json!({ "path": PATH })).unwrap();
            assert_eq!(parsed, json!({ "text": "{\"a\":1}" }));
            assert_eq!(file_name_of("/home/me/data.csv"), "data.csv");
        }
    }
}
