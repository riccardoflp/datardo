//! Ported from `src/main/transfer-writers.ts`
//!
//! The writers of a backup (`backup.create`) and, once its features are ported, of an export (`transfer.export`): the
//! documents read a batch at a time through the connection's client and written as they come, never a whole
//! collection in memory. An archive is written beside the chosen file as `<file>.part` and renamed once complete; a
//! folder backup is written in its new folder. Cancel stops after the batch being written, and a cancel or a failure
//! deletes what was written.
//!
//! The writer of an export waits for `transfer/export`, `transfer/csv-write` and `transfer/types`: a step that writes
//! one fails with *Not yet ported: transfer.export*.

use crate::connections::thrown;
use crate::files::io_thrown;
use base64::Engine as _;
use datardo_engines::{EngineReply, Engines};
use datardo_features::backup::archive_write::{Crc64, TERMINATOR, archive_prelude, namespace_header};
use datardo_features::backup::create::{BackupWriterArgs, WrittenCollection};
use datardo_features::backup::folder_layout::{backup_file_name, collection_file_names, metadata_text};
use datardo_features::backup::text::{BackupTotals, create_text};
use datardo_features::backup::types::{ArchiveCollection, BATCH_DOCUMENTS, BackupFormat};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::WorkChange;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::json;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// How long the close of a cursor may take once the read is over.
const CLOSE_CURSOR: Duration = Duration::from_secs(10);

fn written_io(error: &std::io::Error) -> Thrown {
    io_thrown(error)
}

/// A file being written, gzipped or not, that waits when the disk is slower than the reads.
pub struct Sink {
    file: tokio::io::BufWriter<tokio::fs::File>,
    gzip: Option<GzEncoder<Vec<u8>>>,
    /// The bytes given, before compression.
    pub written: u64,
}

impl Sink {
    /// A new file at `path`, replacing one there.
    ///
    /// # Errors
    /// The system's.
    pub async fn create(path: &Path, gzip: bool) -> Result<Self, Thrown> {
        let file = tokio::fs::File::create(path).await.map_err(|error| written_io(&error))?;
        Ok(Self {
            file: tokio::io::BufWriter::new(file),
            gzip: gzip.then(|| GzEncoder::new(Vec::new(), Compression::default())),
            written: 0,
        })
    }

    /// Writes bytes as they are, or gzipped.
    ///
    /// # Errors
    /// The system's.
    pub async fn write(&mut self, bytes: &[u8]) -> Result<(), Thrown> {
        self.written += bytes.len() as u64;
        let out = match &mut self.gzip {
            Some(gzip) => {
                gzip.write_all(bytes).map_err(|error| written_io(&error))?;
                std::mem::take(gzip.get_mut())
            }
            None => bytes.to_vec(),
        };
        self.file.write_all(&out).await.map_err(|error| written_io(&error))
    }

    /// Ends the file, once everything is on the disk.
    ///
    /// # Errors
    /// The system's.
    pub async fn close(mut self) -> Result<(), Thrown> {
        if let Some(gzip) = self.gzip.take() {
            let rest = gzip.finish().map_err(|error| written_io(&error))?;
            self.file.write_all(&rest).await.map_err(|error| written_io(&error))?;
        }
        self.file.flush().await.map_err(|error| written_io(&error))?;
        self.file.into_inner().sync_all().await.map_err(|error| written_io(&error))
    }
}

/// Raises Cancel between two batches.
fn stop_if_cancelled(cancel: &CancellationToken) -> Result<(), Thrown> {
    if cancel.is_cancelled() { Err(Thrown::cancelled()) } else { Ok(()) }
}

/// The documents of a read of `find` or `aggregate`, a batch at a time, each as its bytes as stored, through a cursor
/// kept by the client and closed by [`Batches::close`].
pub struct Batches<'a> {
    engines: &'a Engines,
    connection: ConnectionId,
    base: MongoRequest,
    cursor: Json,
    batch: u64,
    done: bool,
}

impl<'a> Batches<'a> {
    async fn send(&self, method: &str, arguments: Vec<Json>, cancel: &CancellationToken) -> Result<Json, Thrown> {
        let request = ConnectionRequest {
            connection: self.connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                method: method.to_owned(),
                arguments,
                limit: None,
                time_limit_ms: None,
                session: None,
                ..self.base.clone()
            }),
        };
        match self.engines.send(&request, cancel).await {
            Ok(EngineReply::Mongo(json)) => Ok(json),
            Ok(_) => Ok(Json::Null),
            Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
            Err(error) => Err(thrown(&error)),
        }
    }

    /// Opens the cursor of the request (`find` or `aggregate`), its options with `{ raw: true }`, read `batch`
    /// documents at a time.
    ///
    /// # Errors
    /// The engine's, or Cancel.
    pub async fn open(
        engines: &'a Engines,
        connection: &ConnectionId,
        request: &MongoRequest,
        batch: u64,
        cancel: &CancellationToken,
    ) -> Result<Self, Thrown> {
        let first = request.arguments.first().cloned().unwrap_or_else(|| json!({}));
        let mut options: JsonObject = request.arguments.get(1).and_then(Json::as_object).cloned().unwrap_or_default();
        options.insert("raw".to_owned(), Json::Bool(true));
        let mut batches = Self {
            engines,
            connection: connection.clone(),
            base: request.clone(),
            cursor: Json::Null,
            batch,
            done: false,
        };
        let opened =
            batches.send("openCursor", vec![json!(request.method), json!([first, options]), json!([])], cancel).await?;
        batches.cursor = opened.get("cursor").cloned().unwrap_or(Json::Null);
        Ok(batches)
    }

    /// The next batch, each document as its bytes; none once the cursor is exhausted.
    ///
    /// # Errors
    /// The engine's, or Cancel.
    pub async fn next(&mut self, cancel: &CancellationToken) -> Result<Option<Vec<Vec<u8>>>, Thrown> {
        if self.done {
            return Ok(None);
        }
        let count = json!({ "$numberInt": self.batch.to_string() });
        let read = self.send("cursorNextBytes", vec![self.cursor.clone(), count], cancel).await?;
        let documents: Vec<Vec<u8>> = read
            .get("documents")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|each| {
                        let text = each.get("$binary").and_then(|binary| binary.get("base64")).and_then(Json::as_str);
                        text.and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        if read.get("exhausted") != Some(&Json::Bool(false)) || documents.is_empty() {
            self.done = true;
        }
        Ok((!documents.is_empty()).then_some(documents))
    }

    /// Closes the cursor, whatever happened, waiting at most 10 seconds.
    pub async fn close(self) {
        let limit = CancellationToken::new();
        let _ = tokio::time::timeout(CLOSE_CURSOR, self.send("closeCursor", vec![self.cursor.clone()], &limit)).await;
    }
}

/// What a writer works with: the connections' clients, Cancel, and where it says how far it went.
pub struct WriteRun<'a> {
    /// The clients.
    pub engines: &'a Engines,
    /// Cancel.
    pub cancel: &'a CancellationToken,
    /// How far it went.
    pub progress: Option<Progress>,
}

impl WriteRun<'_> {
    fn say(&self, change: WorkChange) {
        if let Some(progress) = &self.progress {
            progress(change);
        }
    }

    /// The progress of a backup: *\<database\>.\<collection\>: \<n\> documents*.
    fn backup_progress(&self, collection: &WrittenCollection, documents: u64) {
        #[allow(clippy::cast_precision_loss)]
        let detail =
            create_text::progress(&format!("{}.{}", collection.database, collection.collection), documents as f64);
        self.say(WorkChange { detail: Some(detail), ..WorkChange::default() });
    }
}

/// The read of a collection's documents, all of them, as stored.
fn all_documents(collection: &WrittenCollection) -> MongoRequest {
    MongoRequest {
        database: collection.database.clone(),
        collection: Some(collection.collection.clone()),
        method: "find".to_owned(),
        arguments: vec![json!({}), json!({})],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// A view has no documents to read.
fn has_documents(collection: &WrittenCollection) -> bool {
    collection.type_ != "view"
}

/// What the documents of one collection came to: their count, their bytes and their checksum.
#[derive(Default)]
struct Counted {
    documents: u64,
    bytes: u64,
    checksum: Crc64,
}

/// The documents of one collection written to an archive, a block per batch, or to its `.bson` file; the cursor closed
/// at the end, whatever happened.
async fn write_documents(
    run: &WriteRun<'_>,
    sink: &mut Sink,
    connection: &ConnectionId,
    collection: &WrittenCollection,
    blocks: bool,
) -> Result<Counted, Thrown> {
    let mut counted = Counted::default();
    let mut batches =
        Batches::open(run.engines, connection, &all_documents(collection), BATCH_DOCUMENTS, run.cancel).await?;
    let read = async {
        while let Some(batch) = batches.next(run.cancel).await? {
            if blocks {
                sink.write(&namespace_header(&collection.database, &collection.collection, None)).await?;
            }
            for bytes in &batch {
                counted.checksum.update(bytes);
                sink.write(bytes).await?;
                counted.bytes += bytes.len() as u64;
            }
            if blocks {
                sink.write(&TERMINATOR).await?;
            }
            counted.documents += batch.len() as u64;
            run.backup_progress(collection, counted.documents);
            stop_if_cancelled(run.cancel)?;
        }
        Ok::<(), Thrown>(())
    }
    .await;
    batches.close().await;
    read.map(|()| counted)
}

#[allow(clippy::cast_precision_loss)]
fn totals(collections: usize, documents: u64, bytes: u64) -> BackupTotals {
    BackupTotals { collections: collections as f64, documents: documents as f64, bytes: bytes as f64 }
}

async fn write_archive(
    run: &WriteRun<'_>,
    part: &Path,
    connection: &ConnectionId,
    server_version: &str,
    collections: &[WrittenCollection],
) -> Result<BackupTotals, Thrown> {
    let mut sink = Sink::create(part, true).await?;
    let listed: Vec<ArchiveCollection> = collections
        .iter()
        .map(|each| ArchiveCollection {
            database: each.database.clone(),
            collection: each.collection.clone(),
            metadata: each.metadata.as_object().cloned().unwrap_or_default(),
            type_: each.type_.clone(),
        })
        .collect();
    sink.write(&archive_prelude(server_version, &listed)).await?;
    let (mut documents, mut bytes) = (0, 0);
    for collection in collections {
        run.backup_progress(collection, 0);
        let counted = if has_documents(collection) {
            write_documents(run, &mut sink, connection, collection, true).await?
        } else {
            Counted::default()
        };
        let checksum = counted.checksum.value();
        sink.write(&namespace_header(&collection.database, &collection.collection, Some(checksum))).await?;
        sink.write(&TERMINATOR).await?;
        documents += counted.documents;
        bytes += counted.bytes;
    }
    sink.close().await?;
    Ok(totals(collections.len(), documents, bytes))
}

async fn write_folder(
    run: &WriteRun<'_>,
    root: &Path,
    connection: &ConnectionId,
    format: BackupFormat,
    collections: &[WrittenCollection],
) -> Result<BackupTotals, Thrown> {
    let format = if format == BackupFormat::Gzip { BackupFormat::Gzip } else { BackupFormat::Plain };
    let gzip = format == BackupFormat::Gzip;
    let (mut documents, mut bytes) = (0, 0);
    for collection in collections {
        let folder = root.join(backup_file_name(&collection.database));
        tokio::fs::create_dir_all(&folder).await.map_err(|error| written_io(&error))?;
        let names = collection_file_names(&collection.collection, format);
        let mut metadata = Sink::create(&folder.join(&names.metadata), gzip).await?;
        let document = collection.metadata.as_object().cloned().unwrap_or_default();
        metadata.write(metadata_text(&document).as_bytes()).await?;
        metadata.close().await?;
        run.backup_progress(collection, 0);
        if has_documents(collection) {
            let mut sink = Sink::create(&folder.join(&names.documents), gzip).await?;
            let counted = write_documents(run, &mut sink, connection, collection, false).await?;
            sink.close().await?;
            documents += counted.documents;
            bytes += counted.bytes;
        }
    }
    Ok(totals(collections.len(), documents, bytes))
}

/// `backup.create`: an archive written to `<path>.part` then renamed, or a folder backup written in the new folder
/// `path`; what was written is deleted when it fails or is cancelled. `title` is what the status line says.
///
/// # Errors
/// Cancel, the engine's error or the system's.
pub async fn write_backup(
    run: &WriteRun<'_>,
    title: &str,
    path: &str,
    args: &BackupWriterArgs,
) -> Result<BackupTotals, Thrown> {
    let Some(plan) = &args.plan else {
        return Err(Thrown::message("Datardo backs up what was chosen: this backup names no collection."));
    };
    run.say(WorkChange { title: Some(title.to_owned()), ..WorkChange::default() });
    let cancelled_or = |error: Thrown| if run.cancel.is_cancelled() { Thrown::cancelled() } else { error };
    if args.format == BackupFormat::Archive {
        let part = PathBuf::from(format!("{path}.part"));
        let written = async {
            let done = write_archive(run, &part, &args.connection, &plan.server_version, &plan.collections).await?;
            tokio::fs::rename(&part, path).await.map_err(|error| written_io(&error))?;
            Ok(done)
        };
        return match written.await {
            Ok(done) => Ok(done),
            Err(error) => {
                let _ = tokio::fs::remove_file(&part).await;
                Err(cancelled_or(error))
            }
        };
    }
    // The new folder is made first, outside what a failure deletes: a folder already there is never touched.
    tokio::fs::create_dir(path).await.map_err(|error| written_io(&error))?;
    match write_folder(run, Path::new(path), &args.connection, args.format, &plan.collections).await {
        Ok(done) => Ok(done),
        Err(error) => {
            let _ = tokio::fs::remove_dir_all(path).await;
            Err(cancelled_or(error))
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::io::Read as _;

    mod sink {
        use super::*;

        #[tokio::test]
        async fn writes_bytes_gzipped_and_counts_them_before_compression() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("a.gz");
            let mut sink = Sink::create(&path, true).await.unwrap();
            sink.write(b"hello ").await.unwrap();
            sink.write(b"world").await.unwrap();
            assert_eq!(sink.written, 11);
            sink.close().await.unwrap();
            let mut plain = String::new();
            flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut plain).unwrap();
            assert_eq!(plain, "hello world");
        }
    }
}
