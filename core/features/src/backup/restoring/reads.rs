//! Ported from `src/features/backup/restoring/reads.ts`
//! The reads of a restore (`backup.restore`): the list of collections at the start of an archive, the files of a backup
//! folder, the texts of metadata files, and the collections that exist in the databases restored into.

use super::choose::BackupListing;
use crate::backup::archive_read::archive_databases;
use crate::backup::folder_layout::{FolderListing, scan_backup};
use crate::backup::types::{ArchiveCollection, DEEPEST_METADATA, JsonDocument, nesting, texts_of};
use crate::tree::types::{args_of, failure_of, is_object, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::string_of;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::Record;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A collection that exists in a database restored into, with its kind.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExistingCollection {
    /// Its name.
    pub name: String,
    /// `collection`, `view` or `timeseries`.
    pub kind: String,
}

/// The collections of each database restored into, with their kind, by database.
pub type Existing = Record<Vec<ExistingCollection>>;

/// The metadata of a folder's collections, by path; `None` (`null`) for a file that is not there.
pub type Metadata = Record<Option<JsonDocument>>;

fn error_of(reply: &Json) -> Option<String> {
    failure_of(reply)
        .or_else(|| is_object(reply).then(|| reply.get("error").and_then(Json::as_str).map(str::to_owned)).flatten())
}

fn first_reply(replies: &[Reply]) -> Json {
    replies.first().map_or(Json::Null, Reply::to_json)
}

fn app_read(action: &str, args: Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: action.to_owned(), args }))
}

fn archive_list_start(_context: &Context, args: &Json) -> Decided<ReadStart> {
    app_read("backup.read-archive-list", json!({ "path": text_arg(args, "path", "") }))
}

/// `backup.restore:archive` — the databases of the list of collections of an archive, or why it could not be read.
///
/// # Errors
/// A list that is not the collections of an archive.
pub fn archive_list_parse(replies: &[Reply], _args: &Json) -> Decided<BackupListing> {
    let reply = first_reply(replies);
    if let Some(error) = error_of(&reply) {
        return Ok(BackupListing { databases: None, error: Some(error) });
    }
    let collections: Vec<ArchiveCollection> =
        if reply.is_array() { serde_json::from_value(reply)? } else { Vec::new() };
    Ok(BackupListing { databases: Some(archive_databases(&collections)), error: None })
}

fn archive_list_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    archive_list_parse(replies, args).map(|listing| to_json(&listing))
}

/// `backup.restore:archive`: the list of collections at the start of an archive (`backup.archive-read`).
pub const ARCHIVE_LIST_READ: ReadFeature = ReadFeature {
    id: "backup.restore:archive",
    request: archive_list_start,
    parse: archive_list_parse_json,
    after: None,
};

fn folder_list_start(_context: &Context, args: &Json) -> Decided<ReadStart> {
    app_read("backup.list-folder", json!({ "path": text_arg(args, "path", "") }))
}

/// `backup.restore:folder` — the databases of a folder and of its subfolders, or why it could not be read.
///
/// # Errors
/// A listing that is not one of a folder.
pub fn folder_list_parse(replies: &[Reply], _args: &Json) -> Decided<BackupListing> {
    let reply = first_reply(replies);
    let error = error_of(&reply);
    if error.is_none() && is_object(&reply) {
        let listing: FolderListing = serde_json::from_value(reply)?;
        return Ok(BackupListing { databases: Some(scan_backup(&listing)), error: None });
    }
    Ok(BackupListing { databases: None, error: Some(error.unwrap_or_default()) })
}

fn folder_list_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    folder_list_parse(replies, args).map(|listing| to_json(&listing))
}

/// `backup.restore:folder`: the files of a folder and of its subfolders (`backup.folder-layout`).
pub const FOLDER_LIST_READ: ReadFeature =
    ReadFeature { id: "backup.restore:folder", request: folder_list_start, parse: folder_list_parse_json, after: None };

/// A metadata file's text as a document, refused when it is not one or nests too deep (R14.4).
#[must_use]
pub fn parse_metadata(source: &str) -> Option<JsonDocument> {
    match serde_json::from_str::<Json>(source) {
        Ok(Json::Object(metadata))
            if nesting(&Json::Object(metadata.clone()), DEEPEST_METADATA) <= DEEPEST_METADATA =>
        {
            Some(metadata)
        }
        _ => None,
    }
}

fn paths_of(args: &Json) -> Vec<String> {
    texts_of(args_of(args).and_then(|fields| fields.get("paths"))).unwrap_or_default()
}

fn metadata_start(_context: &Context, args: &Json) -> Decided<ReadStart> {
    app_read("backup.read-metadata", json!({ "paths": paths_of(args) }))
}

/// `backup.restore:metadata` — the texts of metadata files, parsed, by path.
#[must_use]
pub fn metadata_parse(replies: &[Reply], args: &Json) -> Metadata {
    let reply = first_reply(replies);
    let texts = reply.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut metadata = Metadata::new();
    for (index, path) in paths_of(args).into_iter().enumerate() {
        metadata.insert(path, texts.get(index).and_then(Json::as_str).and_then(parse_metadata));
    }
    metadata
}

#[allow(clippy::unnecessary_wraps)]
fn metadata_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&metadata_parse(replies, args)))
}

/// `backup.restore:metadata`: the texts of metadata files (gunzipped by the main process), parsed.
pub const METADATA_READ: ReadFeature =
    ReadFeature { id: "backup.restore:metadata", request: metadata_start, parse: metadata_parse_json, after: None };

/// `backup.restore:existing` — the request: `listCollections` of each database of `args.databases`, names and kinds.
#[must_use]
pub fn existing_request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    let databases = texts_of(args_of(args).and_then(|fields| fields.get("databases"))).unwrap_or_default();
    let requests = databases
        .into_iter()
        .map(|database| ConnectionRequest {
            connection: connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                database,
                collection: None,
                method: "listCollections".to_owned(),
                arguments: vec![json!({}), json!({ "nameOnly": true, "authorizedCollections": true })],
                limit: None,
                time_limit_ms: Some(30_000),
                session: None,
            }),
        })
        .collect();
    ReadRequest::Engine { requests, failed_requests: None }
}

/// `backup.restore:existing` — the collections of each database, with their kinds.
///
/// # Errors
/// The server's message when the collections of a database were refused.
pub fn existing_parse(replies: &[Reply], args: &Json) -> Decided<Existing> {
    let databases = texts_of(args_of(args).and_then(|fields| fields.get("databases"))).unwrap_or_default();
    let mut existing = Existing::new();
    for (index, database) in databases.into_iter().enumerate() {
        let reply = replies.get(index).map_or(Json::Null, Reply::to_json);
        if let Some(failure) = failure_of(&reply) {
            return Err(Failure::new(failure));
        }
        let entries = reply
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| is_object(entry))
            .map(|entry| ExistingCollection {
                name: string_of(entry.get("name")),
                kind: entry.get("type").and_then(Json::as_str).unwrap_or("collection").to_owned(),
            })
            .collect();
        existing.insert(database, entries);
    }
    Ok(existing)
}

fn existing_start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(existing_request(context, args)))
}

fn existing_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    existing_parse(replies, args).map(|existing| to_json(&existing))
}

/// `backup.restore:existing`: `listCollections` of each database restored into, names and kinds.
pub const EXISTING_READ: ReadFeature =
    ReadFeature { id: "backup.restore:existing", request: existing_start, parse: existing_parse_json, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};

    fn app(value: Json) -> Vec<Reply> {
        vec![Reply::App(value)]
    }

    // The other tests of `test/unit/backup/restore.test.ts` run the plan of `backup.restore`, which is not ported yet:
    // they come with it.
    mod backup_restore {
        use super::*;

        #[test]
        fn reads_the_lists_of_an_archive_and_of_a_folder_the_metadata_files_and_the_existing_collections() {
            let listed =
                app(json!([{ "database": "shop", "collection": "orders", "type": "collection", "metadata": {} }]));
            assert_json(
                &archive_list_parse(&listed, &Json::Null).ok(),
                &json!({ "databases": [{ "name": "shop", "collections": [{ "name": "orders", "meta": { "type": "collection" }, "size": 0 }] }] }),
            );
            assert_json(
                &archive_list_parse(&app(json!({ "error": "not an archive" })), &Json::Null).ok(),
                &json!({ "error": "not an archive" }),
            );
            let listing = json!({ "name": "shop", "path": "D:\\shop", "files": [{ "name": "orders.bson", "size": 10 }], "folders": [] });
            assert_match(
                &folder_list_parse(&app(listing), &Json::Null).ok(),
                &json!({ "databases": [{ "name": "shop", "folder": "D:\\shop" }] }),
            );
            assert_json(
                &metadata_parse(&app(json!(["{\"type\":\"view\"}", null])), &json!({ "paths": ["a", "b"] })),
                &json!({ "a": { "type": "view" }, "b": null }),
            );
            let existing = existing_parse(
                &[Reply::Mongo(json!([{ "name": "orders", "type": "collection" }]))],
                &json!({ "connection": "c-local", "databases": ["shop"] }),
            );
            assert_json(&existing.ok(), &json!({ "shop": [{ "name": "orders", "kind": "collection" }] }));
        }

        #[test]
        fn refuses_metadata_nested_too_deep_or_that_is_not_a_document() {
            assert_eq!(parse_metadata(&format!("{}1{}", "{\"a\":".repeat(300), "}".repeat(300))), None);
            assert_eq!(parse_metadata("[1]"), None);
            assert_eq!(parse_metadata("{nope"), None);
        }
    }
}
