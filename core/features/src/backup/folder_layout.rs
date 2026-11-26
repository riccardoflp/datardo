//! Ported from `src/features/backup/folder-layout.ts`
//! Feature: backup.folder-layout
//!
//! What a backup folder holds, the same as `mongodump --out` writes and `mongorestore --dir` reads: a subfolder per
//! database, and for each collection `<name>.bson` (its documents as stored, one after the other) and
//! `<name>.metadata.json`, gzipped as `.bson.gz` and `.metadata.json.gz`; a view has only its metadata. Also the
//! command that restores a backup and the name of a new backup that replaces nothing.

use super::types::{
    BackupChoice, BackupCollection, BackupDatabase, BackupDetails, BackupFormat, CollectionInfo, JsonDocument,
    namespace_of,
};
use crate::compare::pairing::sha1::sha1;
use crate::task::file_names::free_name;
use crate::task::run::path_in;
use crate::tree::types::{compare_names, is_object};
use datardo_shared::feature::{Decided, Failure, FileAction, FileContent, FileStep, Platform, Step};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::json_text;
use datardo_shared::js::{base64_decode, base64_encode, decode_uri_component};
use datardo_shared::json::{Json, js_number, serialize_js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// The metadata of a collection as mongodump writes it, its keys in mongodump's order: `options` (when there are any),
/// `indexes` (without `ns`; none for a view), `uuid` (when known), `collectionName`, `type`.
#[must_use]
pub fn collection_metadata(collection: &CollectionInfo, indexes: &[JsonDocument]) -> JsonDocument {
    let mut metadata = JsonDocument::new();
    if let Some(options) = collection.options.as_ref().filter(|options| !options.is_empty()) {
        metadata.insert("options".to_owned(), Json::Object(options.clone()));
    }
    let kept: Vec<Json> = if collection.type_ == "view" {
        Vec::new()
    } else {
        indexes
            .iter()
            .map(|index| {
                let mut index = index.clone();
                index.shift_remove("ns");
                Json::Object(index)
            })
            .collect()
    };
    metadata.insert("indexes".to_owned(), Json::Array(kept));
    if let Some(uuid) = &collection.uuid {
        metadata.insert("uuid".to_owned(), Json::String(uuid.clone()));
    }
    metadata.insert("collectionName".to_owned(), Json::String(collection.name.clone()));
    metadata.insert("type".to_owned(), Json::String(collection.type_.clone()));
    metadata
}

/// The text of a metadata file: canonical Extended JSON, on one line.
#[must_use]
pub fn metadata_text(metadata: &JsonDocument) -> String {
    json_text(&Json::Object(metadata.clone()))
}

/// The longest encoded name: with `.metadata.json.gz` after it a file's name stays within 255 bytes (mongodump's).
const LONGEST_NAME: usize = 238;
/// How much of a longer name is kept, before `%24` and the 27 characters of its hash (mongodump's numbers).
const KEPT_OF_LONG_NAME: usize = 208;

/// Whether a name is one Windows gives to a device, whatever follows its first dot: `con.bson` is the console there.
/// `/^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|$)/iu`
fn is_reserved_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let after = ["con", "prn", "aux", "nul"].iter().find_map(|device| lower.strip_prefix(device)).or_else(|| {
        ["com", "lpt"]
            .iter()
            .find_map(|device| lower.strip_prefix(device))
            .and_then(|rest| rest.strip_prefix(|digit: char| digit.is_ascii_digit()))
    });
    after.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Whether a byte is kept as it is in a file's name: `/^[A-Za-z0-9_.-]$/u`.
fn is_kept_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')
}

fn escaped(byte: u8) -> String {
    format!("%{byte:02X}")
}

/// The SHA-1 of a name's UTF-8 bytes in base64url without padding, as mongodump ends a name too long for a file.
fn name_hash(name: &str) -> String {
    let hex = sha1(name);
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .filter_map(|index| hex.get(index * 2..index * 2 + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect();
    base64_encode(&bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_owned()
}

/// The name of a collection or of a database as a file's or a folder's name: letters, digits, `_`, `-` and `.` are kept,
/// every other byte of its UTF-8 is `%XX` (`%` itself too, so that decoding gives the name back); a dot at either end
/// is `%2E`, and the first letter of a name Windows reserves for a device is encoded. A result longer than 238
/// characters is cut to its first 208, never inside a `%XX`, and ends with `%24` and the hash of the name, as mongodump
/// does. So no name leaves its folder or names a device, and `mongorestore` decodes them.
#[must_use]
pub fn backup_file_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if is_kept_byte(byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&escaped(byte));
        }
    }
    if let Some(rest) = out.strip_prefix('.') {
        out = format!("%2E{rest}");
    }
    if let Some(rest) = out.strip_suffix('.') {
        out = format!("{rest}%2E");
    }
    if is_reserved_name(&out)
        && let Some(first) = out.bytes().next()
    {
        out = escaped(first) + out.get(1..).unwrap_or_default();
    }
    // The name is ASCII now: its characters are its bytes.
    if out.len() <= LONGEST_NAME {
        return out;
    }
    let percent_at = |index: usize| out.as_bytes().get(index) == Some(&b'%');
    let cut = if percent_at(KEPT_OF_LONG_NAME - 1) {
        1
    } else if percent_at(KEPT_OF_LONG_NAME - 2) {
        2
    } else {
        0
    };
    format!("{}%24{}", out.get(..KEPT_OF_LONG_NAME - cut).unwrap_or_default(), name_hash(name))
}

/// The collection a backup's files are for, from their name without the extension and the `collectionName` of their
/// metadata, when they have one. A name without `%` is the collection's, also in a backup written before the names were
/// encoded. With a `%`, the metadata tells an encoded name (Datardo's, mongodump's, or cut with the name's hash) from a
/// name that has a `%` of its own; without metadata the name is decoded, as `mongorestore` does, or kept.
#[must_use]
pub fn backup_collection_name(file_name: &str, metadata_name: Option<&str>) -> String {
    if !file_name.contains('%') {
        return file_name.to_owned();
    }
    let plain = decode_uri_component(file_name);
    if let Some(metadata_name) = metadata_name {
        let same = file_name == metadata_name
            || plain.as_deref() == Some(metadata_name)
            || backup_file_name(metadata_name) == file_name;
        if same || file_name.ends_with(&format!("%24{}", name_hash(metadata_name))) {
            return metadata_name.to_owned();
        }
    }
    plain.unwrap_or_else(|| file_name.to_owned())
}

/// The database a backup's folder is for. A folder has no metadata, so its name is decoded only when it is exactly what
/// [`backup_file_name`] writes for the decoded name: any other folder (mongodump's, an earlier backup's) keeps its name.
#[must_use]
pub fn backup_database_name(folder_name: &str) -> String {
    if !folder_name.contains('%') {
        return folder_name.to_owned();
    }
    match decode_uri_component(folder_name) {
        Some(plain) if backup_file_name(&plain) == folder_name => plain,
        _ => folder_name.to_owned(),
    }
}

/// The names of a collection's two files in the folder of its database.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionFileNames {
    /// The file of its documents.
    pub documents: String,
    /// The file of its metadata.
    pub metadata: String,
}

/// The names of a collection's two files in the folder of its database, compressed or not, the name encoded. A
/// folder backup's format is `gzip` or `plain`; `archive` is read as `plain`.
#[must_use]
pub fn collection_file_names(collection: &str, format: BackupFormat) -> CollectionFileNames {
    let gzip = if format == BackupFormat::Gzip { ".gz" } else { "" };
    let name = backup_file_name(collection);
    CollectionFileNames { documents: format!("{name}.bson{gzip}"), metadata: format!("{name}.metadata.json{gzip}") }
}

/// A file of a folder, with its size in bytes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Its name.
    pub name: String,
    /// Its size.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    /// For a metadata file whose name has a `%`: the `collectionName` it holds, which tells how to read the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_name: Option<String>,
}

/// What the main process lists of a folder: its files and, one level down, its subfolders and their files.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FolderListing {
    /// Its name.
    pub name: String,
    /// Its path.
    pub path: String,
    /// Its files.
    pub files: Vec<FileEntry>,
    /// Its subfolders.
    pub folders: Vec<FolderListing>,
}

/// Whether a text holds a line terminator, which `.` of a regular expression does not match.
fn has_line_terminator(text: &str) -> bool {
    text.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// A file of a backup: `/^(.+)\.(bson|metadata\.json)(\.gz)?$/u`, its name and whether it holds the documents.
fn backup_file(file_name: &str) -> Option<(&str, bool)> {
    if has_line_terminator(file_name) {
        return None;
    }
    // The longest name first: the shortest ending that matches.
    [(".bson", true), (".bson.gz", true), (".metadata.json", false), (".metadata.json.gz", false)].into_iter().find_map(
        |(ending, documents)| {
            file_name.strip_suffix(ending).filter(|name| !name.is_empty()).map(|name| (name, documents))
        },
    )
}

/// A collection being found, with the `collectionName` of its metadata file.
struct Found {
    collection: BackupCollection,
    collection_name: Option<String>,
}

/// The collections whose files a folder holds, by the name of their files: `system.*` left out, sorted by name.
#[must_use]
pub fn scan_database(files: &[FileEntry]) -> Vec<BackupCollection> {
    let mut found: Vec<(String, Found)> = Vec::new();
    for file in files {
        let Some((name, documents)) = backup_file(&file.name) else { continue };
        let at = match found.iter().position(|(each, _)| each == name) {
            Some(at) => at,
            None => {
                let collection =
                    BackupCollection { name: name.to_owned(), bson: None, metadata: None, meta: None, size: 0.0 };
                found.push((name.to_owned(), Found { collection, collection_name: None }));
                found.len() - 1
            }
        };
        let Some((_, known)) = found.get_mut(at) else { continue };
        if documents {
            known.collection.bson = Some(file.name.clone());
            known.collection.size = file.size;
        } else {
            known.collection.metadata = Some(file.name.clone());
            if let Some(collection_name) = &file.collection_name {
                known.collection_name = Some(collection_name.clone());
            }
        }
    }
    let mut collections: Vec<BackupCollection> = found
        .into_iter()
        .map(|(_, Found { mut collection, collection_name })| {
            collection.name = backup_collection_name(&collection.name, collection_name.as_deref());
            collection
        })
        .filter(|each| !each.name.starts_with("system."))
        .collect();
    collections.sort_by(|one, other| compare_names(&one.name, &other.name));
    collections
}

/// The databases of a backup folder: the folder itself, named after it, when it holds backup files; otherwise each of
/// its subfolders that does, sorted by name. None when no such files are found at either level. A folder's name is
/// decoded when Datardo or mongodump encoded it ([`backup_database_name`]).
#[must_use]
pub fn scan_backup(listing: &FolderListing) -> Vec<BackupDatabase> {
    let own = scan_database(&listing.files);
    if !own.is_empty() {
        return vec![BackupDatabase {
            name: backup_database_name(&listing.name),
            folder: Some(listing.path.clone()),
            collections: own,
        }];
    }
    let mut databases: Vec<BackupDatabase> = listing
        .folders
        .iter()
        .map(|folder| BackupDatabase {
            name: backup_database_name(&folder.name),
            folder: Some(folder.path.clone()),
            collections: scan_database(&folder.files),
        })
        .filter(|database| !database.collections.is_empty())
        .collect();
    databases.sort_by(|one, other| compare_names(&one.name, &other.name));
    databases
}

/// The command that restores a backup with the MongoDB tools: `mongorestore --gzip --archive="<file>"`,
/// `mongorestore --gzip --dir "<folder>"` or `mongorestore --dir "<folder>"`.
#[must_use]
pub fn mongorestore_command(path: &str, format: BackupFormat) -> String {
    match format {
        BackupFormat::Archive => format!("mongorestore --gzip --archive=\"{path}\""),
        BackupFormat::Gzip => format!("mongorestore --gzip --dir \"{path}\""),
        BackupFormat::Plain => format!("mongorestore --dir \"{path}\""),
    }
}

/// `path`, or `path` with `_2`, `_3`… added before `extension` while `existing` holds it: a new backup folder and the
/// output of a scheduled task never replace something.
#[must_use]
pub fn unique_path(path: &str, existing: &HashSet<String>, extension: &str) -> String {
    free_name(path, extension, |candidate| existing.contains(candidate))
}

/// The UUID of `listCollections`'s `info.uuid`, a binary of subtype 4, in hexadecimal.
///
/// # Errors
/// `Invalid character`, as `atob` throws, when its base64 is not base64.
pub fn uuid_hex(value: Option<&Json>) -> Decided<Option<String>> {
    let base64 = value
        .filter(|value| is_object(value))
        .and_then(|value| value.get("$binary"))
        .filter(|binary| is_object(binary))
        .and_then(|binary| binary.get("base64"))
        .and_then(Json::as_str);
    let Some(base64) = base64 else { return Ok(None) };
    let bytes = base64_decode(base64).ok_or_else(|| Failure::new("Invalid character"))?;
    Ok(Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect()))
}

/// A collection of a `listCollections` reply, as a backup describes it.
///
/// # Errors
/// What [`uuid_hex`] fails with.
pub fn collection_info_of(entry: &Json) -> Decided<Option<CollectionInfo>> {
    if !is_object(entry) {
        return Ok(None);
    }
    let Some(name) = entry.get("name").and_then(Json::as_str) else { return Ok(None) };
    let info = entry.get("info").filter(|info| is_object(info));
    let uuid = uuid_hex(info.and_then(|info| info.get("uuid")))?;
    Ok(Some(CollectionInfo {
        name: name.to_owned(),
        type_: entry.get("type").and_then(Json::as_str).unwrap_or("collection").to_owned(),
        options: entry.get("options").and_then(Json::as_object).cloned(),
        uuid,
    }))
}

/// The collections a backup saves of a `listCollections` reply: not `system.*`, sorted by name.
///
/// # Errors
/// What [`uuid_hex`] fails with.
pub fn backup_collections(reply: &Json) -> Decided<Vec<CollectionInfo>> {
    let mut infos = Vec::new();
    for entry in reply.as_array().into_iter().flatten() {
        if let Some(info) = collection_info_of(entry)?
            && !info.name.starts_with("system.")
        {
            infos.push(info);
        }
    }
    infos.sort_by(|one, other| compare_names(&one.name, &other.name));
    Ok(infos)
}

/// What the steps of a folder backup are written for: the system, the connection, the format (`gzip` or `plain`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FolderStepsContext {
    /// The system Datardo runs on.
    pub platform: Platform,
    /// The connection backed up.
    pub connection: ConnectionId,
    /// `gzip` or `plain`.
    pub format: BackupFormat,
}

fn create_folder(path: &str) -> Step {
    Step::File(FileStep {
        text: format!("create folder {path}"),
        on_failure: None,
        group: None,
        action: FileAction::CreateFolder,
        path: path.to_owned(),
        content: None,
    })
}

/// The steps of a folder backup: the new folder, a folder per database, and each collection's files.
#[must_use]
pub fn folder_steps(
    root: &str,
    choice: &BackupChoice,
    details: &BackupDetails,
    context: &FolderStepsContext,
) -> Vec<Step> {
    let gzip = context.format == BackupFormat::Gzip;
    let mut steps = vec![create_folder(root)];
    for each in choice {
        let database_folder = path_in(root, &backup_file_name(&each.database), context.platform);
        steps.push(create_folder(&database_folder));
        for info in &each.collections {
            let names = collection_file_names(&info.name, context.format);
            let namespace = namespace_of(&each.database, &info.name);
            let indexes = details.indexes.get(&namespace).map(Vec::as_slice).unwrap_or_default();
            let metadata = collection_metadata(info, indexes);
            let metadata_path = path_in(&database_folder, &names.metadata, context.platform);
            let documents_path = path_in(&database_folder, &names.documents, context.platform);
            let documents = json!({
                "connection": context.connection,
                "database": each.database,
                "collection": info.name,
                "gzip": gzip,
                "total": js_number(details.counts.get(&namespace).map_or(0.0, |count| count.0)),
            });
            steps.push(Step::File(write(
                &metadata_path,
                "backup.metadata",
                json!({ "text": metadata_text(&metadata), "gzip": gzip }),
            )));
            if info.type_ != "view" {
                steps.push(Step::File(write(&documents_path, "backup.documents", documents)));
            }
        }
    }
    steps
}

/// A step that writes a file with the writer of the main process it names.
#[must_use]
pub fn write(path: &str, writer: &str, args: Json) -> FileStep {
    FileStep {
        text: format!("write {path}"),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent { writer: writer.to_owned(), args }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::backup::testing::collection_info;
    use crate::backup::types::DatabaseCollections;
    use crate::connection::testing::assert_json;
    use datardo_shared::state::{JsNumber, Record};

    fn folder(path: &str, files: &[&str], folders: Vec<FolderListing>) -> FolderListing {
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        let files = files
            .iter()
            .map(|file| FileEntry { name: (*file).to_owned(), size: 100.0, collection_name: None })
            .collect();
        FolderListing { name, path: path.to_owned(), files, folders }
    }

    fn names(listing: &FolderListing) -> Vec<(String, Vec<String>)> {
        scan_backup(listing)
            .into_iter()
            .map(|database| (database.name, database.collections.into_iter().map(|each| each.name).collect()))
            .collect()
    }

    fn named(expected: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        expected
            .iter()
            .map(|(name, collections)| {
                ((*name).to_owned(), collections.iter().map(|each| (*each).to_owned()).collect())
            })
            .collect()
    }

    fn document(value: Json) -> JsonDocument {
        value.as_object().cloned().unwrap_or_default()
    }

    fn texts(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(Step::text).collect()
    }

    mod backup_folder_layout {
        use super::*;

        #[test]
        fn reads_a_folder_of_a_subfolder_per_database() {
            let dump = folder("dump", &[], vec![folder("dump/shop", &["orders.bson", "orders.metadata.json"], vec![])]);
            assert_eq!(names(&dump), named(&[("shop", &["orders"])]));
        }

        #[test]
        fn reads_the_folder_of_one_database_system_files_left_out() {
            let shop = folder("shop", &["orders.bson.gz", "system.views.bson"], vec![]);
            assert_eq!(names(&shop), named(&[("shop", &["orders"])]));
        }

        #[test]
        fn reads_a_collection_that_has_only_its_metadata_a_view() {
            let databases = scan_backup(&folder("shop", &["recent.metadata.json"], vec![]));
            assert_json(
                &databases.first().map(|shop| &shop.collections),
                &json!([{ "name": "recent", "metadata": "recent.metadata.json", "size": 0 }]),
            );
        }

        #[test]
        fn finds_no_database_in_a_folder_without_backup_files_at_any_level() {
            let photos = folder("photos", &["a.jpg"], vec![folder("photos/2024", &["b.jpg"], vec![])]);
            assert_eq!(names(&photos), named(&[]));
        }

        #[test]
        fn sorts_databases_and_collections_by_name() {
            let dump = folder(
                "dump",
                &[],
                vec![
                    folder("dump/shop", &["orders.bson", "carts.bson"], vec![]),
                    folder("dump/crm", &["leads.bson"], vec![]),
                ],
            );
            assert_eq!(names(&dump), named(&[("crm", &["leads"]), ("shop", &["carts", "orders"])]));
        }

        #[test]
        fn never_replaces_a_backup_2_then_3_before_the_extension() {
            let mut taken: HashSet<String> = HashSet::from(["shop-orders-20261101".to_owned()]);
            assert_eq!(unique_path("shop-orders-20261101", &taken, ""), "shop-orders-20261101_2");
            taken.insert("shop-orders-20261101_2".to_owned());
            assert_eq!(unique_path("shop-orders-20261101", &taken, ""), "shop-orders-20261101_3");
            assert_eq!(unique_path("nightly.agz", &HashSet::from(["nightly.agz".to_owned()]), ".agz"), "nightly_2.agz");
        }

        #[test]
        fn writes_the_metadata_of_a_capped_collection_in_mongodump_order() {
            let info = collection_info(
                "events",
                "collection",
                Some(json!({ "capped": true, "size": { "$numberInt": "4096" } })),
                Some("ab12"),
            );
            let metadata = collection_metadata(
                &info,
                &[
                    document(json!({
                        "v": { "$numberInt": "2" }, "key": { "_id": { "$numberInt": "1" } }, "name": "_id_", "ns": "shop.events"
                    })),
                    document(
                        json!({ "v": { "$numberInt": "2" }, "key": { "at": { "$numberInt": "-1" } }, "name": "at_-1" }),
                    ),
                ],
            );
            assert_eq!(metadata.keys().collect::<Vec<_>>(), ["options", "indexes", "uuid", "collectionName", "type"]);
            assert_eq!(
                metadata.get("indexes"),
                Some(&json!([
                    { "v": { "$numberInt": "2" }, "key": { "_id": { "$numberInt": "1" } }, "name": "_id_" },
                    { "v": { "$numberInt": "2" }, "key": { "at": { "$numberInt": "-1" } }, "name": "at_-1" },
                ]))
            );
            assert!(metadata_text(&metadata).contains(r#""collectionName":"events","type":"collection""#));
        }

        #[test]
        fn gives_a_view_options_with_viewon_and_pipeline_no_indexes_the_type_view() {
            let view = collection_info("recent", "view", Some(json!({ "viewOn": "orders", "pipeline": [] })), None);
            assert_eq!(
                Json::Object(collection_metadata(&view, &[document(json!({ "name": "_id_" }))])),
                json!({
                    "options": { "viewOn": "orders", "pipeline": [] }, "indexes": [], "collectionName": "recent", "type": "view"
                })
            );
        }

        #[test]
        fn writes_no_options_key_for_a_collection_without_options() {
            let metadata = collection_metadata(&collection_info("orders", "collection", None, None), &[]);
            assert!(!metadata.contains_key("options"));
        }

        #[test]
        fn says_the_command_that_restores_each_format() {
            assert_eq!(
                mongorestore_command("D:\\b\\shop.agz", BackupFormat::Archive),
                "mongorestore --gzip --archive=\"D:\\b\\shop.agz\""
            );
            assert_eq!(
                mongorestore_command("D:\\b\\shop", BackupFormat::Gzip),
                "mongorestore --gzip --dir \"D:\\b\\shop\""
            );
            assert_eq!(mongorestore_command("D:\\b\\shop", BackupFormat::Plain), "mongorestore --dir \"D:\\b\\shop\"");
        }

        #[test]
        fn writes_a_folder_per_database_and_the_two_files_of_a_collection_the_metadata_only_for_a_view() {
            let choice = vec![DatabaseCollections {
                database: "shop".into(),
                collections: vec![
                    collection_info("orders", "collection", None, None),
                    collection_info("recent", "view", Some(json!({ "viewOn": "orders", "pipeline": [] })), None),
                ],
            }];
            let details = BackupDetails {
                indexes: Record::new(),
                counts: [("shop.orders", JsNumber(3.0))].into_iter().collect(),
            };
            let context = FolderStepsContext {
                platform: Platform::Windows,
                connection: ConnectionId::from("c-local"),
                format: BackupFormat::Gzip,
            };
            let steps = folder_steps("D:\\b\\Local_1", &choice, &details, &context);
            assert_eq!(
                texts(&steps),
                [
                    "create folder D:\\b\\Local_1",
                    "create folder D:\\b\\Local_1\\shop",
                    "write D:\\b\\Local_1\\shop\\orders.metadata.json.gz",
                    "write D:\\b\\Local_1\\shop\\orders.bson.gz",
                    "write D:\\b\\Local_1\\shop\\recent.metadata.json.gz",
                ]
            );
        }

        #[test]
        fn encodes_every_name_that_is_not_plain_letters_digits_and_into_a_file_name() {
            let names = ["a/b", "../x", "con", "nul.txt", "%2e%2e", "été"].map(backup_file_name);
            assert_eq!(names, ["a%2Fb", "%2E.%2Fx", "%63on", "%6Eul.txt", "%252e%252e", "%C3%A9t%C3%A9"]);
            assert_eq!(
                collection_file_names("a/b", BackupFormat::Plain),
                CollectionFileNames { documents: "a%2Fb.bson".into(), metadata: "a%2Fb.metadata.json".into() }
            );
        }

        #[test]
        fn keeps_the_names_that_need_nothing_as_they_are() {
            let names = ["console", "fs.files", "orders_2026-01"].map(backup_file_name);
            assert_eq!(names, ["console", "fs.files", "orders_2026-01"]);
        }

        #[test]
        fn cuts_a_name_longer_than_238_characters_and_ends_it_with_the_hash_of_the_name_as_mongodump_does() {
            let long = backup_file_name(&"a".repeat(300));
            assert_eq!(long.len(), 238);
            let (kept, hash) = long.split_at(208);
            assert_eq!(kept, "a".repeat(208));
            let hash = hash.strip_prefix("%24").unwrap_or_default();
            assert_eq!(hash.len(), 27);
            assert!(hash.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'));
            let cut = backup_file_name(&format!("{}/{}", "a".repeat(207), "b".repeat(100)));
            assert_eq!(cut.get(..207), Some("a".repeat(207).as_str()));
            assert_eq!(cut.get(207..210), Some("%24"));
        }

        #[test]
        fn never_gives_a_path_a_device_or_the_same_file_for_two_names() {
            let names =
                ["a/b", "a\\b", "a:b", "con", "CON.x", "lpt9", "up/../../../escaped", "..", ".", "a\u{7}b", "%", "%25"];
            let files = names.map(backup_file_name);
            for file in &files {
                assert!(!file.contains(['/', '\\', ':']), "{file}");
                assert!(file.chars().all(|character| u32::from(character) >= 32), "{file}");
                assert!(!is_reserved_name(file), "{file}");
                assert!(!file.starts_with('.') && !file.ends_with('.'), "{file}");
            }
            assert_eq!(files.iter().collect::<HashSet<_>>().len(), names.len());
        }

        #[test]
        fn reads_the_collection_of_a_file_from_its_metadata_and_decodes_a_name_without_metadata() {
            assert_eq!(backup_collection_name("a%2Fb", Some("a/b")), "a/b");
            assert_eq!(backup_collection_name("a%2Fb", Some("a%2Fb")), "a%2Fb");
            assert_eq!(backup_collection_name("a%2Fb", None), "a/b");
            assert_eq!(backup_collection_name("100%", None), "100%");
            assert_eq!(backup_collection_name("a:b", None), "a:b");
            let long = "z".repeat(300);
            assert_eq!(backup_collection_name(&backup_file_name(&long), Some(&long)), long);
        }

        #[test]
        fn leaves_out_the_system_collections_whatever_their_file_is_called() {
            let shop = folder("shop", &["system.views.bson", "system%2Eviews.bson", "orders.bson"], vec![]);
            assert_eq!(names(&shop), named(&[("shop", &["orders"])]));
        }

        #[test]
        fn decodes_a_database_folder_only_when_datardo_or_mongodump_encoded_it() {
            assert_eq!(backup_database_name("%6Eul"), "nul");
            assert_eq!(backup_database_name("50%"), "50%");
            assert_eq!(backup_database_name("shop"), "shop");
        }

        #[test]
        fn reads_a_folder_of_encoded_names_of_names_written_as_they_are_and_of_mongodump() {
            let file = |name: &str, collection_name: Option<&str>| FileEntry {
                name: name.to_owned(),
                size: 10.0,
                collection_name: collection_name.map(str::to_owned),
            };
            let dump = FolderListing {
                name: "dump".into(),
                path: "dump".into(),
                files: vec![],
                folders: vec![FolderListing {
                    name: "shop".into(),
                    path: "dump/shop".into(),
                    files: vec![
                        file("a%2Fb.bson", None),
                        file("a%2Fb.metadata.json", Some("a/b")),
                        file("%63on.bson", None),
                        file("%63on.metadata.json", Some("con")),
                        file("a:b.bson", None),
                        file("p%2Fq.bson", None),
                        file("p%2Fq.metadata.json", Some("p%2Fq")),
                    ],
                    folders: vec![],
                }],
            };
            assert_eq!(names(&dump), named(&[("shop", &["a:b", "a/b", "con", "p%2Fq"])]));
            let databases = scan_backup(&dump);
            let found = databases.first().and_then(|shop| shop.collections.iter().find(|each| each.name == "a/b"));
            assert_json(
                &found,
                &json!({ "name": "a/b", "bson": "a%2Fb.bson", "metadata": "a%2Fb.metadata.json", "size": 10 }),
            );
        }

        #[test]
        fn writes_the_folder_of_a_database_and_the_files_of_a_collection_with_encoded_names() {
            let choice = vec![DatabaseCollections {
                database: "shop".into(),
                collections: vec![collection_info("up/../x", "collection", None, None)],
            }];
            let context = FolderStepsContext {
                platform: Platform::Linux,
                connection: ConnectionId::from("c-local"),
                format: BackupFormat::Plain,
            };
            let steps = folder_steps("/b/L", &choice, &BackupDetails::default(), &context);
            assert_eq!(
                texts(&steps),
                [
                    "create folder /b/L",
                    "create folder /b/L/shop",
                    "write /b/L/shop/up%2F..%2Fx.metadata.json",
                    "write /b/L/shop/up%2F..%2Fx.bson",
                ]
            );
        }
    }
}
