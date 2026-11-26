//! Ported from `src/features/gridfs/types.ts`
//! What the cards of the GridFS area share: the bucket a feature acts on (`BucketRef`, the glossary's), written
//! `Local › shop › fs`; a file as `gridfs.list` returns it; the two collections of a bucket; and the steps of its
//! writes, which are never recorded in the undo history nor published for redis-oplog.
//!
//! A feature of this area is started with `args.connection`, `args.database` and `args.bucket` (the tree, the page and
//! the inspector give them), and `args.id`, the `_id` of the file as canonical Extended JSON, for a feature that acts
//! on one file. Values cross as canonical Extended JSON (R5.5).

use super::text;
use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::document::write::values::number_of;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Context, EngineStep, Failure, Outcome, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::date_parse;
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;
use std::borrow::Cow;

/// A JSON object, as a reader of arguments and replies sees it.
pub type JsonRecord = JsonObject;

/// Whether a value is a JSON object (not an array, not null).
#[must_use]
pub fn is_record(value: &Json) -> bool {
    value.is_object()
}

/// A text of an object, or `None`.
#[must_use]
pub fn text_of<'a>(fields: &'a JsonRecord, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str)
}

/// A bucket: the connection, the database and the name before `.files` and `.chunks`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct BucketRef {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The name of the bucket: `fs`.
    pub bucket: String,
}

/// Where a feature of this area acts: a bucket, with how its connection is now (D14).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BucketPlace {
    /// The bucket.
    #[serde(flatten)]
    pub at: BucketRef,
    /// The name of the connection, or its identifier when it is no longer saved.
    pub connection_name: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
}

/// The arguments a feature was started with, as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> Cow<'_, JsonRecord> {
    match answers.get("args") {
        Some(Json::Object(args)) => Cow::Borrowed(args),
        _ => Cow::Owned(JsonRecord::new()),
    }
}

/// The connection a feature acts on, from its arguments or its target, with its name and whether it is read-only.
fn connection_of(context: &Context, args: &JsonRecord) -> Result<(ConnectionId, String, bool), Failure> {
    let id = text_of(args, "connection")
        .map(ConnectionId::from)
        .or_else(|| context.target.connection().cloned())
        .ok_or_else(|| Failure::new(format!("{} is started on a connection.", context.feature)))?;
    let saved = context.state.connections.saved.iter().find(|each| each.saved.id == id);
    let name = saved.map_or_else(|| id.as_str().to_owned(), |each| each.saved.name.clone());
    let read_only = saved.is_some_and(|each| each.saved.read_only);
    Ok((id, name, read_only))
}

/// The database a feature acts on: `args.database`, else the target's.
#[must_use]
pub fn database_of<'a>(context: &'a Context, args: &'a JsonRecord) -> Option<&'a str> {
    text_of(args, "database").or(match &context.target {
        Target::Database { database, .. } | Target::Collection { database, .. } => Some(database.as_str()),
        _ => None,
    })
}

/// The bucket a feature acts on: `args.connection`, `args.database` and `args.bucket`. Every control that starts a
/// feature of this area names them, so a start without them is a fault of the caller.
///
/// # Errors
/// When the feature is started on no connection, no database or no bucket.
pub fn bucket_place(context: &Context, answers: &Answers) -> Result<BucketPlace, Failure> {
    let args = start_args(answers);
    let (Some(database), Some(bucket)) = (database_of(context, &args), text_of(&args, "bucket")) else {
        return Err(Failure::new(format!("{} is started on a bucket.", context.feature)));
    };
    let (connection, connection_name, read_only) = connection_of(context, &args)?;
    Ok(BucketPlace {
        at: BucketRef { connection, database: database.to_owned(), bucket: bucket.to_owned() },
        connection_name,
        read_only,
    })
}

/// The database of a connection a feature acts on, for `gridfs.create-bucket`, with an empty bucket.
///
/// # Errors
/// When the feature is started on no connection or no database.
pub fn database_place(context: &Context, answers: &Answers) -> Result<BucketPlace, Failure> {
    let args = start_args(answers);
    let Some(database) = database_of(context, &args) else {
        return Err(Failure::new(format!("{} is started on a database.", context.feature)));
    };
    let (connection, connection_name, read_only) = connection_of(context, &args)?;
    Ok(BucketPlace {
        at: BucketRef {
            connection,
            database: database.to_owned(),
            bucket: text_of(&args, "bucket").unwrap_or_default().to_owned(),
        },
        connection_name,
        read_only,
    })
}

/// `Local › shop › fs`: the bucket as titles and messages write it.
#[must_use]
pub fn where_text(place: &BucketPlace) -> String {
    format!("{} › {} › {}", place.connection_name, place.at.database, place.at.bucket)
}

/// The arguments a bucket is named by, as the features of this area are started and read with.
#[must_use]
pub fn bucket_args(place: &BucketRef) -> JsonRecord {
    let mut args = JsonRecord::new();
    args.insert("connection".to_owned(), Json::from(place.connection.as_str()));
    args.insert("database".to_owned(), Json::from(place.database.as_str()));
    args.insert("bucket".to_owned(), Json::from(place.bucket.as_str()));
    args
}

/// The target of a bucket: its database.
#[must_use]
pub fn bucket_target(place: &BucketRef) -> Target {
    Target::Database { connection: place.connection.clone(), database: place.database.clone() }
}

/// `fs.files`.
#[must_use]
pub fn files_collection(bucket: &str) -> String {
    format!("{bucket}.files")
}

/// `fs.chunks`.
#[must_use]
pub fn chunks_collection(bucket: &str) -> String {
    format!("{bucket}.chunks")
}

/// How long a read or a write of this area may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const TIME_LIMIT_MS: u64 = 30_000;

/// One of the two collections of a bucket.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BucketPart {
    /// `fs.files`.
    Files,
    /// `fs.chunks`.
    Chunks,
}

/// A method called on a collection of the bucket, with its arguments and, for one that returns many documents, how
/// many at most.
#[must_use]
pub fn bucket_request(
    place: &BucketRef,
    part: BucketPart,
    method: &str,
    arguments: Vec<Json>,
    limit: Option<u64>,
) -> MongoRequest {
    MongoRequest {
        database: place.database.clone(),
        collection: Some(match part {
            BucketPart::Files => files_collection(&place.bucket),
            BucketPart::Chunks => chunks_collection(&place.bucket),
        }),
        method: method.to_owned(),
        arguments,
        limit,
        time_limit_ms: Some(TIME_LIMIT_MS),
        session: None,
    }
}

/// A step that writes to the bucket, written as the confirmation and the Log show it, the database being the plan's.
#[must_use]
pub fn bucket_step(place: &BucketRef, request: MongoRequest) -> EngineStep {
    let request = EngineRequest::Mongodb(request);
    let text = step_text(StepToWrite::Engine(&request), Some(&bucket_target(place)));
    EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
        fed: None,
    }
}

/// The refusal of a write through a read-only connection, with the code of the card that raises it, and its own
/// message or the one of the area.
#[must_use]
pub fn refused_read_only(place: &BucketPlace, code: &str, message: Option<String>) -> Option<Outcome> {
    place.read_only.then(|| refuse(code, message.unwrap_or_else(|| text::read_only(&place.connection_name))))
}

/// A file of a bucket, as `gridfs.list` returns it.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridFile {
    /// The `_id`, as canonical Extended JSON, with its type.
    pub id: Json,
    /// The `_id` in mongosh syntax: `ObjectId("65f1c0ffee0000000000a2c1")`, `"readme"`, `7`.
    pub id_text: String,
    /// `filename`; empty when missing.
    pub filename: String,
    /// `length`, in bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub length: f64,
    /// `chunkSize`, in bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub chunk_size: f64,
    /// `uploadDate`, in milliseconds since 1970; `None` when it is not a date.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub upload_date: Option<f64>,
    /// `metadata.contentType` when it is a text, else the `contentType` at the top, which older drivers wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// `metadata`, when the document has the field (`null` included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Json>,
    /// The files document as the server returned it (`FilesDocument`).
    pub document: JsonRecord,
}

/// A value in mongosh syntax on one line (`query.format`).
#[must_use]
pub fn one_line(value: &Json) -> String {
    formatted_value(value, Layout::OneLine)
}

/// The milliseconds of a date in canonical Extended JSON; `None` for any other value.
#[must_use]
pub fn date_of(value: Option<&Json>) -> Option<f64> {
    let inner = value?.as_object()?.get("$date")?;
    if let Json::String(text) = inner {
        let parsed = date_parse(text);
        return (!parsed.is_nan()).then_some(parsed);
    }
    number_of(Some(inner))
}

/// The content type a files document declares: `metadata.contentType` when it is a text, else the top one.
#[must_use]
pub fn declared_content_type(document: &JsonRecord) -> Option<&str> {
    let in_metadata =
        document.get("metadata").and_then(Json::as_object).and_then(|metadata| metadata.get("contentType"));
    if let Some(Json::String(text)) = in_metadata {
        return Some(text);
    }
    text_of(document, "contentType")
}

/// A file of a files document.
#[must_use]
pub fn file_of(document: &JsonRecord) -> GridFile {
    let id = document.get("_id").cloned().unwrap_or(Json::Null);
    GridFile {
        id_text: one_line(&id),
        id,
        filename: text_of(document, "filename").unwrap_or_default().to_owned(),
        length: number_of(document.get("length")).unwrap_or(0.0),
        chunk_size: number_of(document.get("chunkSize")).unwrap_or(0.0),
        upload_date: date_of(document.get("uploadDate")),
        content_type: declared_content_type(document).map(str::to_owned),
        metadata: document.get("metadata").cloned(),
        document: document.clone(),
    }
}

/// The `_id` of the file a feature is started on, as canonical Extended JSON.
///
/// # Errors
/// When the feature is started without `id`.
pub fn file_id_of(context: &Context, answers: &Answers) -> Result<Json, Failure> {
    start_args(answers)
        .get("id")
        .cloned()
        .ok_or_else(|| Failure::new(format!("{} is started on a file.", context.feature)))
}

/// A control of the page or the inspector: a feature it starts, or a text it copies.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum GridControl {
    /// A control that starts a feature.
    Start {
        /// Its label.
        label: String,
        /// Its tooltip.
        #[serde(skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        /// The control's identifier, written whole, as `data-feature` carries it.
        element: String,
        /// The feature it starts.
        feature: String,
        /// On what.
        target: Target,
        /// With what.
        args: Json,
    },
    /// A control that copies a text.
    Copy {
        /// Its label.
        label: String,
        /// The text.
        text: String,
    },
}

/// The identifiers of a control that starts a feature: its element, its feature and its tooltip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ControlIds<'a> {
    /// The control's identifier, written whole: `gridfs.download@row-menu`.
    pub element: &'a str,
    /// The feature: `gridfs.download`.
    pub feature: &'a str,
    /// Its tooltip.
    pub tooltip: Option<&'a str>,
}

/// A control that starts a feature on the bucket, with more arguments (the `_id` of a file).
#[must_use]
pub fn start_control(label: &str, ids: ControlIds<'_>, place: &BucketRef, args: JsonRecord) -> GridControl {
    let mut all = bucket_args(place);
    all.extend(args);
    GridControl::Start {
        label: label.to_owned(),
        tooltip: ids.tooltip.map(str::to_owned),
        element: ids.element.to_owned(),
        feature: ids.feature.to_owned(),
        target: bucket_target(place),
        args: Json::Object(all),
    }
}

/// The arguments of a feature started on one file: its `_id` with its type, and its name.
#[must_use]
pub fn file_args(file: &GridFile) -> JsonRecord {
    match json!({ "id": file.id, "filename": file.filename }) {
        Json::Object(args) => args,
        _ => JsonRecord::new(),
    }
}
