//! Ported from `src/main/transfer-files.ts`
//!
//! What the transfer and backup areas read from the disk for their reads (app reads), in the core: the text of an
//! import file, the names in a folder, the list of collections at the start of an archive, the files of a backup
//! folder and the text of metadata files, gunzipped when they are. Nothing here writes.

use crate::transfer_feeds::archive_source;
use datardo_features::backup::archive_read::read_archive_collections;
use datardo_features::backup::folder_layout::{FileEntry, FolderListing};
use datardo_features::backup::restoring::reads::parse_metadata;
use datardo_features::transfer::text::import_text;
use datardo_runner::ports::CancellationToken;
use datardo_shared::json::Json;
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The largest metadata file read, in bytes (R14.4; Datardo's choice).
pub const LARGEST_METADATA: u64 = 16 * 1024 * 1024;

/// `transfer.read-file` `{ path, most }`: the text of an import file, or `{ error }`.
pub async fn read_import_file(path: &str, most: f64) -> Json {
    let read = async {
        let size = tokio::fs::metadata(path).await?.len();
        #[allow(clippy::cast_precision_loss)]
        if size as f64 > most {
            let megabytes = (most / (1024.0 * 1024.0)).round();
            return Ok(Err(import_text::too_large(&format!("{} MB", datardo_shared::json::js_number(megabytes)))));
        }
        let bytes = tokio::fs::read(path).await?;
        Ok::<_, std::io::Error>(Ok(String::from_utf8_lossy(&bytes).into_owned()))
    };
    match read.await {
        Ok(Ok(text)) => Json::from(text),
        Ok(Err(error)) => json!({ "error": error }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

/// `backup.list-names` `{ folder }`: the names of what a folder holds; none when it cannot be read.
pub async fn list_names(folder: &str) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(folder).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names
}

/// The text of one metadata file, gunzipped when its first two bytes say so; none when it cannot be read or is larger
/// than [`LARGEST_METADATA`], gunzipped or not.
fn metadata_text(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > LARGEST_METADATA {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let plain = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut plain = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes.as_slice()).take(LARGEST_METADATA + 1).read_to_end(&mut plain).ok()?;
        if plain.len() as u64 > LARGEST_METADATA {
            return None;
        }
        plain
    } else {
        bytes
    };
    Some(String::from_utf8_lossy(&plain).into_owned())
}

/// `backup.read-archive-list` `{ path }`: the collections at the start of an archive, or `{ error }`.
pub async fn read_archive_list(path: String) -> Json {
    let read = tokio::task::spawn_blocking(move || {
        read_archive_collections(archive_source(Path::new(&path), CancellationToken::new(), None))
    })
    .await;
    match read {
        Ok(Ok(collections)) => serde_json::to_value(collections).unwrap_or(Json::Null),
        Ok(Err(failure)) => json!({ "error": failure.message }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

/// Whether a file is a metadata file whose name has a `%`: `%.*\.metadata\.json(\.gz)?$`.
fn is_encoded_metadata_file(name: &str) -> bool {
    name.find('%').is_some_and(|at| {
        let rest = &name[at..];
        rest.ends_with(".metadata.json") || rest.ends_with(".metadata.json.gz")
    })
}

/// The `collectionName` of a metadata file whose name has a `%`: it tells an encoded name from one with a `%` of its
/// own (`backup.folder-layout`). The metadata of the other files is read only when they are restored.
fn collection_name_of(path: &Path, name: &str) -> Option<String> {
    if !is_encoded_metadata_file(name) {
        return None;
    }
    let metadata = parse_metadata(&metadata_text(path)?)?;
    metadata.get("collectionName").and_then(Json::as_str).map(str::to_owned)
}

fn files_of(path: &Path) -> std::io::Result<(Vec<FileEntry>, Vec<String>)> {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            folders.push(name);
        } else if kind.is_file() {
            let file = entry.path();
            #[allow(clippy::cast_precision_loss)]
            let size = std::fs::metadata(&file)?.len() as f64;
            files.push(FileEntry { collection_name: collection_name_of(&file, &name), name, size });
        }
    }
    Ok((files, folders))
}

fn listing_of(path: &Path) -> std::io::Result<FolderListing> {
    let (files, names) = files_of(path)?;
    let mut folders = Vec::new();
    for name in names {
        let inner = path.join(&name);
        let (files, _) = files_of(&inner)?;
        folders.push(FolderListing { name, path: inner.to_string_lossy().into_owned(), files, folders: Vec::new() });
    }
    Ok(FolderListing {
        name: path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        files,
        folders,
    })
}

/// `backup.list-folder` `{ path }`: the files of a folder and of each of its subfolders, or `{ error }`.
pub async fn list_folder(path: String) -> Json {
    match tokio::task::spawn_blocking(move || listing_of(&PathBuf::from(path))).await {
        Ok(Ok(listing)) => serde_json::to_value(listing).unwrap_or(Json::Null),
        Ok(Err(error)) => json!({ "error": error.to_string() }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

/// `backup.read-metadata` `{ paths }`: the text of each metadata file, gunzipped; `null` for one that can't be read.
pub async fn read_metadata(paths: Vec<String>) -> Vec<Json> {
    tokio::task::spawn_blocking(move || {
        paths.iter().map(|path| metadata_text(Path::new(path)).map_or(Json::Null, Json::from)).collect()
    })
    .await
    .unwrap_or_default()
}

/// A text argument of an app action; empty when it is not one.
#[must_use]
pub fn text_arg_of(args: &Json, name: &str) -> String {
    crate::actions::text(args, name).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::io::Write;

    mod transfer_files {
        use super::*;

        #[tokio::test]
        async fn reads_an_import_file_unless_it_is_too_large() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("orders.json");
            std::fs::write(&path, "[{\"a\":1}]").unwrap();
            let path = path.to_string_lossy();
            assert_eq!(read_import_file(&path, 1024.0).await, json!("[{\"a\":1}]"));
            assert_eq!(read_import_file(&path, 4.0).await, json!({ "error": "The file is larger than 0 MB" }));
            let big = 3.0 * 1024.0 * 1024.0;
            assert_eq!(read_import_file(&path, big).await, json!("[{\"a\":1}]"));
            let missing = read_import_file(&folder.path().join("none").to_string_lossy(), big).await;
            assert!(missing["error"].is_string());
        }

        #[tokio::test]
        async fn lists_the_names_in_a_folder_and_none_of_a_folder_that_is_not_there() {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(folder.path().join("a.bson"), "").unwrap();
            std::fs::create_dir(folder.path().join("shop")).unwrap();
            let mut names = list_names(&folder.path().to_string_lossy()).await;
            names.sort();
            assert_eq!(names, ["a.bson", "shop"]);
            assert!(list_names(&folder.path().join("none").to_string_lossy()).await.is_empty());
        }

        #[tokio::test]
        async fn reads_metadata_files_gunzipped_and_null_for_one_that_cannot_be_read() {
            let folder = tempfile::tempdir().unwrap();
            let plain = folder.path().join("orders.metadata.json");
            std::fs::write(&plain, "{\"indexes\":[]}").unwrap();
            let zipped = folder.path().join("users.metadata.json.gz");
            let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            gzip.write_all(b"{\"collectionName\":\"users\"}").unwrap();
            std::fs::write(&zipped, gzip.finish().unwrap()).unwrap();
            let paths = [plain, zipped, folder.path().join("none.json")]
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            assert_eq!(
                read_metadata(paths).await,
                vec![json!("{\"indexes\":[]}"), json!("{\"collectionName\":\"users\"}"), Json::Null]
            );
        }
    }
}
