//! Ported from `src/main/gridfs.ts` (`writeChunks`) and `src/main/actions/gridfs.ts` (`openCopy`)
//!
//! `gridfs.write-chunks`: the chunks of one file of an upload, read from the disk 255 KB at a time and inserted one
//! after the other, saying how far the upload is at most every 200 ms; a cancel or a failure deletes the chunks it
//! wrote. Never a whole file in memory. And `gridfs.open-copy`: a copy of `gridfs.open` handed to the system's
//! application, only when it is a copy of this run's folder that a step of this session wrote, of a type of the list.

use crate::connections::{connection_name, is_read_only, thrown};
use crate::files::io_thrown;
use crate::gridfs::{PROGRESS_EVERY, is_copy};
use crate::opened_files::{OpenedAs, opened_as};
use crate::services::Services;
use base64::Engine as _;
use datardo_engines::EngineReply;
use datardo_features::gridfs::open::OPENED_EXTENSIONS;
use datardo_features::gridfs::text as gridfs_text;
use datardo_features::gridfs::types::{BucketPart, BucketRef, bucket_request};
use datardo_features::gridfs::upload::{progress_text, uploaded_text};
use datardo_features::gridfs::write::file::ChosenFile;
use datardo_features::gridfs::write::upload::{chunk_count, chunk_length};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_runner::steps::GuardRefusal;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::{ConnectionId, RefusalCode};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::state::runner::WorkChange;
use serde_json::json;
use std::io::SeekFrom;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// How long the insert of a chunk, and the deletion of the chunks of an upload that stopped, may take.
const CLEAN_UP: Duration = Duration::from_secs(30);

/// The chunks of one file of an upload, and where the file is in it.
struct Upload {
    place: BucketRef,
    id: Json,
    path: String,
    size: f64,
    where_: String,
    files: Vec<ChosenFile>,
    index: usize,
    skipped: usize,
}

fn text_in(fields: &JsonObject, name: &str) -> String {
    fields.get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn number_in(fields: &JsonObject, name: &str) -> f64 {
    fields.get(name).and_then(Json::as_f64).filter(|number| number.is_finite()).unwrap_or(0.0)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn count_in(fields: &JsonObject, name: &str) -> usize {
    number_in(fields, name).max(0.0) as usize
}

fn upload_of(args: &Json) -> Upload {
    let fields = args.as_object().cloned().unwrap_or_default();
    let files = match fields.get("files") {
        // The files of the upload as the texts of `gridfs.upload` take them.
        Some(Json::Array(files)) => files
            .iter()
            .filter_map(Json::as_object)
            .map(|each| ChosenFile {
                path: String::new(),
                name: text_in(each, "name"),
                size: number_in(each, "size"),
                id: Json::Null,
            })
            .collect(),
        _ => Vec::new(),
    };
    Upload {
        place: BucketRef {
            connection: ConnectionId::from(text_in(&fields, "connection")),
            database: text_in(&fields, "database"),
            bucket: text_in(&fields, "bucket"),
        },
        id: fields.get("id").cloned().unwrap_or(Json::Null),
        path: text_in(&fields, "path"),
        size: number_in(&fields, "size"),
        where_: text_in(&fields, "where"),
        files,
        index: count_in(&fields, "index"),
        skipped: count_in(&fields, "skipped"),
    }
}

/// *Uploaded 1 file (717 KB) to Local › shop › fs, cancelled.*: the files before this one are in the bucket.
fn cancelled_text(upload: &Upload) -> String {
    uploaded_text(&upload.files[..upload.index.min(upload.files.len())], &upload.where_, upload.skipped, true)
}

/// Says the progress: the first time at once, then at most every 200 ms, and the last time always.
struct Throttled {
    progress: Option<Progress>,
    said: Option<Instant>,
}

impl Throttled {
    fn say(&mut self, detail: String, last: bool) {
        let now = Instant::now();
        let Some(progress) = &self.progress else { return };
        if last || self.said.is_none_or(|said| now.duration_since(said) >= PROGRESS_EVERY) {
            self.said = Some(now);
            progress(WorkChange { detail: Some(detail), ..WorkChange::default() });
        }
    }
}

/// Sends a request on the bucket's connection, with a cancel of its own that only [`CLEAN_UP`] ends: a chunk being
/// sent is not stopped by the user's cancel, which would leave its insert to land after the chunks are deleted.
async fn send_whole(services: &Services, connection: &ConnectionId, request: MongoRequest) -> Result<Json, Thrown> {
    let request = ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(request) };
    let cancel = CancellationToken::new();
    match tokio::time::timeout(CLEAN_UP, services.engines.send(&request, &cancel)).await {
        Ok(Ok(EngineReply::Mongo(reply))) => Ok(reply),
        Ok(Ok(_)) => Ok(Json::Null),
        Ok(Err(error)) => Err(thrown(&error)),
        Err(_) => Err(Thrown::message("The server did not answer within 30 seconds.")),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn as_index(number: f64) -> u64 {
    number.max(0.0) as u64
}

/// Reads the chunk `n` of the file from the disk: exactly its bytes, or an error when the file has fewer.
async fn read_chunk(file: &mut tokio::fs::File, upload: &Upload, n: f64) -> Result<Vec<u8>, Thrown> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length = chunk_length(upload.size, n) as usize;
    file.seek(SeekFrom::Start(as_index(n * chunk_length(upload.size, 0.0))))
        .await
        .map_err(|error| io_thrown(&error))?;
    let mut buffer = vec![0; length];
    let mut read = 0;
    while read < length {
        let more = file.read(&mut buffer[read..]).await.map_err(|error| io_thrown(&error))?;
        if more == 0 {
            return Err(Thrown::message(gridfs_text::upload::changed(&upload.path)));
        }
        read += more;
    }
    Ok(buffer)
}

/// Inserts the chunks of the file, one after the other, saying how far the upload is.
async fn insert_chunks(
    services: &Services,
    upload: &Upload,
    cancel: &CancellationToken,
    progress: Option<Progress>,
) -> Result<(), Thrown> {
    let mut say = Throttled { progress, said: None };
    let before: f64 = upload.files.iter().take(upload.index).map(|each| each.size).sum();
    let mut file = tokio::fs::File::open(&upload.path).await.map_err(|error| io_thrown(&error))?;
    let chunks = as_index(chunk_count(upload.size));
    for n in 0..chunks {
        #[allow(clippy::cast_precision_loss)]
        let n = n as f64;
        say.say(progress_text(&upload.files, upload.index, before + n * chunk_length(upload.size, 0.0)), false);
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let data = base64::engine::general_purpose::STANDARD.encode(read_chunk(&mut file, upload, n).await?);
        let chunk = json!({
            "files_id": upload.id,
            "n": { "$numberInt": datardo_shared::js::js_number_text(n) },
            "data": { "$binary": { "base64": data, "subType": "00" } },
        });
        let insert = bucket_request(&upload.place, BucketPart::Chunks, "insertOne", vec![chunk], None);
        send_whole(services, &upload.place.connection, insert).await?;
    }
    say.say(progress_text(&upload.files, upload.index, before + upload.size), true);
    // A cancel that came with the last chunk stops the file here, before its files document is written.
    if cancel.is_cancelled() {
        return Err(Thrown::cancelled());
    }
    Ok(())
}

/// `gridfs.write-chunks`: the chunks of one file; a cancel or a failure deletes those written.
///
/// # Errors
/// The refusal `gridfs.upload/read-only`, the server's or the system's error, or a cancel that says what was uploaded.
pub async fn write_chunks(
    services: Arc<Services>,
    args: Json,
    cancel: CancellationToken,
    progress: Option<Progress>,
) -> Result<Json, Thrown> {
    let upload = upload_of(&args);
    let connection = upload.place.connection.clone();
    if is_read_only(&services, &connection) {
        // The guard of the runner asks only of engine steps: this one, which writes, asks itself (R5.2).
        let refusal = GuardRefusal {
            code: RefusalCode::from("gridfs.upload/read-only"),
            message: gridfs_text::read_only(&connection_name(&services, &connection)),
        };
        return Err(refusal.thrown());
    }
    if let Some(progress) = &progress {
        progress(WorkChange {
            title: Some(gridfs_text::upload::progress_title(&upload.where_)),
            ..WorkChange::default()
        });
    }
    if let Err(error) = insert_chunks(&services, &upload, &cancel, progress).await {
        let filter = json!({ "files_id": upload.id });
        let delete = bucket_request(&upload.place, BucketPart::Chunks, "deleteMany", vec![filter], None);
        // The chunks written are deleted whatever stopped the upload; a deletion that fails changes nothing more.
        let _ = send_whole(&services, &connection, delete).await;
        return Err(if cancel.is_cancelled() { Thrown::cancelled_saying(cancelled_text(&upload)) } else { error });
    }
    Ok(json!({ "insertedCount": js_number(chunk_count(upload.size)) }))
}

/// `gridfs.open-copy` `{ path }`: the copy opened with the system's application. Its type is checked once more here,
/// whatever the plan says (D42, T20): only a copy of this run's folder that a step of this session wrote, of a type of
/// the list, is handed to the system (R14.10); any other path is refused.
///
/// # Errors
/// *Datardo doesn't open files of this type: download it instead.*, or the system's error.
pub fn open_copy(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let path = args.as_object().map(|fields| text_in(fields, "path")).unwrap_or_default();
    let opened = opened_as(services, &path, &["gridfs.download"], &OPENED_EXTENSIONS);
    if !is_copy(services, &path) || opened != OpenedAs::Open {
        return Err(Thrown::message(gridfs_text::open::TYPE));
    }
    services.shell.open_path(&path).map_err(Thrown::message)?;
    Ok(Json::Null)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod gridfs_upload {
        use super::*;

        #[test]
        fn says_what_was_uploaded_before_a_cancel() {
            let args = json!({
                "connection": "c-local", "database": "shop", "bucket": "fs", "where": "Local › shop › fs",
                "path": "/home/ada/b.png", "size": 3, "index": 1, "skipped": 0,
                "files": [{ "name": "a.png", "size": 734_003 }, { "name": "b.png", "size": 3 }],
            });
            let upload = upload_of(&args);
            assert_eq!(upload.index, 1);
            assert_eq!(cancelled_text(&upload), uploaded_text(&upload.files[..1], "Local › shop › fs", 0, true));
        }

        #[tokio::test]
        async fn reads_each_chunk_whole_and_says_when_the_file_has_fewer_bytes() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("logo.png");
            std::fs::write(&path, vec![7u8; 300_000]).unwrap();
            let path_text = path.to_string_lossy().into_owned();
            let upload = upload_of(&json!({ "path": path_text, "size": 300_000 }));
            let mut file = tokio::fs::File::open(&path).await.unwrap();
            assert_eq!(read_chunk(&mut file, &upload, 0.0).await.unwrap().len(), 261_120);
            assert_eq!(read_chunk(&mut file, &upload, 1.0).await.unwrap().len(), 38_880);
            let grown = upload_of(&json!({ "path": path_text, "size": 600_000 }));
            let failed = read_chunk(&mut file, &grown, 2.0).await.unwrap_err();
            assert_eq!(failed.text(), gridfs_text::upload::changed(&path_text));
        }
    }
}
