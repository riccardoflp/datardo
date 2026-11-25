//! The files of a connection's queries folder (`saved-query.read-folder`): Mongoster's saved query files, read and
//! written unchanged. They come from outside, from a team through git or from someone's hands, so they are read with
//! limits (T5, R14.4): at most [`QUERY_FILES_READ`] files, each up to [`QUERY_FILE_BYTES`] bytes, in folders up to
//! [`QUERY_FOLDER_DEPTH`] levels below the queries folder. Their text is given as it is; parsing it is the features'
//! (`saved-query.parse-file`). Every path given to this module is relative to the queries folder, with `/`, and is
//! refused when it would lead out of it.
//!
//! Ported from `src/storage/queries-folder.ts`.

use crate::store::{is_missing, write_atomically};
use serde::Serialize;
use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

/// How many files are read, the first in order of name, folder by folder (Mongoster's `MAX_FILES`).
pub const QUERY_FILES_READ: usize = 2000;

/// The largest file read, in bytes: 1 MB (Mongoster's `MAX_BYTES`).
pub const QUERY_FILE_BYTES: u64 = 1_000_000;

/// How many levels of folders below the queries folder are entered (Mongoster's `MAX_DEPTH`).
pub const QUERY_FOLDER_DEPTH: usize = 6;

/// One file of the queries folder, as read.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryFolderFile {
    /// Its path inside the queries folder, with `/`: `shop/orders/paid.json`.
    pub file: String,
    /// Its size in bytes, when it could be read.
    pub size: u64,
    /// Its text, absent when it is larger than [`QUERY_FILE_BYTES`] or could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Why it could not be read: the system's reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What a queries folder holds: its `.json` files, in order of name, folder by folder.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryFolderReading {
    /// The queries folder, as given.
    pub folder: PathBuf,
    /// Its files.
    pub files: Vec<QueryFolderFile>,
}

fn outside(file: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("{file} is not a path inside the queries folder."))
}

/// The path of a file inside the queries folder.
///
/// # Errors
/// When the path would lead out of it, or is not a file's.
pub fn path_in_queries_folder(folder: &Path, file: &str) -> io::Result<PathBuf> {
    let parts: Vec<&str> = file.split('/').collect();
    let absolute = file.starts_with('/') || Path::new(file).is_absolute() || Path::new(file).has_root();
    if absolute || parts.iter().any(|part| part.is_empty() || *part == "." || *part == ".." || part.contains('\\')) {
        return Err(outside(file));
    }
    let root = std::path::absolute(folder)?;
    let full = parts.iter().fold(root.clone(), |full, part| full.join(part));
    if full == root || !full.starts_with(&root) {
        return Err(outside(file));
    }
    Ok(full)
}

/// Two names in the order of their UTF-16 code units, as JavaScript's `<` compares them.
fn by_code_units(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

fn read_text(full: &Path) -> io::Result<(u64, Option<String>)> {
    let file = fs::File::open(full)?;
    let size = file.metadata()?.len();
    if size > QUERY_FILE_BYTES {
        return Ok((size, None));
    }
    // Read at most one byte more than the limit: a file that grew since its size was read is still refused.
    let mut bytes = Vec::new();
    file.take(QUERY_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    let read = bytes.len() as u64;
    if read > QUERY_FILE_BYTES {
        return Ok((read, None));
    }
    // As `TextDecoder('utf-8')`: what is not UTF-8 is replaced, and a byte order mark is left out.
    let text = String::from_utf8_lossy(&bytes);
    Ok((read, Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())))
}

fn read_one_file(root: &Path, full: &Path) -> QueryFolderFile {
    let file = full
        .strip_prefix(root)
        .map(|relative| relative.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/"))
        .unwrap_or_default();
    match read_text(full) {
        Ok((size, text)) => QueryFolderFile { file, size, text, error: None },
        // A file that cannot be read is reported with the system's reason and skipped; the others are still listed.
        Err(error) => QueryFolderFile { file, size: 0, text: None, error: Some(error.to_string()) },
    }
}

fn entries_of(folder: &Path, depth: usize) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(folder) {
        Ok(entries) => {
            let mut entries: Vec<fs::DirEntry> = entries.filter_map(Result::ok).collect();
            entries.sort_by(|one, other| {
                by_code_units(&one.file_name().to_string_lossy(), &other.file_name().to_string_lossy())
            });
            Ok(entries)
        }
        // The queries folder itself that does not exist yet is empty (the first save creates it); a folder below it
        // that cannot be listed is skipped, as Mongoster does, and the others are read.
        Err(error) if depth == 0 && !is_missing(&error) => Err(error),
        Err(_) => Ok(Vec::new()),
    }
}

fn walk(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in entries_of(folder, depth)? {
        if found.len() >= QUERY_FILES_READ {
            return Ok(());
        }
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() && depth < QUERY_FOLDER_DEPTH {
            walk(&entry.path(), depth + 1, found)?;
        } else if kind.is_file() && name.to_lowercase().ends_with(".json") {
            found.push(entry.path());
        }
    }
    Ok(())
}

/// Reads the `.json` files of a queries folder, ignoring the case of the extension, within the limits. Links are not
/// followed. A queries folder that does not exist is read as empty.
///
/// # Errors
/// When the queries folder is there and cannot be listed.
pub fn read_queries_folder(folder: &Path) -> io::Result<QueryFolderReading> {
    let root = std::path::absolute(folder)?;
    let mut found = Vec::new();
    walk(&root, 0, &mut found)?;
    let files = found.iter().map(|full| read_one_file(&root, full)).collect();
    Ok(QueryFolderReading { folder: folder.to_path_buf(), files })
}

/// Whether something is at a path inside the queries folder.
///
/// # Errors
/// For a path outside it, or when the system cannot tell.
pub fn is_in_queries_folder(folder: &Path, file: &str) -> io::Result<bool> {
    match fs::metadata(path_in_queries_folder(folder, file)?) {
        Ok(_) => Ok(true),
        Err(error) if is_missing(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Writes a saved query file, creating the folders it needs: beside, then renamed over the old one.
///
/// # Errors
/// For a path outside the queries folder, or the system's.
pub fn write_query_file(folder: &Path, file: &str, text: &str) -> io::Result<()> {
    write_atomically(&path_in_queries_folder(folder, file)?, text.as_bytes(), false)
}

/// Renames a saved query file; refused when a file is already at the new path, which is never overwritten.
///
/// # Errors
/// For a path outside the queries folder, a file already at the new path, or the system's.
pub fn rename_query_file(folder: &Path, file: &str, to: &str) -> io::Result<()> {
    let from = path_in_queries_folder(folder, file)?;
    let target = path_in_queries_folder(folder, to)?;
    let same = target.to_string_lossy().to_lowercase() == from.to_string_lossy().to_lowercase();
    if !same && is_in_queries_folder(folder, to)? {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{to} already exists.")));
    }
    fs::rename(from, target)
}

/// Deletes a saved query file, then the folders it leaves empty, up to the queries folder, which is kept.
///
/// # Errors
/// For a path outside the queries folder, or when the file cannot be deleted.
pub fn delete_query_file(folder: &Path, file: &str) -> io::Result<()> {
    let full = path_in_queries_folder(folder, file)?;
    fs::remove_file(&full)?;
    let root = std::path::absolute(folder)?;
    let mut current = full.parent().map(Path::to_path_buf);
    while let Some(folder) = current {
        if folder == root || !folder.starts_with(&root) {
            break;
        }
        // A folder that still holds something (another file, a README) is not empty: it and those above it are kept.
        if fs::remove_dir(&folder).is_err() {
            break;
        }
        current = folder.parent().map(Path::to_path_buf);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::*;

    fn recorded() -> PathBuf {
        fixture("saved-query/mongoster-0.8.0")
    }

    fn files(folder: &Path) -> Vec<String> {
        read_queries_folder(folder).unwrap().files.into_iter().map(|each| each.file).collect()
    }

    mod the_files_of_a_queries_folder {
        use super::*;

        #[test]
        fn reads_the_folder_mongoster_0_8_0_wrote_as_it_is_in_order_of_name_folder_by_folder() {
            let reading = read_queries_folder(&recorded()).unwrap();
            let names: Vec<&str> = reading.files.iter().map(|each| each.file.as_str()).collect();
            assert_eq!(
                names,
                [
                    "misc/mine.json",
                    "shop/orders/all.json",
                    "shop/orders/paid-this-month.json",
                    "shop/orders/totals-by-customer.json"
                ]
            );
            assert_eq!(
                reading.files[1].text.as_deref(),
                Some(read(&recorded().join("shop").join("orders").join("all.json")).as_str())
            );
        }

        #[test]
        fn reads_a_folder_that_does_not_exist_as_empty() {
            let folder = folder();
            let missing = folder.path().join("not-yet");
            assert_eq!(read_queries_folder(&missing).unwrap(), QueryFolderReading { folder: missing, files: vec![] });
        }

        #[test]
        fn reads_paid_json_and_not_notes_txt() {
            let folder = folder();
            put(&folder.path().join("shop/orders/PAID.JSON"), "{}");
            put(&folder.path().join("shop/orders/notes.txt"), "x");
            assert_eq!(files(folder.path()), ["shop/orders/PAID.JSON"]);
        }

        #[test]
        fn gives_no_text_for_a_file_of_2_mb_and_its_size() {
            let folder = folder();
            put(&folder.path().join("big.json"), vec![0_u8; 2_000_000]);
            assert_eq!(
                read_queries_folder(folder.path()).unwrap().files,
                [QueryFolderFile { file: "big.json".to_owned(), size: 2_000_000, text: None, error: None }]
            );
        }

        #[test]
        fn does_not_enter_a_folder_seven_levels_below_the_queries_folder() {
            let folder = folder();
            put(&folder.path().join("1/2/3/4/5/6/six.json"), "{}");
            put(&folder.path().join("1/2/3/4/5/6/7/seven.json"), "{}");
            assert_eq!(files(folder.path()), ["1/2/3/4/5/6/six.json"]);
        }

        #[test]
        fn reads_2_000_of_2_500_files() {
            let folder = folder();
            fs::create_dir(folder.path().join("q")).unwrap();
            for index in 0..2500 {
                fs::write(folder.path().join("q").join(format!("{index:04}.json")), "{}").unwrap();
            }
            let found = files(folder.path());
            assert_eq!(found.len(), 2000);
            assert_eq!(found.last().map(String::as_str), Some("q/1999.json"));
        }

        #[test]
        fn writes_a_file_creating_its_folders_renames_it_and_deletes_it_with_the_folders_it_leaves_empty() {
            let folder = folder();
            write_query_file(folder.path(), "shop/orders/paid.json", "{}\n").unwrap();
            assert_eq!(read(&folder.path().join("shop/orders/paid.json")), "{}\n");
            rename_query_file(folder.path(), "shop/orders/paid.json", "shop/orders/paid-this-month.json").unwrap();
            assert_eq!(names(&folder.path().join("shop/orders")), ["paid-this-month.json"]);
            delete_query_file(folder.path(), "shop/orders/paid-this-month.json").unwrap();
            assert!(names(folder.path()).is_empty());
            assert!(folder.path().is_dir());
        }

        #[test]
        fn leaves_the_other_files_of_a_folder_when_one_is_deleted() {
            let folder = folder();
            put(&folder.path().join("shop/orders/a.json"), "{}");
            put(&folder.path().join("shop/orders/b.json"), "{}");
            delete_query_file(folder.path(), "shop/orders/a.json").unwrap();
            assert_eq!(names(&folder.path().join("shop/orders")), ["b.json"]);
        }

        #[test]
        fn never_renames_over_another_file() {
            let folder = folder();
            put(&folder.path().join("shop/a.json"), "a");
            put(&folder.path().join("shop/b.json"), "b");
            let error = rename_query_file(folder.path(), "shop/a.json", "shop/b.json").unwrap_err();
            assert!(error.to_string().contains("already exists"));
            assert_eq!(read(&folder.path().join("shop/b.json")), "b");
        }

        #[test]
        fn refuses_a_path_that_leaves_the_queries_folder() {
            let folder = folder();
            for file in ["../outside.json", "shop/../../x.json", "/etc/x.json", "C:\\x.json", "a\\..\\..\\x.json", ""] {
                let error = path_in_queries_folder(folder.path(), file).unwrap_err();
                assert!(error.to_string().contains("is not a path inside the queries folder"), "{file}");
            }
            assert!(write_query_file(folder.path(), "../outside.json", "{}").is_err());
        }
    }
}
