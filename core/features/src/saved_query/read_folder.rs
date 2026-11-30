//! Ported from `src/features/saved-query/read-folder.ts`
//! Feature: saved-query.read-folder. Reads every saved query of a connection's queries folder and says which files it
//! could not read. The main process reads the files, within the limits of T5: at most 2,000 files, each up to 1 MB,
//! six levels of folders below the queries folder. It answers the app read `saved-query.read-folder` with
//! `{ folder, files: [{ file, size, text?, error? }] }`, or `null` for a connection with no queries folder; this
//! module parses each file (`saved-query.parse-file`) and keeps the limits again, so that a reply out of bounds is cut.
//!
//! A file is reported once: started with `args.reported`, the files and messages already reported, the result says
//! which are new (`fresh`) and what to remember for the next reading (`reported`). The main process watches the folder
//! and reads it again 250 ms after the last change.

use super::parse_file::parsed_query_file;
use super::text;
use super::types::{FolderSavedQuery, fields_of};
use datardo_shared::feature::{
    After, Context, Decided, Level, NotificationAction, ReadFeature, ReadRequest, ReadStart, Reply,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::utf16_length;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::record::Record;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many files are read, the first in order of name, folder by folder (Mongoster's `MAX_FILES`).
pub const FILES_READ: usize = 2000;

/// The largest file read, in bytes: 1 MB (Mongoster's `MAX_BYTES`).
pub const FILE_BYTES: usize = 1_000_000;

/// How long the folder waits after its last change before it is read again, in milliseconds (Mongoster's).
pub const READ_AGAIN_AFTER_MS: u64 = 250;

/// The app read that the main process answers with the files of the queries folder.
pub const READ_FOLDER_ACTION: &str = "saved-query.read-folder";

/// A file that could not be read, with its path inside the queries folder and why.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SkippedFile {
    /// Its path inside the queries folder.
    pub file: String,
    /// Why it was skipped.
    pub message: String,
}

/// The saved queries of a queries folder, as read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct FolderQueries {
    /// The queries folder; absent for a connection that has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The saved queries of every file read well, in the order of the files.
    pub queries: Vec<FolderSavedQuery>,
    /// The files skipped, with their messages.
    pub skipped: Vec<SkippedFile>,
    /// The skipped files not reported yet, or reported with another message: the warning names these.
    pub fresh: Vec<SkippedFile>,
    /// What to give as `args.reported` at the next reading.
    pub reported: Record<String>,
    /// Every `.json` file of the folder, read well or not: the paths a new file must not take.
    pub files: Vec<String>,
}

/// A folder with no saved query.
#[must_use]
pub fn no_folder_queries() -> FolderQueries {
    FolderQueries::default()
}

fn is_safe_path(file: &str) -> bool {
    !file.is_empty() && !file.split('/').any(|part| part.is_empty() || part == "." || part == "..")
}

enum FileRead {
    Query(Box<FolderSavedQuery>),
    Skipped(SkippedFile),
}

#[allow(clippy::cast_precision_loss)]
fn file_read(value: &Json) -> Option<FileRead> {
    let fields = fields_of(Some(value));
    let file = fields.get("file").and_then(Json::as_str).filter(|file| is_safe_path(file))?.to_owned();
    if let Some(error) = fields.get("error").and_then(Json::as_str) {
        return Some(FileRead::Skipped(SkippedFile { file, message: error.to_owned() }));
    }
    let too_large = fields.get("size").and_then(Json::as_f64).is_some_and(|size| size > FILE_BYTES as f64);
    let content = match fields.get("text").and_then(Json::as_str) {
        Some(content) if !too_large && utf16_length(content) <= FILE_BYTES => content,
        _ => return Some(FileRead::Skipped(SkippedFile { file, message: text::file::TOO_LARGE.to_owned() })),
    };
    Some(match parsed_query_file(content) {
        Ok(query) => FileRead::Query(Box::new(FolderSavedQuery::of(query, file))),
        Err(message) => FileRead::Skipped(SkippedFile { file, message }),
    })
}

fn reported_of(value: Option<&Json>) -> Record<String> {
    fields_of(value)
        .iter()
        .filter_map(|(file, message)| message.as_str().map(|message| (file.clone(), message.to_owned())))
        .collect()
}

/// The saved queries of what the main process read, with the files already reported.
#[must_use]
pub fn folder_queries_of(reading: Option<&Json>, reported: Option<&Json>) -> FolderQueries {
    let fields = fields_of(reading);
    let files: &[Json] = match fields.get("files") {
        Some(Json::Array(files)) => &files[..files.len().min(FILES_READ)],
        _ => &[],
    };
    let mut queries = Vec::new();
    let mut skipped = Vec::new();
    for read in files.iter().filter_map(file_read) {
        match read {
            FileRead::Query(query) => queries.push(*query),
            FileRead::Skipped(file) => skipped.push(file),
        }
    }
    let before = reported_of(reported);
    let fresh = skipped.iter().filter(|each| before.get(&each.file) != Some(&each.message)).cloned().collect();
    let reported = skipped.iter().map(|each| (each.file.clone(), each.message.clone())).collect();
    let files =
        queries.iter().map(|each| each.file.clone()).chain(skipped.iter().map(|each| each.file.clone())).collect();
    FolderQueries {
        folder: fields.get("folder").and_then(Json::as_str).map(str::to_owned),
        queries,
        skipped,
        fresh,
        reported,
        files,
    }
}

/// The warning about the files not reported yet: one notification, naming the first of them, with **Reveal file** for
/// it (`saved-query.reveal-file`); none when every file was read or already reported.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn skipped_warning(fresh: &[SkippedFile], connection: &ConnectionId) -> Option<After> {
    let first = fresh.first()?;
    let text = if fresh.len() == 1 {
        text::folder::skipped_one(&first.file, &first.message)
    } else {
        text::folder::skipped_many(fresh.len() as f64, &first.file, &first.message)
    };
    Some(After::Notify {
        level: Level::Warning,
        text,
        actions: Some(vec![NotificationAction {
            label: text::folder::REVEAL_FILE.to_owned(),
            element: Some("saved-query.reveal-file@notification".to_owned()),
            feature: FeatureId::from("saved-query.reveal-file"),
            target: Target::Connection { connection: connection.clone() },
            args: Some(json!({ "connection": connection.as_str(), "file": first.file })),
        }]),
        details: None,
        element: None,
    })
}

/// The queries folder of a connection, when it has one.
#[must_use]
pub fn queries_folder_of(context: &Context, connection: &str) -> Option<String> {
    let saved = context.state.connections.saved.iter().find(|each| each.saved.id.as_str() == connection)?;
    let folder = datardo_shared::js::js_trim(saved.saved.queries_folder.as_deref()?);
    (!folder.is_empty()).then(|| folder.to_owned())
}

/// The connection a read is about: `args.connection`, or the connection of the target.
fn connection_arg(context: &Context, args: &Json) -> Option<String> {
    match fields_of(Some(args)).get("connection") {
        Some(Json::String(named)) => Some(named.clone()),
        _ => context.target.connection().map(|connection| connection.as_str().to_owned()),
    }
}

/// Asks the main process for the files of the connection's queries folder, or of `args.queriesFolder`, the folder
/// just chosen for it (`saved-query.choose-folder` within a save); nothing for a connection without one.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = connection_arg(context, args);
    let folder = match fields_of(Some(args)).get("queriesFolder") {
        Some(Json::String(chosen)) => Some(chosen.clone()),
        _ => connection.as_deref().and_then(|connection| queries_folder_of(context, connection)),
    };
    Ok(ReadStart::Request(ReadRequest::App {
        action: READ_FOLDER_ACTION.to_owned(),
        args: json!({ "connection": connection, "queriesFolder": folder }),
    }))
}

/// The saved queries of the reply; `args.reported` holds the files already reported.
#[must_use]
pub fn folder_queries_of_replies(replies: &[Reply], args: &Json) -> FolderQueries {
    match replies.first().map(Reply::to_json) {
        None | Some(Json::Null) => no_folder_queries(),
        Some(reading) => folder_queries_of(Some(&reading), fields_of(Some(args)).get("reported")),
    }
}

/// The saved queries of the reply, as JSON ([`folder_queries_of_replies`]).
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&folder_queries_of_replies(replies, args)))
}

/// The warning about the files not reported yet, when the read was started on its own (not by another feature).
#[must_use]
pub fn after(result: &Json, context: &Context) -> Vec<After> {
    let fresh: Vec<SkippedFile> = fields_of(Some(result))
        .get("fresh")
        .and_then(|fresh| serde_json::from_value(fresh.clone()).ok())
        .unwrap_or_default();
    context.target.connection().and_then(|connection| skipped_warning(&fresh, connection)).into_iter().collect()
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "saved-query.read-folder", request, parse, after: Some(after) };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_read_folder {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::saved_query::testing::{REPO_FOLDER, app_state, bare, context_on, context_on_local, local};

        fn file_of(name: &str) -> String {
            datardo_shared::js::json_text(
                &json!({ "name": name, "database": "shop", "collection": "orders", "filter": "{}" }),
            )
        }

        fn reading(files: &[(String, String)]) -> Json {
            json!({
                "folder": REPO_FOLDER,
                "files": files
                    .iter()
                    .map(|(file, text)| json!({ "file": file, "text": text, "size": utf16_length(text) }))
                    .collect::<Vec<_>>(),
            })
        }

        fn folder_parse(reading: Json, args: &Json) -> FolderQueries {
            folder_queries_of_replies(&[Reply::App(reading)], args)
        }

        fn request_args(start: Decided<ReadStart>) -> Json {
            match start.unwrap() {
                ReadStart::Request(request) => to_json(&request),
                ReadStart::Outcome(outcome) => panic!("not a request: {outcome:?}"),
            }
        }

        fn notify_text(warning: Option<&After>) -> String {
            match warning {
                Some(After::Notify { text, .. }) => text.clone(),
                other => panic!("not a notification: {other:?}"),
            }
        }

        #[test]
        fn reads_nothing_and_warns_about_nothing_for_a_connection_with_no_queries_folder() {
            let context = context_on("saved-query.read-folder", "c-bare", app_state());
            assert_eq!(
                request_args(request(&context, &json!({ "connection": bare().saved.id }))),
                json!({
                    "kind": "app",
                    "action": "saved-query.read-folder",
                    "args": { "connection": "c-bare", "queriesFolder": null },
                })
            );
            let result = folder_queries_of_replies(&[Reply::App(Json::Null)], &Json::Null);
            assert!(result.queries.is_empty());
            let on_bare = Context { target: Target::Connection { connection: bare().saved.id }, ..context };
            assert!(after(&to_json(&result), &on_bare).is_empty());
        }

        #[test]
        fn skips_a_file_holding_lists_the_others_and_says_so_with_reveal_file() {
            let result = folder_parse(
                reading(&[
                    ("shop/orders/broken.json".to_owned(), "{".to_owned()),
                    ("shop/orders/paid.json".to_owned(), file_of("Paid")),
                ]),
                &Json::Null,
            );
            assert_eq!(result.queries.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["Paid"]);
            let warning = skipped_warning(&result.fresh, &local().saved.id);
            assert_match(&warning, &json!({ "kind": "notify", "level": "warning" }));
            let text = notify_text(warning.as_ref());
            let reason = text.strip_prefix("Datardo skipped the saved query shop/orders/broken.json: not valid JSON: ");
            assert!(reason.unwrap().chars().next().is_some_and(|character| !character.is_whitespace()));
            let Some(After::Notify { actions, .. }) = &warning else { panic!("not a notification") };
            assert_eq!(
                to_json(actions),
                json!([{
                    "label": "Reveal file",
                    "element": "saved-query.reveal-file@notification",
                    "feature": "saved-query.reveal-file",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": { "connection": "c-local", "file": "shop/orders/broken.json" },
                }])
            );
        }

        #[test]
        fn reports_the_same_broken_file_once_and_again_after_it_was_read_well_in_between() {
            let broken = reading(&[("shop/orders/broken.json".to_owned(), "{".to_owned())]);
            let first = folder_parse(broken.clone(), &Json::Null);
            assert_eq!(first.fresh.len(), 1);
            let second = folder_parse(broken.clone(), &json!({ "reported": to_json(&first.reported) }));
            assert!(second.fresh.is_empty());
            let corrected = folder_parse(
                reading(&[("shop/orders/broken.json".to_owned(), file_of("Fixed"))]),
                &json!({ "reported": to_json(&second.reported) }),
            );
            assert_eq!(to_json(&corrected.reported), json!({}));
            assert_eq!(folder_parse(broken, &json!({ "reported": to_json(&corrected.reported) })).fresh.len(), 1);
        }

        #[test]
        fn gives_three_broken_files_found_at_once_one_warning_naming_the_first() {
            let files: Vec<(String, String)> =
                ["a", "b", "c"].iter().map(|name| (format!("shop/{name}.json"), "[]".to_owned())).collect();
            let result = folder_parse(reading(&files), &Json::Null);
            let warning = skipped_warning(&result.fresh, &local().saved.id);
            assert_eq!(
                notify_text(warning.as_ref()),
                "Datardo skipped 3 saved query files that aren't valid, such as shop/a.json: it must be a JSON object."
            );
        }

        #[test]
        fn skips_a_file_of_2_mb_with_the_file_is_larger_than_1_mb() {
            let result = folder_parse(
                json!({ "folder": REPO_FOLDER, "files": [{ "file": "shop/big.json", "size": 2_000_000 }] }),
                &Json::Null,
            );
            assert_eq!(
                to_json(&result.skipped),
                json!([{ "file": "shop/big.json", "message": "the file is larger than 1 MB." }])
            );
        }

        #[test]
        fn keeps_at_most_2_000_files_of_a_reply_and_no_path_that_leaves_the_folder() {
            let files: Vec<(String, String)> =
                (0..2500).map(|index| (format!("q/{index}.json"), file_of(&format!("Q{index}")))).collect();
            assert_eq!(folder_parse(reading(&files), &Json::Null).queries.len(), 2000);
            let outside = reading(&[("../outside.json".to_owned(), file_of("Out"))]);
            assert!(folder_parse(outside, &Json::Null).queries.is_empty());
        }

        #[test]
        fn asks_for_the_folder_the_connection_has_or_the_one_just_chosen() {
            let context = context_on_local("saved-query.read-folder");
            assert_match(
                &request_args(request(&context, &json!({ "connection": "c-local" }))),
                &json!({ "args": { "queriesFolder": REPO_FOLDER } }),
            );
            assert_match(
                &request_args(request(&context, &json!({ "connection": "c-bare", "queriesFolder": "D:\\q" }))),
                &json!({ "args": { "queriesFolder": "D:\\q" } }),
            );
        }

        #[test]
        fn gives_a_file_the_system_could_not_read_its_reason() {
            let result = folder_parse(
                json!({
                    "folder": REPO_FOLDER,
                    "files": [{ "file": "shop/locked.json", "size": 0, "error": "EACCES: permission denied" }],
                }),
                &Json::Null,
            );
            assert_eq!(
                to_json(&result.skipped),
                json!([{ "file": "shop/locked.json", "message": "EACCES: permission denied" }])
            );
        }
    }
}
