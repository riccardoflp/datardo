//! `undo/index.json`, the list of the operations of the undo history, and `undo/<id>.json.gz`, one operation: the gzip
//! of canonical Extended JSON, `{ version, docs }` or `{ version, keys }` (data.md). Both at version 1.
//!
//! The shapes mirror those of the features' undo history (`src/features/undo/types.ts`), which storage may not import
//! (R1.3). A field Datardo does not know is kept and written back, on each operation and at the top of the index. An
//! operation this version cannot read is kept as it is and written back.
//!
//! An unreadable index deletes nothing (RS4): when the index was set aside as damaged, or is of a newer version, in
//! this run, [`delete_orphan_files`] deletes no operation file. An operation file is written once, before its entry is
//! added to the index, so that an entry never names a file that is not there yet.
//!
//! Ported from `src/storage/undo.ts`.

use crate::js;
use crate::store::{Found, StoredFile, Unreadable, is_missing, write_once};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The folder of the undo history in the data folder.
pub const UNDO_FOLDER: &str = "undo";

/// The version of an operation file.
pub const OPERATION_FILE_VERSION: u64 = 1;

#[allow(clippy::ref_option)]
fn serialize_optional_js_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    number.map(js_number).serialize(serializer)
}

/// What an operation was done on: a collection, or a database of keys.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "engine", rename_all = "lowercase")]
pub enum StoredUndoTarget {
    /// A MongoDB collection.
    Mongodb {
        /// Its database.
        database: String,
        /// The collection.
        collection: String,
    },
    /// A Redis database.
    Redis {
        /// Its number.
        #[serde(serialize_with = "serialize_js_number")]
        database: f64,
    },
}

/// An operation of the undo history, as stored.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct StoredUndoEntry {
    pub id: String,
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    pub connection: ConnectionId,
    pub connection_name: String,
    pub title: String,
    #[serde(serialize_with = "serialize_js_number")]
    pub inserted: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub updated: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub deleted: f64,
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_optional_js_number")]
    pub undone: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<String>,
    #[serde(flatten)]
    pub target: StoredUndoTarget,
}

/// What `undo/index.json` holds, newest operation first.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct UndoIndex {
    /// The operations, newest first.
    pub operations: Vec<StoredUndoEntry>,
    /// The fields of each operation that this version does not know, by id.
    pub unknown: BTreeMap<String, JsonObject>,
    /// The operations this version cannot read, kept as they are.
    pub unreadable: Vec<JsonObject>,
    /// The fields at the top of the file that this version does not know.
    pub rest: JsonObject,
}

const ENTRY_FIELDS: [&str; 14] = [
    "id",
    "time",
    "connection",
    "connectionName",
    "title",
    "inserted",
    "updated",
    "deleted",
    "size",
    "undone",
    "undoOf",
    "engine",
    "database",
    "collection",
];

fn missing(what: &str) -> Unreadable {
    Unreadable(format!("An operation of the undo history has no valid {what}."))
}

fn target_of(object: &JsonObject) -> Result<StoredUndoTarget, Unreadable> {
    match js::text(object, "engine") {
        Some("mongodb") => Ok(StoredUndoTarget::Mongodb {
            database: js::text(object, "database").ok_or_else(|| missing("database"))?.to_owned(),
            collection: js::text(object, "collection").ok_or_else(|| missing("collection"))?.to_owned(),
        }),
        Some("redis") => {
            Ok(StoredUndoTarget::Redis { database: js::number(object, "database").ok_or_else(|| missing("database"))? })
        }
        _ => Err(Unreadable::new("An operation of the undo history has no known engine.")),
    }
}

/// One operation of the index.
///
/// # Errors
/// When a field it needs is missing or wrong.
pub fn entry_of(object: &JsonObject) -> Result<StoredUndoEntry, Unreadable> {
    let count = |field: &str| js::number(object, field).unwrap_or(0.0);
    Ok(StoredUndoEntry {
        id: js::text(object, "id").ok_or_else(|| missing("id"))?.to_owned(),
        time: js::number(object, "time").ok_or_else(|| missing("time"))?,
        connection: ConnectionId::from(js::text(object, "connection").ok_or_else(|| missing("connection"))?),
        connection_name: js::text(object, "connectionName").unwrap_or_default().to_owned(),
        title: js::text(object, "title").unwrap_or_default().to_owned(),
        inserted: count("inserted"),
        updated: count("updated"),
        deleted: count("deleted"),
        size: count("size"),
        undone: js::number(object, "undone"),
        undo_of: js::text(object, "undoOf").map(str::to_owned),
        target: target_of(object)?,
    })
}

fn read_index(object: &JsonObject) -> Result<UndoIndex, Unreadable> {
    let list = match object.get("operations") {
        None => &Vec::new(),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(Unreadable::new("operations is not a list.")),
    };
    let mut index = UndoIndex { rest: js::without(object, &["operations", "version"]), ..UndoIndex::default() };
    for each in list.iter().filter_map(Json::as_object) {
        // An operation this version cannot read is kept in `unreadable` and written back: no other is lost (RS4).
        match entry_of(each) {
            Ok(entry) => {
                index.unknown.insert(entry.id.clone(), js::without(each, &ENTRY_FIELDS));
                index.operations.push(entry);
            }
            Err(_) => index.unreadable.push(each.clone()),
        }
    }
    Ok(index)
}

/// The kind of file `undo/index.json` is.
#[derive(Clone, Copy, Debug, Default)]
pub struct UndoIndexFile;

impl StoredFile for UndoIndexFile {
    type Value = UndoIndex;

    fn path(&self) -> String {
        "undo/index.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The undo history"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> UndoIndex {
        UndoIndex::default()
    }

    fn read(&self, object: &JsonObject) -> Result<UndoIndex, Unreadable> {
        read_index(object)
    }

    fn write(&self, value: &UndoIndex) -> JsonObject {
        let mut operations: Vec<Json> = value
            .operations
            .iter()
            .map(|entry| {
                let unknown = value.unknown.get(&entry.id).cloned().unwrap_or_default();
                Json::Object(js::spread(&unknown, &js::object_of(entry)))
            })
            .collect();
        operations.extend(value.unreadable.iter().cloned().map(Json::Object));
        let mut object = value.rest.clone();
        object.insert("operations".to_owned(), Json::Array(operations));
        object
    }
}

/// The index with the operations changed, keeping what this version does not know of those that stay.
#[must_use]
pub fn with_operations(index: &UndoIndex, operations: Vec<StoredUndoEntry>) -> UndoIndex {
    let ids: BTreeSet<&str> = operations.iter().map(|each| each.id.as_str()).collect();
    let unknown =
        index.unknown.iter().filter(|(id, _)| ids.contains(id.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    UndoIndex { operations, unknown, unreadable: index.unreadable.clone(), rest: index.rest.clone() }
}

/// The name of an operation's file, `<id>.json.gz`.
///
/// # Errors
/// For an id that is not a file name.
pub fn operation_file_name(id: &str) -> io::Result<String> {
    if !js::is_safe_id(id) || id == "index" {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("The operation id {id} cannot name a file.")));
    }
    Ok(format!("{id}.json.gz"))
}

fn operation_path(folder: &Path, id: &str) -> io::Result<PathBuf> {
    Ok(folder.join(UNDO_FOLDER).join(operation_file_name(id)?))
}

/// Writes an operation's file once: `content` is `{ docs }` or `{ keys }` as canonical Extended JSON, written with its
/// `version` first and compressed. Gives the size of the compressed file, which the index keeps.
///
/// # Errors
/// For an id that is not a file name, or the system's.
pub fn write_operation_file(folder: &Path, id: &str, content: &JsonObject) -> io::Result<u64> {
    let mut object = JsonObject::new();
    object.insert("version".to_owned(), Json::from(OPERATION_FILE_VERSION));
    object.extend(js::without(content, &["version"]));
    let json = js::compact(&Json::Object(object));
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(json.as_bytes())?;
    let bytes = encoder.finish()?;
    write_once(folder, &format!("{UNDO_FOLDER}/{}", operation_file_name(id)?), &bytes)?;
    Ok(bytes.len() as u64)
}

/// What reading an operation's file found: its content without `version`, or why there is none.
#[derive(Clone, PartialEq, Debug)]
pub enum OperationFile {
    /// Its content, without `version`.
    Read(JsonObject),
    /// No file.
    Missing,
    /// A file of a newer version.
    Newer(u64),
    /// A file that cannot be read.
    Damaged,
}

fn content_of(json: &str) -> OperationFile {
    let Some(mut object) = js::parse_object(json) else {
        return OperationFile::Damaged;
    };
    let version = object.shift_remove("version").and_then(|version| version.as_f64());
    match version {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(version) if version.fract() == 0.0 && version >= 1.0 => {
            if version > OPERATION_FILE_VERSION as f64 {
                OperationFile::Newer(version as u64)
            } else {
                OperationFile::Read(object)
            }
        }
        _ => OperationFile::Damaged,
    }
}

/// Reads an operation's file. A file that is missing or damaged is that operation alone: it can't be undone.
///
/// # Errors
/// For an id that is not a file name, or when the file is there and cannot be read.
pub fn read_operation_file(folder: &Path, id: &str) -> io::Result<OperationFile> {
    let bytes = match std::fs::read(operation_path(folder, id)?) {
        Ok(bytes) => bytes,
        Err(error) if is_missing(&error) => return Ok(OperationFile::Missing),
        Err(error) => return Err(error),
    };
    let mut json = Vec::new();
    if GzDecoder::new(bytes.as_slice()).read_to_end(&mut json).is_err() {
        return Ok(OperationFile::Damaged);
    }
    Ok(content_of(&String::from_utf8_lossy(&json)))
}

/// Deletes the files of operations removed from the index (`undo.remove`, `undo.clear`, the limits, an undo).
///
/// # Errors
/// For an id that is not a file name, or the system's; a file already gone is no error.
pub fn delete_operation_files(folder: &Path, ids: &[String]) -> io::Result<()> {
    for id in ids {
        match std::fs::remove_file(operation_path(folder, id)?) {
            Err(error) if !is_missing(&error) => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// A file of the folder of the undo history: its name and when it was last written.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct UndoFolderFile {
    /// Its name.
    pub name: String,
    /// When it was last written, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
}

/// The operation files of the folder, `*.json.gz`, with when each was last written; none when there is no folder.
///
/// # Errors
/// The system's.
pub fn list_operation_files(folder: &Path) -> io::Result<Vec<UndoFolderFile>> {
    let path = folder.join(UNDO_FOLDER);
    let entries = match std::fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if is_missing(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".json.gz") {
            continue;
        }
        let modified = std::fs::metadata(path.join(&name))?.modified()?;
        let time = modified.duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64() * 1000.0);
        files.push(UndoFolderFile { name, time });
    }
    Ok(files)
}

/// Whether an index was set aside as damaged in an earlier run and is still in the folder.
///
/// # Errors
/// The system's.
pub fn has_damaged_index(folder: &Path) -> io::Result<bool> {
    match std::fs::read_dir(folder.join(UNDO_FOLDER)) {
        Ok(entries) => Ok(entries
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().starts_with("index.damaged-"))),
        Err(error) if is_missing(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether files with no entry may be deleted: never when the index could not be read in this run (RS4).
#[must_use]
pub fn may_delete_orphans(found: &Found) -> bool {
    !matches!(found, Found::Damaged { .. } | Found::Newer { .. })
}

/// Deletes operation files that belong to no operation, by name, as `undo.limits` lists them. Refused, deleting
/// nothing, when the index was found damaged or newer in this run; a name that is not an operation file is skipped.
///
/// # Errors
/// The system's.
pub fn delete_orphan_files(folder: &Path, names: &[String], found: &Found) -> io::Result<usize> {
    if !may_delete_orphans(found) {
        return Ok(0);
    }
    let ids: Vec<String> = names
        .iter()
        .filter_map(|name| name.strip_suffix(".json.gz"))
        .filter(|id| js::is_safe_id(id) && *id != "index")
        .map(str::to_owned)
        .collect();
    delete_operation_files(folder, &ids)?;
    Ok(ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::store::testing::*;
    use serde_json::json;
    use std::time::{Duration, SystemTime};

    fn orders() -> StoredUndoEntry {
        StoredUndoEntry {
            id: "mh2k1".to_owned(),
            time: 1_762_900_000_000.0,
            connection: ConnectionId::from("c-local"),
            connection_name: "Local".to_owned(),
            title: "Delete 3 documents from shop.orders".to_owned(),
            inserted: 0.0,
            updated: 0.0,
            deleted: 3.0,
            size: 812.0,
            undone: None,
            undo_of: None,
            target: StoredUndoTarget::Mongodb { database: "shop".to_owned(), collection: "orders".to_owned() },
        }
    }

    fn keys() -> StoredUndoEntry {
        StoredUndoEntry {
            id: "mh2k2".to_owned(),
            time: 1_762_900_100_000.0,
            connection: ConnectionId::from("c-cache"),
            connection_name: "Cache local".to_owned(),
            title: "Delete the key session:1".to_owned(),
            inserted: 0.0,
            updated: 0.0,
            deleted: 1.0,
            size: 0.0,
            undone: Some(1_762_900_200_000.0),
            undo_of: None,
            target: StoredUndoTarget::Redis { database: 0.0 },
        }
    }

    fn gzip(text: &str) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(text.as_bytes()).unwrap();
        encoder.finish().unwrap()
    }

    fn stored(folder: &Path, name: &str, content: impl AsRef<[u8]>) {
        put(&folder.join("undo").join(name), content);
    }

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    mod the_undo_history_index {
        use super::*;

        #[test]
        fn has_the_shapes_of_the_features_which_src_storage_may_not_import_r1_3() {
            // The features' shapes are written as JSON: an operation of the features is this JSON, and back.
            assert_eq!(
                serde_json::to_value(keys()).unwrap(),
                json!({
                    "id": "mh2k2", "time": 1_762_900_100_000_i64, "connection": "c-cache", "connectionName": "Cache local",
                    "title": "Delete the key session:1", "inserted": 0, "updated": 0, "deleted": 1, "size": 0,
                    "undone": 1_762_900_200_000_i64, "engine": "redis", "database": 0
                })
            );
            let back: StoredUndoEntry = serde_json::from_value(serde_json::to_value(orders()).unwrap()).unwrap();
            assert_eq!(back, orders());
        }

        #[test]
        fn writes_the_operations_at_version_1_in_undo_index_json_and_reads_them_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), UndoIndexFile);
            assert_eq!(store.load().unwrap(), Found::Missing);
            store.set(with_operations(store.get(), vec![keys(), orders()]));
            store.flush().unwrap();
            let object = json(&folder.path().join("undo").join("index.json"));
            assert_eq!(object.as_object().unwrap().keys().next().map(String::as_str), Some("version"));
            assert_eq!(object["version"], json!(1));
            let mut again = Store::new(folder.path(), UndoIndexFile);
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(again.get().operations, [keys(), orders()]);
        }

        #[test]
        fn keeps_the_fields_it_does_not_know_on_an_operation_and_at_the_top() {
            let folder = folder();
            let mut pinned = serde_json::to_value(orders()).unwrap();
            pinned["pinned"] = json!(1);
            stored(
                folder.path(),
                "index.json",
                json!({ "version": 1, "later": true, "operations": [pinned] }).to_string(),
            );
            let mut store = Store::new(folder.path(), UndoIndexFile);
            store.load().unwrap();
            store.set(with_operations(store.get(), vec![StoredUndoEntry { size: 0.0, undone: Some(5.0), ..orders() }]));
            store.flush().unwrap();
            let object = json(&folder.path().join("undo").join("index.json"));
            assert_eq!(object["later"], json!(true));
            let first = &object["operations"][0];
            assert_eq!(
                (&first["id"], &first["pinned"], &first["undone"], &first["size"]),
                (&json!("mh2k1"), &json!(1), &json!(5), &json!(0))
            );
        }

        #[test]
        fn keeps_an_operation_it_cannot_read_as_it_is_and_loses_no_other() {
            let folder = folder();
            let broken = json!({ "id": "mh2k9", "engine": "cassandra" });
            stored(folder.path(), "index.json", json!({ "version": 1, "operations": [broken, orders()] }).to_string());
            let mut store = Store::new(folder.path(), UndoIndexFile);
            store.load().unwrap();
            assert_eq!(store.get().operations, [orders()]);
            store.set(with_operations(store.get(), vec![orders()]));
            store.flush().unwrap();
            assert_eq!(json(&folder.path().join("undo").join("index.json"))["operations"], json!([orders(), broken]));
        }

        #[test]
        fn sets_a_damaged_index_aside_starts_empty_and_then_deletes_no_operation_file_rs4() {
            let folder = folder();
            stored(folder.path(), "index.json", "{ not json");
            stored(folder.path(), "mh2k1.json.gz", gzip(r#"{"version":1,"docs":[]}"#));
            let mut store = Store::new(folder.path(), UndoIndexFile);
            let found = store.load_at(SystemTime::UNIX_EPOCH + Duration::from_millis(1_795_597_200_000)).unwrap();
            assert!(matches!(found, Found::Damaged { .. }));
            assert!(store.get().operations.is_empty());
            assert!(has_damaged_index(folder.path()).unwrap());
            assert_eq!(delete_orphan_files(folder.path(), &strings(&["mh2k1.json.gz"]), &found).unwrap(), 0);
            assert!(names(&folder.path().join("undo")).contains(&"mh2k1.json.gz".to_owned()));
        }

        #[test]
        fn never_writes_an_index_of_a_newer_version_and_deletes_no_file_because_of_it() {
            let folder = folder();
            stored(folder.path(), "index.json", json!({ "version": 2, "operations": [orders()] }).to_string());
            stored(folder.path(), "mh2k7.json.gz", gzip(r#"{"version":1,"docs":[]}"#));
            let mut store = Store::new(folder.path(), UndoIndexFile);
            let found = store.load().unwrap();
            assert_eq!(found, Found::Newer { version: 2 });
            assert!(!store.set(with_operations(store.get(), vec![])));
            assert_eq!(delete_orphan_files(folder.path(), &strings(&["mh2k7.json.gz"]), &found).unwrap(), 0);
            assert!(names(&folder.path().join("undo")).contains(&"mh2k7.json.gz".to_owned()));
        }

        #[test]
        fn deletes_the_files_with_no_operation_when_the_index_was_read() {
            let folder = folder();
            stored(folder.path(), "mh2k7.json.gz", gzip(r#"{"version":1,"docs":[]}"#));
            stored(folder.path(), "notes.txt", "mine");
            assert!(!has_damaged_index(folder.path()).unwrap());
            let listed = strings(&["mh2k7.json.gz", "notes.txt", "..json.gz"]);
            assert_eq!(delete_orphan_files(folder.path(), &listed, &Found::Current).unwrap(), 1);
            assert_eq!(names(&folder.path().join("undo")), ["notes.txt"]);
        }
    }

    mod an_operation_file_of_the_undo_history {
        use super::*;

        fn content() -> JsonObject {
            json!({ "docs": [{ "id": { "$oid": "665f1c2e9b1d4a0012345678" }, "before": { "total": { "$numberInt": "3" } } }] })
                .as_object()
                .cloned()
                .unwrap()
        }

        #[test]
        fn is_the_gzip_of_its_version_first_then_its_records_and_gives_its_compressed_size() {
            let folder = folder();
            let size = write_operation_file(folder.path(), "mh2k1", &content()).unwrap();
            let bytes = std::fs::read(folder.path().join("undo").join("mh2k1.json.gz")).unwrap();
            assert_eq!(size, bytes.len() as u64);
            let mut text = String::new();
            GzDecoder::new(bytes.as_slice()).read_to_string(&mut text).unwrap();
            let object: JsonObject = serde_json::from_str(&text).unwrap();
            assert_eq!(object.keys().collect::<Vec<_>>(), ["version", "docs"]);
            assert_eq!(read_operation_file(folder.path(), "mh2k1").unwrap(), OperationFile::Read(content()));
        }

        #[test]
        fn is_missing_damaged_or_newer_on_its_own_that_operation_alone_can_no_longer_be_undone() {
            let folder = folder();
            assert_eq!(read_operation_file(folder.path(), "mh2k1").unwrap(), OperationFile::Missing);
            stored(folder.path(), "mh2k2.json.gz", "not gzip");
            assert_eq!(read_operation_file(folder.path(), "mh2k2").unwrap(), OperationFile::Damaged);
            stored(folder.path(), "mh2k3.json.gz", gzip(r#"{"version":2,"docs":[]}"#));
            assert_eq!(read_operation_file(folder.path(), "mh2k3").unwrap(), OperationFile::Newer(2));
        }

        #[test]
        fn is_listed_with_when_it_was_written_and_deleted_by_id() {
            let folder = folder();
            write_operation_file(folder.path(), "mh2k1", &content()).unwrap();
            write_operation_file(folder.path(), "mh2k2", json!({ "keys": [] }).as_object().unwrap()).unwrap();
            let mut listed: Vec<String> =
                list_operation_files(folder.path()).unwrap().into_iter().map(|each| each.name).collect();
            listed.sort();
            assert_eq!(listed, ["mh2k1.json.gz", "mh2k2.json.gz"]);
            assert!(list_operation_files(folder.path()).unwrap().iter().all(|each| each.time > 0.0));
            delete_operation_files(folder.path(), &strings(&["mh2k1"])).unwrap();
            let listed: Vec<String> =
                list_operation_files(folder.path()).unwrap().into_iter().map(|each| each.name).collect();
            assert_eq!(listed, ["mh2k2.json.gz"]);
        }

        #[test]
        fn has_a_name_only_for_an_id_that_is_a_file_name() {
            assert_eq!(operation_file_name("mh2k1").unwrap(), "mh2k1.json.gz");
            assert!(operation_file_name("../x").is_err());
            assert!(operation_file_name("index").is_err());
        }

        #[test]
        fn is_listed_as_none_when_there_is_no_folder() {
            let folder = folder();
            assert!(list_operation_files(&folder.path().join("nowhere")).unwrap().is_empty());
        }
    }
}
