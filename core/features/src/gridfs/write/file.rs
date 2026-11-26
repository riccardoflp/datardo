//! Ported from `src/features/gridfs/write/file.ts`
//! What `gridfs.download` and `gridfs.open` share: the system's dialogs and the temporary folder, as app reads the main
//! process answers, and the file step whose writer, `gridfs.download`, reads the chunks of a file in order and writes
//! them as they arrive, never the whole file in memory, deleting the part written when it is cancelled or fails.

use crate::gridfs::types::{BucketRef, text_of};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::feature::{
    Context, Decided, FileAction, FileContent, FileStep, ReadFeature, ReadRequest, ReadStart, Reply,
};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde::Serialize;

/// The identifier of the read of a place on the disk, with the system's dialog.
pub const CHOOSE_READ_ID: &str = "gridfs.download:file";

fn choose_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "gridfs.choose-file".to_owned(), args: args.clone() }))
}

fn choose_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// `gridfs.download:file`: the system's dialog, an app read (`gridfs.choose-file`). Asked with `{ mode: 'save', title,
/// name }` it answers the path chosen; with `{ mode: 'open', title, button, many: true }` the files chosen, each
/// `{ path, name, size, id }`, `id` being a new ObjectId the main process makes for its files document; `null` when the
/// dialog was closed.
pub const CHOOSE_READ: ReadFeature =
    ReadFeature { id: CHOOSE_READ_ID, request: choose_request, parse: choose_parse, after: None };

/// The identifier of the read of the system's temporary folder.
pub const TEMPORARY_READ_ID: &str = "gridfs.open:folder";

fn temporary_request(_context: &Context, _args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "gridfs.temporary-folder".to_owned(), args: Json::Null }))
}

fn temporary_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(folder @ Json::String(_)) => folder,
        _ => Json::Null,
    })
}

/// `gridfs.open:folder`: the system's temporary folder, an app read (`gridfs.temporary-folder`).
pub const TEMPORARY_READ: ReadFeature =
    ReadFeature { id: TEMPORARY_READ_ID, request: temporary_request, parse: temporary_parse, after: None };

/// The name of the writer of a file's bytes.
pub const DOWNLOAD_WRITER: &str = "gridfs.download";

/// What the writer of a download says while it runs and when it is cancelled: the title of its work in progress
/// (*Downloading logo.png*), the size of the file for its `1.2 MB of 4.5 MB`, and the notification of a cancel
/// (*Download cancelled.*), when the card names one.
#[derive(Clone, PartialEq, Debug)]
pub struct DownloadSaid {
    /// The title of the work in progress.
    pub title: String,
    /// The size of the file, in bytes.
    pub length: f64,
    /// The notification of a cancel.
    pub cancelled: Option<String>,
}

/// `write C:\Users\ada\logo.png`: the file step whose writer reads the chunks of the file in order. Its arguments are
/// `{ connection, database, bucket, id, title, length, cancelled? }`.
#[must_use]
pub fn download_step(place: &BucketRef, id: &Json, path: &str, said: DownloadSaid) -> FileStep {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(place.connection.as_str()));
    args.insert("database".to_owned(), Json::from(place.database.as_str()));
    args.insert("bucket".to_owned(), Json::from(place.bucket.as_str()));
    args.insert("id".to_owned(), id.clone());
    args.insert("title".to_owned(), Json::from(said.title));
    args.insert("length".to_owned(), js_number(said.length));
    if let Some(cancelled) = said.cancelled {
        args.insert("cancelled".to_owned(), Json::from(cancelled));
    }
    FileStep {
        text: step_text(StepToWrite::File { action: FileAction::Write, path }, None),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent { writer: DOWNLOAD_WRITER.to_owned(), args: Json::Object(args) }),
    }
}

/// The file name after its last `/` or `\`, as a dialog proposes it: `q1.pdf` of `reports/2026/q1.pdf`.
#[must_use]
pub fn last_part(filename: &str) -> &str {
    filename.rfind(['/', '\\']).map_or(filename, |at| filename.get(at + 1..).unwrap_or_default())
}

/// A file the open dialog answered.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ChosenFile {
    /// Its path on the disk.
    pub path: String,
    /// Its name, as the files document is to have it.
    pub name: String,
    /// Its size, in bytes, when it was chosen.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub size: f64,
    /// The `_id` of its files document, as canonical Extended JSON.
    pub id: Json,
}

/// The files the open dialog answered; `None` when it was closed.
#[must_use]
pub fn chosen_files(value: Option<&Json>) -> Option<Vec<ChosenFile>> {
    let Some(Json::Array(items)) = value else {
        return None;
    };
    Some(
        items
            .iter()
            .filter_map(Json::as_object)
            .filter_map(|each| {
                let path = text_of(each, "path")?;
                let size = each.get("size").and_then(Json::as_f64)?;
                Some(ChosenFile {
                    path: path.to_owned(),
                    name: text_of(each, "name").unwrap_or_else(|| last_part(path)).to_owned(),
                    size,
                    id: each.get("id").cloned().unwrap_or(Json::Null),
                })
            })
            .collect(),
    )
}
