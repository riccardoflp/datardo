//! Ported from `src/main/gridfs.ts`
//!
//! What the GridFS area does in the core, through the connections' clients and the disk, never with a whole file in
//! memory:
//!
//! - the writer of `gridfs.download` (and of the copy of `gridfs.open`): the file's chunks, in order, through the
//!   driver's GridFS bucket (`openDownload` of the engine), written beside the target as `<file>.part` and renamed once
//!   complete; a cancel or a failure deletes the part, and the file at the path, if any, stays as it was;
//! - `gridfs.check-files`: the first step of an upload, which stops it when a file chosen can no longer be read, or
//!   has changed size, before anything is deleted or written.
//!
//! Each says how far it is at most every 200 ms (`runner.progress`). The copies of `gridfs.open` are kept in a folder
//! of this run's own in the system's temporary folder, `datardo-gridfs-` and six random characters, readable by the
//! user alone, made at the first **Open** and deleted when Datardo quits (T20, R14.11).
//!
//! `gridfs.write-chunks`, the chunks of an upload, waits for the features it is made with (`gridfs/types`,
//! `gridfs/write/upload`, `gridfs/upload`) and is not yet ported.

use crate::connections::thrown;
use crate::services::Services;
use crate::stores::lock;
use base64::Engine as _;
use datardo_engines::{EngineReply, Engines};
use datardo_features::gridfs::size_text::size_text;
use datardo_features::gridfs::text as gridfs_text;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::WorkChange;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// The progress of a long step is said at most every 200 ms (`gridfs.upload`, `gridfs.download`).
pub const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// How long the end of a download that stopped may take.
const CLEAN_UP: Duration = Duration::from_secs(30);

/// The start of the name of the folders of the copies; the older versions wrote `datardo-gridfs` alone.
const COPIES_PREFIX: &str = "datardo-gridfs-";

/// The folders of copies in use in this process, which the cleanup at start leaves alone: as the TypeScript kept the
/// folder of its run in its module, of which one process has one.
static IN_USE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Whether a name is that of a folder of copies a quit could not delete, or the one of the older versions:
/// `datardo-gridfs[-xxxxxx]`.
fn is_left_copies_name(name: &str) -> bool {
    match name.strip_prefix("datardo-gridfs") {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('-')
            .is_some_and(|random| random.len() == 6 && random.chars().all(|each| each.is_ascii_alphanumeric())),
        None => false,
    }
}

/// The user this Datardo runs as, from a file it has just made.
#[cfg(unix)]
fn own_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    static UID: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *UID.get_or_init(|| tempfile::tempfile().ok().and_then(|file| file.metadata().ok()).map(|found| found.uid()))
}

/// Whether what is at a path belongs to the user this Datardo runs as; always on Windows, whose temporary folder is
/// the user's own.
#[cfg(unix)]
fn is_own(found: &std::fs::Metadata, private: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    own_uid().is_none_or(|uid| found.uid() == uid && (!private || found.mode() & 0o077 == 0))
}

#[cfg(not(unix))]
fn is_own(_found: &std::fs::Metadata, _private: bool) -> bool {
    true
}

/// Whether a path is a folder of the user's own, not a link, that nobody else may read or write.
fn is_own_folder(path: &Path) -> bool {
    // Gone, during the run (a cleanup of the temporary folder): a new one is made.
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir() && !found.is_symlink() && is_own(&found, true))
}

/// The folder of the copies `gridfs.open` writes: made at the first **Open** of this run in `base` (the system's
/// temporary folder) with a name nobody can know in advance, `datardo-gridfs-` and six random characters, readable by
/// the user alone; made again, with a new name, when it has gone during the run. A folder another user made, or a
/// link, is never used.
///
/// # Errors
/// The system's, when the folder cannot be made.
pub fn copies_folder(services: &Services, base: &Path) -> std::io::Result<PathBuf> {
    let mut copies = lock(&services.gridfs_copies);
    if let Some(folder) = copies.as_ref().filter(|folder| is_own_folder(folder)) {
        return Ok(folder.clone());
    }
    // A new folder with six random characters and the mode 0700, which fails rather than reuse one.
    let mut builder = tempfile::Builder::new();
    builder.prefix(COPIES_PREFIX).rand_bytes(6);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let made = builder.tempdir_in(base)?.keep();
    lock(&IN_USE).push(made.clone());
    *copies = Some(made.clone());
    Ok(made)
}

/// A path as compared with the folder of the copies: absolute, without `.` and `..`.
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut clean = PathBuf::new();
    for part in absolute.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other),
        }
    }
    clean
}

/// Whether a path is inside the folder of the copies of this run.
#[must_use]
pub fn is_copy(services: &Services, path: &str) -> bool {
    let copies = lock(&services.gridfs_copies).clone();
    copies.is_some_and(|folder| {
        let inside = resolved(Path::new(path));
        let folder = resolved(&folder);
        inside != folder && inside.starts_with(&folder)
    })
}

/// Deletes the copies `gridfs.open` wrote in this run: when Datardo quits.
pub fn remove_copies(services: &Services) {
    if let Some(folder) = lock(&services.gridfs_copies).take() {
        lock(&IN_USE).retain(|each| each != &folder);
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Deletes what a quit could not (a copy still open in its application): the folders of `base` named
/// `datardo-gridfs-` and six characters, and the `datardo-gridfs` of the older versions, when they are folders of the
/// user's own and not links. A folder of another user, a link of that name, or the folder of copies in use in this
/// process, is left alone.
pub fn remove_left_copies(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else { return };
    for entry in entries.flatten() {
        if !is_left_copies_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        if lock(&IN_USE).contains(&path) {
            continue;
        }
        if std::fs::symlink_metadata(&path)
            .is_ok_and(|found| found.is_dir() && !found.is_symlink() && is_own(&found, false))
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// At start, the copies a quit could not delete are deleted, without waiting; when Datardo quits, those of this run.
/// A copy the system's application still holds open stays until the next start. Must be called on the runtime of
/// tokio.
pub fn start(services: &Arc<Services>) {
    tokio::task::spawn_blocking(|| remove_left_copies(&std::env::temp_dir()));
    let weak = Arc::downgrade(services);
    services.on_quit(Box::new(move || {
        if let Some(services) = weak.upgrade() {
            remove_copies(&services);
        }
    }));
}

/// What says the progress: the first time at once, then at most every 200 ms, and the last time always.
struct Throttled {
    progress: Progress,
    said: Option<Instant>,
}

impl Throttled {
    fn say(&mut self, detail: String, last: bool) {
        let now = Instant::now();
        if last || self.said.is_none_or(|said| now.duration_since(said) >= PROGRESS_EVERY) {
            self.said = Some(now);
            (self.progress)(WorkChange { detail: Some(detail), ..WorkChange::default() });
        }
    }
}

fn text_in(fields: &JsonObject, name: &str) -> String {
    fields.get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn number_in(fields: &JsonObject, name: &str) -> f64 {
    fields.get(name).and_then(Json::as_f64).filter(|number| number.is_finite()).unwrap_or(0.0)
}

/// The download being written: the bucket, the file and what is said of it.
struct Download {
    connection: ConnectionId,
    database: String,
    bucket: String,
    id: Json,
    title: String,
    length: f64,
    cancelled: Option<String>,
}

fn download_of(args: &Json) -> Download {
    let fields = args.as_object().cloned().unwrap_or_default();
    Download {
        connection: ConnectionId::from(text_in(&fields, "connection")),
        database: text_in(&fields, "database"),
        bucket: text_in(&fields, "bucket"),
        id: fields.get("id").cloned().unwrap_or(Json::Null),
        title: text_in(&fields, "title"),
        length: number_in(&fields, "length"),
        cancelled: fields.get("cancelled").and_then(Json::as_str).map(str::to_owned),
    }
}

/// Sends a method of the engine's downloads, on the bucket's database.
async fn send(
    engines: &Engines,
    download: &Download,
    method: &str,
    arguments: Vec<Json>,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let request = ConnectionRequest {
        connection: download.connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: download.database.clone(),
            collection: None,
            method: method.to_owned(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    };
    match engines.send(&request, cancel).await {
        Ok(EngineReply::Mongo(json)) => Ok(json),
        Ok(_) => Ok(Json::Null),
        Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
        Err(error) => Err(thrown(&error)),
    }
}

/// The bytes of a binary of canonical Extended JSON.
fn bytes_of(data: Option<&Json>) -> Vec<u8> {
    let base64 =
        data.and_then(|data| data.get("$binary")).and_then(|binary| binary.get("base64")).and_then(Json::as_str);
    base64.and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok()).unwrap_or_default()
}

async fn create_file(path: &Path, private: bool) -> std::io::Result<tokio::fs::File> {
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(if private { 0o600 } else { 0o666 });
    #[cfg(not(unix))]
    let _ = private;
    options.open(path).await
}

/// Reads the chunks of the download kept as `handle` into the file, in order.
async fn copy_chunks(
    engines: &Engines,
    download: &Download,
    handle: &str,
    part: &Path,
    private: bool,
    cancel: &CancellationToken,
    say: &mut Throttled,
) -> Result<(), Thrown> {
    // A copy of `gridfs.open` is readable by the user alone (T20); a download keeps the modes of the user's folder.
    let mut file = create_file(part, private).await.map_err(|error| crate::files::io_thrown(&error))?;
    let total = size_text(download.length);
    let mut done = 0usize;
    say.say(gridfs_text::download::progress_bytes(&size_text(0.0), &total), false);
    loop {
        let reply = send(engines, download, "readDownload", vec![Json::from(handle)], cancel).await?;
        if !reply.is_object() || reply.get("done") == Some(&Json::Bool(true)) {
            break;
        }
        let bytes = bytes_of(reply.get("data"));
        file.write_all(&bytes).await.map_err(|error| crate::files::io_thrown(&error))?;
        done += bytes.len();
        #[allow(clippy::cast_precision_loss)]
        say.say(gridfs_text::download::progress_bytes(&size_text(done as f64), &total), false);
    }
    #[allow(clippy::cast_precision_loss)]
    say.say(gridfs_text::download::progress_bytes(&size_text(done as f64), &total), true);
    file.flush().await.map_err(|error| crate::files::io_thrown(&error))
}

/// The writer of `gridfs.download`: the bytes of the file, as the driver's GridFS bucket reads them, in `<path>.part`,
/// renamed to `path` once complete. A cancel or a failure deletes the part and leaves `path` as it was.
///
/// # Errors
/// Cancelled, with what the step says of it, or the engine's or the system's error.
pub async fn write_download(
    services: &Services,
    path: &str,
    args: &Json,
    cancel: &CancellationToken,
    progress: Progress,
) -> Result<(), Thrown> {
    let download = download_of(args);
    let engines = &services.engines;
    progress(WorkChange { title: Some(download.title.clone()), ..WorkChange::default() });
    let opened = send(
        engines,
        &download,
        "openDownload",
        vec![Json::from(download.bucket.clone()), download.id.clone()],
        cancel,
    )
    .await?;
    let Some(handle) = opened.get("download").and_then(Json::as_str).map(str::to_owned) else {
        return Err(Thrown::message(format!("The download of {path} did not start.")));
    };
    let part = PathBuf::from(format!("{path}.part"));
    let written = async {
        // The folder of a copy of `gridfs.open` is made the first time, readable by the user alone; that of a download
        // was chosen in a dialog.
        let copy = is_copy(services, path);
        if let Some(folder) = Path::new(path).parent().filter(|folder| !folder.as_os_str().is_empty()) {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            if copy {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(folder).map_err(|error| crate::files::io_thrown(&error))?;
        }
        let mut say = Throttled { progress: Arc::clone(&progress), said: None };
        copy_chunks(engines, &download, &handle, &part, copy, cancel, &mut say).await?;
        // A cancel that came with the last chunk leaves no file either.
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        tokio::fs::rename(&part, path).await.map_err(|error| crate::files::io_thrown(&error))
    };
    match written.await {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = tokio::fs::remove_file(&part).await;
            // The download is ended whatever the reason; one that cannot be ended is closed with its client.
            let limit = CancellationToken::new();
            let _ = tokio::time::timeout(
                CLEAN_UP,
                send(engines, &download, "closeDownload", vec![Json::from(handle)], &limit),
            )
            .await;
            if cancel.is_cancelled() {
                return Err(download.cancelled.map_or_else(Thrown::cancelled, Thrown::cancelled_saying));
            }
            Err(error)
        }
    }
}

/// `gridfs.check-files` `{ files: [{ path, size }] }`: each file is still there, readable, with its size.
///
/// # Errors
/// *<path> changed since it was chosen: nothing was uploaded.*, or the system's error.
pub async fn check_files(args: &Json) -> Result<(), Thrown> {
    let files = args.get("files").and_then(Json::as_array).cloned().unwrap_or_default();
    for each in files.iter().filter_map(Json::as_object) {
        let path = text_in(each, "path");
        let found = tokio::fs::metadata(&path).await.map_err(|error| crate::files::io_thrown(&error))?;
        #[allow(clippy::cast_precision_loss)]
        if !found.is_file() || found.len() as f64 != number_in(each, "size") {
            return Err(Thrown::message(gridfs_text::upload::changed(&path)));
        }
        tokio::fs::File::open(&path).await.map_err(|error| crate::files::io_thrown(&error))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod gridfs {
        use super::*;

        #[test]
        fn knows_the_folders_of_copies_left_by_a_quit() {
            assert!(is_left_copies_name("datardo-gridfs"));
            assert!(is_left_copies_name("datardo-gridfs-a1B2c3"));
            assert!(!is_left_copies_name("datardo-gridfs-a1B2c"));
            assert!(!is_left_copies_name("datardo-gridfs-a1B2c3d"));
            assert!(!is_left_copies_name("datardo-gridfs-a1B2-3"));
            assert!(!is_left_copies_name("datardo-gridfsx"));
        }

        #[test]
        fn deletes_the_folders_of_copies_left_and_nothing_else() {
            let base = tempfile::tempdir().unwrap();
            for name in ["datardo-gridfs", "datardo-gridfs-abc123", "datardo-gridfs-other", "keep"] {
                std::fs::create_dir(base.path().join(name)).unwrap();
                std::fs::write(base.path().join(name).join("copy.png"), "x").unwrap();
            }
            std::fs::write(base.path().join("datardo-gridfs-zzzzzz"), "a file").unwrap();
            remove_left_copies(base.path());
            let mut left: Vec<String> = std::fs::read_dir(base.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            left.sort();
            assert_eq!(left, ["datardo-gridfs-other", "datardo-gridfs-zzzzzz", "keep"]);
        }

        #[tokio::test]
        async fn checks_that_each_file_chosen_is_still_there_with_its_size() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("logo.png");
            std::fs::write(&path, "12345").unwrap();
            let path = path.to_string_lossy().into_owned();
            assert_eq!(check_files(&json!({ "files": [{ "path": path, "size": 5 }] })).await, Ok(()));
            let changed = check_files(&json!({ "files": [{ "path": path, "size": 4 }] })).await.unwrap_err();
            assert_eq!(changed.text(), format!("{path} changed since it was chosen: nothing was uploaded."));
            let gone = folder.path().join("gone").to_string_lossy().into_owned();
            assert!(check_files(&json!({ "files": [{ "path": gone, "size": 4 }] })).await.is_err());
        }
    }
}
