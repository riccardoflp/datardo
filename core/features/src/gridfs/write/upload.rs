//! Ported from `src/features/gridfs/write/upload.ts`
//! The reads and the steps of `gridfs.upload`. The bytes of a file are never in the plan: one app step,
//! `gridfs.write-chunks`, reads the file from the disk a chunk at a time and inserts its chunks, deleting those it
//! wrote when it fails or is cancelled (the runner's `instead` would go on with the files document, Q44). Each file is
//! a group of steps (D31): its chunks, its files document, then, with **Replace**, the deletes of the files it
//! replaces, which are not run when the upload of the file fails (D50).

use super::file::ChosenFile;
use super::plan::delete_file_steps;
use crate::gridfs::content_type::content_type_of;
use crate::gridfs::list::list_args;
use crate::gridfs::text;
use crate::gridfs::types::{BucketPart, BucketRef, bucket_request, bucket_step, bucket_target, one_line, text_of};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{
    AppStep, Context, Decided, EngineStep, ReadFeature, ReadRequest, ReadStart, Reply, Step,
};
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number, to_json};
use serde::Serialize;
use serde_json::json;

/// The chunk size of an upload: 255 KB, the driver's.
pub const UPLOAD_CHUNK_SIZE: f64 = 261_120.0;

/// How many chunks a file of `size` bytes has: none for 0 bytes.
#[must_use]
pub fn chunk_count(size: f64) -> f64 {
    (size.max(0.0) / UPLOAD_CHUNK_SIZE).ceil()
}

/// The size of the chunk `n` of a file of `size` bytes: 211,763 for the last of 734,003.
#[must_use]
pub fn chunk_length(size: f64, n: f64) -> f64 {
    UPLOAD_CHUNK_SIZE.min(size - n * UPLOAD_CHUNK_SIZE).max(0.0)
}

/// The identifier of the read of the names that exist among those chosen, and whether the bucket is empty.
pub const EXISTING_READ_ID: &str = "gridfs.upload:existing";

/// What `gridfs.upload:existing` answers.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
pub struct Existing {
    /// The names chosen that the bucket has.
    pub names: Vec<String>,
    /// Whether the bucket has no files document: the two indexes are created before its first chunk.
    pub empty: bool,
}

/// The texts of a JSON array; none for any other value.
fn texts_of(value: Option<&Json>) -> Vec<String> {
    match value {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

fn names_of_args(args: &Json) -> Vec<String> {
    texts_of(args.as_object().and_then(|fields| fields.get("names")))
}

fn existing_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let place = list_args(args).at;
    let names = names_of_args(args);
    let one = json!({ "$numberInt": "1" });
    let distinct = bucket_request(
        &place,
        BucketPart::Files,
        "distinct",
        vec![json!("filename"), json!({ "filename": { "$in": names } })],
        None,
    );
    let first = bucket_request(
        &place,
        BucketPart::Files,
        "findOne",
        vec![json!({}), json!({ "projection": { "_id": one } })],
        None,
    );
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![
            ConnectionRequest { connection: place.connection.clone(), request: EngineRequest::Mongodb(distinct) },
            ConnectionRequest { connection: place.connection.clone(), request: EngineRequest::Mongodb(first) },
        ],
        failed_requests: None,
    }))
}

/// What `gridfs.upload:existing` answers, from the replies of its `distinct` and its `findOne`.
#[must_use]
pub fn existing_of_replies(replies: &[Json]) -> Existing {
    Existing { names: texts_of(replies.first()), empty: !replies.get(1).is_some_and(Json::is_object) }
}

fn existing_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&existing_of_replies(&replies)))
}

/// `gridfs.upload:existing`: `db.fs.files.distinct("filename", { filename: { $in: ["a.png", "b.png"] } })` and
/// `db.fs.files.findOne({}, { projection: { _id: 1 } })`.
pub const EXISTING_READ: ReadFeature =
    ReadFeature { id: EXISTING_READ_ID, request: existing_request, parse: existing_parse, after: None };

/// What a feature has of `gridfs.upload:existing`.
#[must_use]
pub fn existing_of(value: Option<&Json>) -> Existing {
    let Some(Json::Object(fields)) = value else {
        return Existing { names: Vec::new(), empty: false };
    };
    Existing { names: texts_of(fields.get("names")), empty: fields.get("empty") == Some(&Json::Bool(true)) }
}

/// The identifier of the read of the files a **Replace** deletes.
pub const REPLACED_READ_ID: &str = "gridfs.upload:replaced";

/// A file a **Replace** deletes once the new one is uploaded.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Replaced {
    /// Its `_id`, as canonical Extended JSON.
    pub id: Json,
    /// Its name.
    pub filename: String,
}

fn replaced_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let place = list_args(args).at;
    let one = json!({ "$numberInt": "1" });
    let filter = json!({ "filename": { "$in": names_of_args(args) } });
    let find = bucket_request(
        &place,
        BucketPart::Files,
        "find",
        vec![filter, json!({ "projection": { "_id": one, "filename": one } })],
        None,
    );
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection: place.connection, request: EngineRequest::Mongodb(find) }],
        failed_requests: None,
    }))
}

fn replaced_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&replaced_of(replies.first().map(Reply::to_json).as_ref())))
}

/// `gridfs.upload:replaced`: `db.fs.files.find({ filename: { $in: [...] } }, { projection: { _id: 1, filename: 1 } })`.
pub const REPLACED_READ: ReadFeature =
    ReadFeature { id: REPLACED_READ_ID, request: replaced_request, parse: replaced_parse, after: None };

fn replaced_by(value: Option<&Json>, id_key: &str) -> Vec<Replaced> {
    match value {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_object)
            .map(|each| Replaced {
                id: each.get(id_key).cloned().unwrap_or(Json::Null),
                filename: text_of(each, "filename").unwrap_or_default().to_owned(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The files a **Replace** deletes, from the reply of the read (`{ _id, filename }`).
#[must_use]
pub fn replaced_of(value: Option<&Json>) -> Vec<Replaced> {
    replaced_by(value, "_id")
}

/// The files a **Replace** deletes, as a feature has them from the read (`{ id, filename }`).
#[must_use]
pub fn replaced_answered(value: Option<&Json>) -> Vec<Replaced> {
    replaced_by(value, "id")
}

/// `db.fs.files.createIndex({ filename: 1, uploadDate: 1 })` and `db.fs.chunks.createIndex({ files_id: 1, n: 1 }, { unique: true })`.
#[must_use]
pub fn index_steps(place: &BucketRef) -> Vec<EngineStep> {
    let one = json!({ "$numberInt": "1" });
    vec![
        bucket_step(
            place,
            bucket_request(
                place,
                BucketPart::Files,
                "createIndex",
                vec![json!({ "filename": one, "uploadDate": one })],
                None,
            ),
        ),
        bucket_step(
            place,
            bucket_request(
                place,
                BucketPart::Chunks,
                "createIndex",
                vec![json!({ "files_id": one, "n": one }), json!({ "unique": true })],
                None,
            ),
        ),
    ]
}

/// The text with its first `data: …)` that holds no `}` (the regular expression `/data: [^}]*\)/u`) replaced.
fn with_data_replaced(written: &str, replacement: &str) -> String {
    let mut from = 0;
    while let Some(found) = written.get(from..).and_then(|rest| rest.find("data: ")) {
        let start = from + found;
        let after = start + "data: ".len();
        let rest = written.get(after..).unwrap_or_default();
        let span = rest.find('}').map_or(rest, |close| rest.get(..close).unwrap_or_default());
        if let Some(paren) = span.rfind(')') {
            let end = after + paren + 1;
            return format!(
                "{}{replacement}{}",
                written.get(..start).unwrap_or_default(),
                written.get(end..).unwrap_or_default()
            );
        }
        from = start + 1;
    }
    written.to_owned()
}

/// The text of the chunks of a file as one step: the first chunk, with `…` for its bytes, and their number.
#[must_use]
pub fn chunks_text(place: &BucketRef, id: &Json, count: f64) -> String {
    let first = json!({
        "files_id": id,
        "n": { "$numberInt": "0" },
        "data": { "$binary": { "base64": "", "subType": "00" } },
    });
    let request = EngineRequest::Mongodb(bucket_request(place, BucketPart::Chunks, "insertOne", vec![first], None));
    let written = step_text(StepToWrite::Engine(&request), Some(&bucket_target(place)));
    format!("{} {}", with_data_replaced(&written, "data: BinData(0, \"…\")"), text::upload::chunks(count))
}

/// Where a file is in its upload, for what the writer of its chunks says: the title of the work in progress
/// (*Uploading to Local › shop › fs*), the files sent in order with their sizes, which one this is, and how many were
/// skipped, so that the status line says `logo.png (1 of 3) · 1.2 MB of 4.5 MB` and a cancel says *Uploaded 1 file
/// (717 KB) to Local › shop › fs, cancelled.*
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct UploadAt<'a> {
    /// `Local › shop › fs`.
    pub where_: &'a str,
    /// The files sent, in order.
    pub files: &'a [ChosenFile],
    /// Which one this is, from 0.
    pub index: usize,
    /// How many were skipped.
    pub skipped: usize,
}

/// The app step that writes the chunks of a file from the disk, in its group. Its arguments are `{ connection,
/// database, bucket, id, path, size, chunkSize, where, files: [{ name, size }], index, skipped }`.
#[must_use]
pub fn chunks_step(place: &BucketRef, file: &ChosenFile, at: UploadAt<'_>, group: &str) -> Step {
    let files: Vec<Json> =
        at.files.iter().map(|each| json!({ "name": each.name, "size": js_number(each.size) })).collect();
    Step::App(AppStep {
        text: chunks_text(place, &file.id, chunk_count(file.size)),
        on_failure: None,
        group: Some(group.to_owned()),
        action: "gridfs.write-chunks".to_owned(),
        args: json!({
            "connection": place.connection,
            "database": place.database,
            "bucket": place.bucket,
            "id": file.id,
            "path": file.path,
            "size": js_number(file.size),
            "chunkSize": js_number(UPLOAD_CHUNK_SIZE),
            "where": at.where_,
            "files": files,
            "index": at.index,
            "skipped": at.skipped,
        }),
    })
}

/// The first step of an upload, `check the files on the disk: logo.png, b.png`: each file must still be read with the
/// size it had when it was chosen, or the upload stops before anything is deleted or written. Its arguments are
/// `{ files: [{ path, size }] }`.
#[must_use]
pub fn check_step(files: &[ChosenFile]) -> Step {
    let checked: Vec<Json> =
        files.iter().map(|file| json!({ "path": file.path, "size": js_number(file.size) })).collect();
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    Step::App(AppStep {
        text: text::upload::check_step(&names),
        on_failure: None,
        group: None,
        action: "gridfs.check-files".to_owned(),
        args: json!({ "files": checked }),
    })
}

/// The files document of an upload at `now`: its metadata `{ contentType }` of `gridfs.content-type`, or `{}`.
#[must_use]
pub fn files_document(file: &ChosenFile, now: f64) -> Json {
    let metadata =
        content_type_of(&file.name).map_or_else(|| json!({}), |content_type| json!({ "contentType": content_type }));
    json!({
        "_id": file.id,
        "length": { "$numberLong": js_number_text(file.size) },
        "chunkSize": { "$numberInt": js_number_text(UPLOAD_CHUNK_SIZE) },
        "uploadDate": { "$date": { "$numberLong": js_number_text(now) } },
        "filename": file.name,
        "metadata": metadata,
    })
}

/// The steps of one file at `now`: its chunks, its files document, then the deletes of the files it replaces.
#[must_use]
pub fn file_steps(place: &BucketRef, at: UploadAt<'_>, replaced: &[Replaced], now: f64) -> Vec<Step> {
    let Some(file) = at.files.get(at.index) else {
        return Vec::new();
    };
    let group = format!("{} ({})", file.name, one_line(&file.id));
    let mut insert = bucket_step(
        place,
        bucket_request(place, BucketPart::Files, "insertOne", vec![files_document(file, now)], None),
    );
    insert.group = Some(group.clone());
    let mut steps = Vec::new();
    if chunk_count(file.size) > 0.0 {
        steps.push(chunks_step(place, file, at, &group));
    }
    steps.push(Step::Engine(insert));
    for old in replaced {
        for mut step in delete_file_steps(place, &old.id) {
            step.group = Some(group.clone());
            steps.push(Step::Engine(step));
        }
    }
    steps
}
