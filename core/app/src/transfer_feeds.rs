//! Ported from `src/main/transfer-feeds.ts`
//!
//! The documents of the runner's fed steps (`DocumentsFeed`), read in the core a batch at a time, never a whole
//! collection or file at once: the documents of a collection through a kept cursor, read as stored; those of an
//! archive, in one pass over the file for all the steps fed from it; those of a `.bson` or `.bson.gz` file; and
//! documents the plan holds already. Gzip is recognized from the first bytes of a file.
//!
//! The TypeScript read with async generators. Here a file is read in a blocking thread, through the synchronous
//! readers of `backup/archive-read`, and the batches come through a channel of one: the next batch is read only once
//! the last one is taken, as the generators did. These are plain functions, which the runner's feeds port calls
//! ([`read_feeds`], through `ports::FeedsPort`). Generated documents are made in a blocking thread too, from the
//! analysis of a sample and the options of `transfer.generate-values` (`transfer_generated.rs`).

use crate::connections::thrown;
use crate::transfer_generated::{Generated, generated_batches};
use crate::transfer_writers::Batches;
use datardo_engines::Engines;
use datardo_engines::mongodb::document_of_bytes;
use datardo_features::backup::archive_read::{ArchiveSource, Chunks, FramesOf, bson_frames, is_gzip, read_archive};
use datardo_features::backup::types::{ArchiveItem, DocumentsFeed, FeedBatches};
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Decided, Failure};
use datardo_shared::json::Json;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::mpsc;

/// The bytes read from a file at a time.
const PIECE: usize = 64 * 1024;

/// What a read says when it was cancelled; the caller tells Cancel from it by its token.
const CANCELLED: &str = "Cancelled.";

/// A batch of documents of one of the feeds read together, by its index: the runner's.
pub use datardo_runner::ports::FedBatch;

/// What a read of the feeds gives: each batch, or why the reading stopped.
pub type FedBatches = mpsc::Receiver<Result<FedBatch, Thrown>>;

fn io_failure(error: &io::Error) -> Failure {
    Failure::new(error.to_string())
}

/// The bytes of a file, a piece at a time; a cancel ends them with a failure.
pub fn file_chunks(path: &Path, cancel: CancellationToken) -> Chunks<'static> {
    let mut file = Some(File::open(path));
    let mut ended = false;
    Box::new(std::iter::from_fn(move || {
        if ended {
            return None;
        }
        if cancel.is_cancelled() {
            ended = true;
            return Some(Err(Failure::new(CANCELLED)));
        }
        let opened = match file.take()? {
            Ok(opened) => opened,
            Err(error) => {
                ended = true;
                return Some(Err(io_failure(&error)));
            }
        };
        let mut opened = opened;
        let mut piece = vec![0; PIECE];
        match opened.read(&mut piece) {
            Ok(0) => None,
            Ok(read) => {
                piece.truncate(read);
                file = Some(Ok(opened));
                Some(Ok(piece))
            }
            Err(error) => {
                ended = true;
                Some(Err(io_failure(&error)))
            }
        }
    }))
}

/// Pieces of bytes read as one stream.
struct ChunksReader<'a> {
    chunks: Chunks<'a>,
    piece: Vec<u8>,
    at: usize,
}

impl Read for ChunksReader<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.piece.len() {
            match self.chunks.next() {
                None => return Ok(0),
                Some(Ok(piece)) => {
                    self.piece = piece;
                    self.at = 0;
                }
                Some(Err(failure)) => return Err(io::Error::other(failure.message)),
            }
        }
        let count = into.len().min(self.piece.len() - self.at);
        into[..count].copy_from_slice(&self.piece[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

/// Bytes gunzipped as they are read.
pub fn gunzipped(chunks: Chunks<'_>) -> Chunks<'_> {
    let mut decoder = flate2::read::MultiGzDecoder::new(ChunksReader { chunks, piece: Vec::new(), at: 0 });
    let mut ended = false;
    Box::new(std::iter::from_fn(move || {
        if ended {
            return None;
        }
        let mut piece = vec![0; PIECE];
        match decoder.read(&mut piece) {
            Ok(0) => None,
            Ok(read) => {
                piece.truncate(read);
                Some(Ok(piece))
            }
            Err(error) => {
                ended = true;
                Some(Err(io_failure(&error)))
            }
        }
    }))
}

/// The bytes of a file, gunzipped when its first two bytes say it is gzipped.
pub fn plain_bytes(mut chunks: Chunks<'_>) -> Chunks<'_> {
    let Some(first) = chunks.next() else {
        return Box::new(std::iter::empty());
    };
    let gzipped = first.as_ref().is_ok_and(|piece| is_gzip(piece));
    let all: Chunks<'_> = Box::new(std::iter::once(first).chain(chunks));
    if gzipped { gunzipped(all) } else { all }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// An archive as `backup.archive-read` reads it, from a file on the disk.
#[must_use]
pub fn archive_source<'a>(
    path: &Path,
    cancel: CancellationToken,
    on_bytes: Option<Box<dyn FnMut(usize) + 'a>>,
) -> ArchiveSource<'a> {
    ArchiveSource { name: name_of(path), chunks: file_chunks(path, cancel), gunzip: Box::new(gunzipped), on_bytes }
}

/// The documents of a `.bson` or `.bson.gz` file, each as its bytes.
pub fn bson_file_documents(path: &Path, cancel: CancellationToken) -> impl Iterator<Item = Decided<Vec<u8>>> {
    bson_frames(plain_bytes(file_chunks(path, cancel)), &name_of(path), FramesOf::Bson)
        .filter_map(|frame| frame.transpose())
}

/// Gathers the documents of each feed into batches of at most so many documents and bytes.
pub struct Batcher {
    pending: Vec<Vec<Json>>,
    sizes: Vec<u64>,
    batches: FeedBatches,
}

impl Batcher {
    /// The batches of `count` feeds.
    #[must_use]
    pub fn new(count: usize, batches: FeedBatches) -> Self {
        Self { pending: vec![Vec::new(); count], sizes: vec![0; count], batches }
    }

    /// Adds a document; the batch of its feed, when it is full.
    pub fn add(&mut self, feed: usize, document: Json, bytes: u64) -> Option<FedBatch> {
        let pending = self.pending.get(feed)?;
        let size = self.sizes.get(feed).copied().unwrap_or(0);
        let before = self.batches.bytes.is_some_and(|most| !pending.is_empty() && size + bytes > most);
        let flushed = if before { self.flush(feed) } else { None };
        if let Some(pending) = self.pending.get_mut(feed) {
            pending.push(document);
        }
        if let Some(size) = self.sizes.get_mut(feed) {
            *size += bytes;
        }
        if flushed.is_some() {
            return flushed;
        }
        let count = self.pending.get(feed).map_or(0, Vec::len) as u64;
        if count >= self.batches.documents { self.flush(feed) } else { None }
    }

    /// The documents of a feed not given yet; none when there are none.
    pub fn flush(&mut self, feed: usize) -> Option<FedBatch> {
        let documents = std::mem::take(self.pending.get_mut(feed)?);
        if let Some(size) = self.sizes.get_mut(feed) {
            *size = 0;
        }
        (!documents.is_empty()).then_some(FedBatch { feed, documents })
    }

    /// What every feed has not given yet.
    pub fn flush_all(&mut self) -> Vec<FedBatch> {
        (0..self.pending.len()).filter_map(|feed| self.flush(feed)).collect()
    }
}

/// What a batch is given to: false once nobody takes them any more.
pub type Give<'a> = dyn FnMut(FedBatch) -> bool + 'a;

/// A failure of a read, or Cancel when the read was cancelled.
fn stopped(failure: Failure, cancel: &CancellationToken) -> Thrown {
    if cancel.is_cancelled() { Thrown::cancelled() } else { Thrown::message(failure.message) }
}

fn document_of(bytes: &[u8]) -> Result<Json, Thrown> {
    document_of_bytes(bytes).map_err(|error| thrown(&error))
}

/// One archive feed: the archive, and the collection read from it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ArchiveFeed {
    /// The archive.
    pub path: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The documents of the archive feeds of one file, in one pass; it blocks while it reads.
///
/// # Errors
/// What the archive reading says, a document that is not BSON, or Cancel.
pub fn archive_batches(
    feeds: &[ArchiveFeed],
    batches: FeedBatches,
    cancel: &CancellationToken,
    give: &mut Give<'_>,
) -> Result<(), Thrown> {
    let Some(first) = feeds.first() else { return Ok(()) };
    let by_namespace: HashMap<String, usize> = feeds
        .iter()
        .enumerate()
        .map(|(index, feed)| (format!("{}.{}", feed.database, feed.collection), index))
        .collect();
    let mut batcher = Batcher::new(feeds.len(), batches);
    for item in read_archive(archive_source(Path::new(&first.path), cancel.clone(), None)) {
        let item = item.map_err(|failure| stopped(failure, cancel))?;
        let (database, collection) = match &item {
            ArchiveItem::Document { database, collection, .. } | ArchiveItem::End { database, collection } => {
                (database, collection)
            }
        };
        let Some(&feed) = by_namespace.get(&format!("{database}.{collection}")) else { continue };
        let batch = match &item {
            ArchiveItem::Document { bytes, .. } => batcher.add(feed, document_of(&bytes.0)?, bytes.0.len() as u64),
            ArchiveItem::End { .. } => batcher.flush(feed),
        };
        if let Some(batch) = batch
            && !give(batch)
        {
            return Ok(());
        }
    }
    for batch in batcher.flush_all() {
        if !give(batch) {
            break;
        }
    }
    Ok(())
}

/// The documents of a `.bson` or `.bson.gz` file; it blocks while it reads.
///
/// # Errors
/// What the file reading says, a document that is not BSON, or Cancel.
pub fn bson_batches(
    path: &Path,
    batches: FeedBatches,
    cancel: &CancellationToken,
    give: &mut Give<'_>,
) -> Result<(), Thrown> {
    let mut batcher = Batcher::new(1, batches);
    for bytes in bson_file_documents(path, cancel.clone()) {
        let bytes = bytes.map_err(|failure| stopped(failure, cancel))?;
        if let Some(batch) = batcher.add(0, document_of(&bytes)?, bytes.len() as u64)
            && !give(batch)
        {
            return Ok(());
        }
    }
    for batch in batcher.flush_all() {
        if !give(batch) {
            break;
        }
    }
    Ok(())
}

/// The documents the plan holds, in batches.
#[must_use]
pub fn documents_batches(documents: &[Json], batches: FeedBatches) -> Vec<FedBatch> {
    let mut batcher = Batcher::new(1, batches);
    let mut all: Vec<FedBatch> = documents.iter().filter_map(|document| batcher.add(0, document.clone(), 0)).collect();
    all.extend(batcher.flush_all());
    all
}

/// The documents of a collection matching a filter, read through a kept cursor `batch` at a time, as stored.
async fn query_batches(
    engines: &Engines,
    feed: (&datardo_shared::ids::ConnectionId, &str, &str, &Json),
    batches: FeedBatches,
    cancel: &CancellationToken,
    given: &mpsc::Sender<Result<FedBatch, Thrown>>,
) -> Result<(), Thrown> {
    let (connection, database, collection, filter) = feed;
    let request = MongoRequest {
        database: database.to_owned(),
        collection: Some(collection.to_owned()),
        method: "find".to_owned(),
        arguments: vec![filter.clone()],
        limit: None,
        time_limit_ms: None,
        session: None,
    };
    let mut cursor = Batches::open(engines, connection, &request, batches.documents, cancel).await?;
    let read = async {
        while let Some(read) = cursor.next(cancel).await? {
            let documents = read.iter().map(|bytes| document_of(bytes)).collect::<Result<Vec<_>, _>>()?;
            if given.send(Ok(FedBatch { feed: 0, documents })).await.is_err() {
                break;
            }
        }
        Ok(())
    }
    .await;
    cursor.close().await;
    read
}

/// A read in a blocking thread, its batches sent as they are read.
fn blocking(
    given: mpsc::Sender<Result<FedBatch, Thrown>>,
    cancel: CancellationToken,
    read: impl FnOnce(&CancellationToken, &mut Give<'_>) -> Result<(), Thrown> + Send + 'static,
) {
    drop(tokio::task::spawn_blocking(move || {
        let sender = given.clone();
        let mut give = move |batch: FedBatch| sender.blocking_send(Ok(batch)).is_ok();
        if let Err(error) = read(&cancel, &mut give) {
            let _ = given.blocking_send(Err(error));
        }
    }));
}

/// The batches of the feeds of a fed step: all the feeds of one archive, read together, or one feed of another kind.
/// The read starts at once and waits while the last batch is not taken; dropping the receiver stops it.
///
/// # Errors
/// Feeds that cannot be read together.
pub fn read_feeds(
    engines: &Arc<Engines>,
    feeds: Vec<DocumentsFeed>,
    batches: FeedBatches,
    cancel: &CancellationToken,
) -> Result<FedBatches, Thrown> {
    let archives: Vec<ArchiveFeed> = feeds
        .iter()
        .filter_map(|feed| match feed {
            DocumentsFeed::Archive { path, database, collection } => {
                Some(ArchiveFeed { path: path.clone(), database: database.clone(), collection: collection.clone() })
            }
            _ => None,
        })
        .collect();
    let (given, taken) = mpsc::channel(1);
    let cancel = cancel.clone();
    if archives.len() == feeds.len() {
        blocking(given, cancel, move |cancel, give| archive_batches(&archives, batches, cancel, give));
        return Ok(taken);
    }
    let mut feeds = feeds;
    let only = match (feeds.len(), feeds.pop()) {
        (1, Some(only)) if !matches!(only, DocumentsFeed::Archive { .. }) => only,
        _ => return Err(Thrown::message("Datardo reads together only the feeds of one archive.")),
    };
    match only {
        DocumentsFeed::Bson { path } => {
            blocking(given, cancel, move |cancel, give| bson_batches(Path::new(&path), batches, cancel, give));
        }
        DocumentsFeed::Query { connection, database, collection, filter } => {
            let engines = Arc::clone(engines);
            tokio::spawn(async move {
                let feed = (&connection, database.as_str(), collection.as_str(), &filter);
                if let Err(error) = query_batches(&engines, feed, batches, &cancel, &given).await {
                    let _ = given.send(Err(error)).await;
                }
            });
        }
        DocumentsFeed::Documents { documents } => {
            tokio::spawn(async move {
                for batch in documents_batches(&documents, batches) {
                    if given.send(Ok(batch)).await.is_err() {
                        break;
                    }
                }
            });
        }
        DocumentsFeed::Generated { analysis, options, count } => {
            blocking(given, cancel, move |cancel, give| {
                generated_batches(&Generated { analysis, options, count }, batches, cancel, give)
            });
        }
        DocumentsFeed::Archive { .. } => {}
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use serde_json::json;
    use std::io::Write as _;

    fn bson_of(document: &Json) -> Vec<u8> {
        datardo_engines::mongodb::bson_bytes(document).unwrap()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn numbers(count: i32) -> Vec<Json> {
        (0..count).map(|n| json!({ "n": { "$numberInt": n.to_string() } })).collect()
    }

    fn all_of(batches: Vec<FedBatch>) -> Vec<Json> {
        batches.into_iter().flat_map(|batch| batch.documents).collect()
    }

    mod transfer_feeds {
        use super::*;

        #[test]
        fn cuts_documents_into_batches_of_so_many_documents_and_bytes() {
            let batches = documents_batches(&numbers(5), FeedBatches { documents: 2, bytes: None });
            assert_eq!(batches.iter().map(|batch| batch.documents.len()).collect::<Vec<_>>(), vec![2, 2, 1]);
            let mut batcher = Batcher::new(1, FeedBatches { documents: 10, bytes: Some(10) });
            assert_eq!(batcher.add(0, json!(1), 6), None);
            let flushed = batcher.add(0, json!(2), 6).unwrap();
            assert_eq!(flushed.documents, vec![json!(1)], "the batch is given before it grows past its bytes");
            assert_eq!(batcher.flush_all(), vec![FedBatch { feed: 0, documents: vec![json!(2)] }]);
            assert_eq!(batcher.add(3, json!(1), 1), None, "a feed that is not there takes nothing");
        }

        #[test]
        fn reads_the_documents_of_a_bson_file_gzipped_or_not() {
            let folder = tempfile::tempdir().unwrap();
            let bytes: Vec<u8> = numbers(3).iter().flat_map(bson_of).collect();
            let plain = folder.path().join("orders.bson");
            let gzipped = folder.path().join("orders.bson.gz");
            std::fs::write(&plain, &bytes).unwrap();
            std::fs::write(&gzipped, gzip(&bytes)).unwrap();
            for path in [plain, gzipped] {
                let mut read = Vec::new();
                let mut give = |batch: FedBatch| {
                    read.push(batch);
                    true
                };
                let batches = FeedBatches { documents: 2, bytes: None };
                bson_batches(&path, batches, &CancellationToken::new(), &mut give).unwrap();
                assert_eq!(read.len(), 2);
                assert_eq!(all_of(read), numbers(3));
            }
        }

        #[test]
        fn says_why_a_file_could_not_be_read_and_stops_on_cancel() {
            let folder = tempfile::tempdir().unwrap();
            let mut give = |_: FedBatch| true;
            let batches = FeedBatches { documents: 2, bytes: None };
            let missing = bson_batches(&folder.path().join("gone.bson"), batches, &CancellationToken::new(), &mut give);
            assert!(matches!(missing, Err(Thrown::Error(_))), "{missing:?}");
            let path = folder.path().join("orders.bson");
            std::fs::write(&path, numbers(3).iter().flat_map(bson_of).collect::<Vec<u8>>()).unwrap();
            let cancel = CancellationToken::new();
            cancel.cancel();
            let cancelled = bson_batches(&path, batches, &cancel, &mut give).unwrap_err();
            assert!(cancelled.is_cancelled());
        }

        #[test]
        fn gunzips_bytes_split_across_pieces() {
            let zipped = gzip(b"hello, feeds");
            let pieces: Chunks<'_> =
                Box::new(zipped.chunks(3).map(|piece| Ok(piece.to_vec())).collect::<Vec<_>>().into_iter());
            let plain: Vec<u8> = plain_bytes(pieces).flat_map(Result::unwrap).collect();
            assert_eq!(plain, b"hello, feeds");
        }

        #[tokio::test]
        async fn gives_the_documents_of_the_plan_through_the_channel() {
            let feeds = vec![DocumentsFeed::Documents { documents: numbers(3) }];
            let batches = FeedBatches { documents: 2, bytes: None };
            let mut taken = read_feeds(&Engines::new(), feeds, batches, &CancellationToken::new()).unwrap();
            let mut read = Vec::new();
            while let Some(batch) = taken.recv().await {
                read.push(batch.unwrap());
            }
            assert_eq!(all_of(read), numbers(3));
            let mixed = vec![
                DocumentsFeed::Bson { path: "a.bson".to_owned() },
                DocumentsFeed::Documents { documents: Vec::new() },
            ];
            assert!(read_feeds(&Engines::new(), mixed, batches, &CancellationToken::new()).is_err());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn generates_the_documents_asked_from_the_analysis_and_the_seed() {
            use datardo_features::transfer::generate::sample::analyze_sample;
            let sample: Vec<_> = (1..=3)
                .map(|n| json!({ "_id": { "$numberInt": n.to_string() }, "status": "paid" }))
                .filter_map(|document| document.as_object().cloned())
                .collect();
            let analysis = serde_json::to_value(analyze_sample(&sample)).unwrap();
            let options = json!({ "seed": "orders", "now": 1_700_000_000_000_i64 });
            let feeds =
                || vec![DocumentsFeed::Generated { analysis: analysis.clone(), options: options.clone(), count: 5 }];
            let batches = FeedBatches { documents: 2, bytes: None };
            let read = |feeds| async move {
                let mut taken = read_feeds(&Engines::new(), feeds, batches, &CancellationToken::new()).unwrap();
                let mut read = Vec::new();
                while let Some(batch) = taken.recv().await {
                    read.push(batch.unwrap());
                }
                read
            };
            let first = read(feeds()).await;
            assert_eq!(first.iter().map(|batch| batch.documents.len()).collect::<Vec<_>>(), [2, 2, 1]);
            assert!(all_of(first.clone()).iter().all(|document| document.get("status").is_some()));
            // The same seed makes the same documents.
            assert_eq!(all_of(read(feeds()).await), all_of(first));
            let unreadable = vec![DocumentsFeed::Generated { analysis: json!({}), options, count: 1 }];
            let mut taken = read_feeds(&Engines::new(), unreadable, batches, &CancellationToken::new()).unwrap();
            let failed = taken.recv().await.unwrap().unwrap_err();
            assert_eq!(failed.text(), "The analysis of the documents to generate cannot be read.");
        }
    }
}
