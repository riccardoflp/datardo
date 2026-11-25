//! The bytes of a GridFS file read through the driver's GridFS bucket, a chunk at a time, for `gridfs.download` and
//! `gridfs.open`: the file is never whole in memory, and what the driver finds wrong (a chunk missing, a file gone)
//! is its own error. Ported from `src/engines/mongodb/gridfs.ts`:
//!
//! - `openDownload` `[bucket, id]`, on the request's database: keeps the download of the file `id` of the bucket;
//!   replies `{ download }`, its identifier. Nothing is read yet.
//! - `readDownload` `[download]`: the next bytes, one chunk, as `{ data, done }`: `data` is binary, `null` once the
//!   file is read, and `done` says so. A read cancelled ends the download.
//! - `closeDownload` `[download]`: ends the download and forgets it; `{ closed }` says whether it was open.

use crate::error::{EngineError, cancelled};
use crate::mongodb::call::Call;
use crate::mongodb::errors::error_of;
use crate::mongodb::handles::{Kept, close_kept};
use bson::spec::BinarySubtype;
use bson::{Binary, Bson, doc};
use futures_util::AsyncReadExt;
use mongodb::gridfs::{GridFsBucket, GridFsDownloadStream};
use mongodb::options::GridFsBucketOptions;
use std::sync::Arc;

/// The most bytes one read gives: a chunk of the default size; a larger chunk takes more reads.
const READ_BYTES: usize = 255 * 1024;

/// A download kept: its bucket and file, its stream once the first read opened it.
pub(crate) struct KeptDownload {
    bucket: GridFsBucket,
    id: Bson,
    stream: Option<GridFsDownloadStream>,
    done: bool,
}

impl KeptDownload {
    /// Ends the download.
    pub(crate) fn close(&mut self) {
        self.stream = None;
        self.done = true;
    }

    async fn next_bytes(&mut self) -> Result<Option<Vec<u8>>, EngineError> {
        if self.done {
            return Ok(None);
        }
        if self.stream.is_none() {
            let stream = self.bucket.open_download_stream(self.id.clone()).await.map_err(|error| error_of(&error))?;
            self.stream = Some(stream);
        }
        let Some(stream) = self.stream.as_mut() else { return Ok(None) };
        let mut buffer = vec![0_u8; READ_BYTES];
        let count = stream.read(&mut buffer).await.map_err(|error| match error.into_inner() {
            Some(inner) => match inner.downcast::<mongodb::error::Error>() {
                Ok(error) => error_of(&error),
                Err(other) => EngineError::new(other.to_string()),
            },
            None => EngineError::new("The download of the file failed."),
        })?;
        if count == 0 {
            self.close();
            return Ok(None);
        }
        buffer.truncate(count);
        Ok(Some(buffer))
    }
}

fn opened(call: &Call<'_>) -> Result<KeptDownload, EngineError> {
    let (Some(Bson::String(bucket_name)), Some(id)) = (call.arg(0), call.arg(1)) else {
        return Err(EngineError::new("openDownload takes the name of the bucket and the _id of the file."));
    };
    if bucket_name.is_empty() {
        return Err(EngineError::new("openDownload takes the name of the bucket and the _id of the file."));
    }
    let mut options = GridFsBucketOptions::default();
    options.bucket_name = Some(bucket_name.clone());
    Ok(KeptDownload { bucket: call.db.gridfs_bucket(options), id: id.clone(), stream: None, done: false })
}

/// `readDownload`: `{ data, done }`.
async fn next_bytes(call: &mut Call<'_>) -> Result<Bson, EngineError> {
    let kept = call.handles.download(call.arg(0))?;
    let mut download = kept.lock().await;
    let cancel = call.cancel.clone();
    let outcome = tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        next = download.next_bytes() => Some(next),
    };
    let Some(next) = outcome else {
        call.handles.release(call.arg(0));
        download.close();
        return Err(cancelled());
    };
    Ok(Bson::Document(match next? {
        Some(bytes) => doc! { "data": Binary { subtype: BinarySubtype::Generic, bytes }, "done": false },
        None => doc! { "data": Bson::Null, "done": true },
    }))
}

/// Carries out a method of the downloads of GridFS; none when the method is not one of them.
pub(crate) async fn grid_fs_method(call: &mut Call<'_>) -> Option<Result<Bson, EngineError>> {
    let reply = match call.request.method.as_str() {
        "openDownload" => opened(call).and_then(|download| {
            let id = call.handles.keep(Kept::Download(Arc::new(tokio::sync::Mutex::new(download))))?;
            Ok(Bson::Document(doc! { "download": id }))
        }),
        "readDownload" => next_bytes(call).await,
        "closeDownload" => {
            let kept = call.handles.release(call.arg(0));
            let was_open = kept.is_some();
            if let Some(kept) = kept {
                close_kept(kept).await;
            }
            Ok(Bson::Document(doc! { "closed": was_open }))
        }
        _ => return None,
    };
    Some(reply)
}
