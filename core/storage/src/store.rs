//! One file of the data folder (data.md): JSON whose first field is `"version"`, read with its migrations, written
//! atomically by one writer a moment after its last change. What happens with a file that is missing, older, newer or
//! damaged is the table of data.md, "Versions" (R15.1 to R15.4).
//!
//! Ported from `src/storage/store.ts`. The store is synchronous: the application holds it behind a lock and calls
//! [`Store::write_if_due`] from a timer, or [`Store::flush`] at quit, which TypeScript's `setTimeout` did.

use crate::js;
use datardo_shared::json::{Json, JsonObject};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A migration from one version to the next: pure, from the old object to the new one (R15.2).
pub type Migration = fn(JsonObject) -> JsonObject;

/// Why the content of a file could not be read: the file is then set aside as damaged.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Unreadable(pub String);

impl Unreadable {
    /// A reason in words.
    #[must_use]
    pub fn new(reason: &str) -> Self {
        Self(reason.to_owned())
    }
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unreadable {}

/// What a kind of stored file is: its name, its current version, how to read and write its content.
pub trait StoredFile {
    /// The content, as it is kept in memory.
    type Value: Clone;
    /// The path in the data folder, with `/`: `settings.json`, `state/<id>.json`.
    fn path(&self) -> String;
    /// What the file holds, in words, for the messages: `The settings`.
    fn holds(&self) -> &'static str;
    /// The current version.
    fn version(&self) -> u64;
    /// The migration that turns version `from` into `from + 1`; none by default.
    fn migration(&self, from: u64) -> Option<Migration> {
        let _ = from;
        None
    }
    /// The content when the file is missing or set aside.
    fn empty(&self) -> Self::Value;
    /// The content from the object of the current version.
    ///
    /// # Errors
    /// When it cannot be read: the file is set aside.
    fn read(&self, object: &JsonObject) -> Result<Self::Value, Unreadable>;
    /// The object to write, without `version`.
    fn write(&self, value: &Self::Value) -> JsonObject;
}

/// How a file was found when it was opened.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Found {
    /// No file: read as empty.
    Missing,
    /// A file of the current version.
    Current,
    /// A file of an older version, migrated in memory and copied aside.
    Older {
        /// Its version.
        version: u64,
    },
    /// A file of a newer version: read as far as understood, never written.
    Newer {
        /// Its version.
        version: u64,
    },
    /// A file that could not be read, renamed aside.
    Damaged {
        /// Its new path.
        set_aside_as: PathBuf,
    },
}

/// How long a store waits after its last change before it writes (data.md, "How it is written").
pub const WRITE_DELAY: Duration = Duration::from_millis(300);

/// How long a rename is tried again when another program holds the file on Windows.
const RENAME_RETRY: Duration = Duration::from_millis(1000);

/// The modes of what Datardo writes in its data folder on macOS and Linux: readable only by the user, whatever the
/// `umask` (platform.md, "Per system"; R14.11). Windows keeps the profile folder's permissions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PrivateModes {
    /// The mode of a folder: `0700`.
    pub folder: u32,
    /// The mode of a file: `0600`.
    pub file: u32,
}

/// The private modes on this system; none on Windows.
pub const PRIVATE_MODES: Option<PrivateModes> =
    if cfg!(unix) { Some(PrivateModes { folder: 0o700, file: 0o600 }) } else { None };

/// A stored file opened from a data folder: its content, kept in memory, and written back when it changes.
#[derive(Debug)]
pub struct Store<K: StoredFile> {
    kind: K,
    full_path: PathBuf,
    value: K::Value,
    found: Found,
    /// When the change waiting to be written was made.
    pending: Option<Instant>,
}

impl<K: StoredFile> Store<K> {
    /// Opens nothing yet: [`Store::load`] reads the file.
    pub fn new(folder: &Path, kind: K) -> Self {
        let full_path = path_in(folder, &kind.path());
        Self { value: kind.empty(), kind, full_path, found: Found::Missing, pending: None }
    }

    /// The kind of file.
    pub fn kind(&self) -> &K {
        &self.kind
    }

    /// The full path of the file.
    pub fn full_path(&self) -> &Path {
        &self.full_path
    }

    /// Reads the file, migrating or setting it aside as data.md says, and tells how it was found.
    ///
    /// # Errors
    /// When the file is there and cannot be read, or cannot be copied or renamed aside.
    pub fn load(&mut self) -> io::Result<Found> {
        self.load_at(SystemTime::now())
    }

    /// [`Store::load`], with the time that names a file set aside.
    ///
    /// # Errors
    /// As [`Store::load`].
    pub fn load_at(&mut self, now: SystemTime) -> io::Result<Found> {
        let text = match fs::read(&self.full_path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if is_missing(&error) => {
                self.found = Found::Missing;
                self.value = self.kind.empty();
                return Ok(self.found.clone());
            }
            Err(error) => return Err(error),
        };
        self.found = self.understand(&text, now)?;
        Ok(self.found.clone())
    }

    /// The content in memory.
    pub fn get(&self) -> &K::Value {
        &self.value
    }

    /// How the file was found, which decides whether it may be written.
    pub fn status(&self) -> &Found {
        &self.found
    }

    /// Whether changes can be saved: never to a file of a newer version (R15.3).
    pub fn is_writable(&self) -> bool {
        !matches!(self.found, Found::Newer { .. })
    }

    /// Changes the content, to be written a moment later. Refused for a file of a newer version.
    pub fn set(&mut self, value: K::Value) -> bool {
        self.set_at(value, Instant::now())
    }

    /// [`Store::set`], at a given time.
    pub fn set_at(&mut self, value: K::Value, now: Instant) -> bool {
        if !self.is_writable() {
            return false;
        }
        self.value = value;
        self.pending = Some(now);
        true
    }

    /// When the change waiting to be written was made, if one is waiting.
    pub fn pending_since(&self) -> Option<Instant> {
        self.pending
    }

    /// Writes what is waiting when [`WRITE_DELAY`] has passed since the last change; tells whether it wrote.
    ///
    /// # Errors
    /// When the file cannot be written; the change then stays waiting.
    pub fn write_if_due(&mut self, now: Instant) -> io::Result<bool> {
        match self.pending {
            Some(since) if now.saturating_duration_since(since) >= WRITE_DELAY => self.flush().map(|()| true),
            _ => Ok(false),
        }
    }

    /// Writes now what is waiting to be written: at quit.
    ///
    /// # Errors
    /// When the file cannot be written; the change then stays waiting.
    pub fn flush(&mut self) -> io::Result<()> {
        if self.pending.is_none() {
            return Ok(());
        }
        let mut object = JsonObject::new();
        object.insert("version".to_owned(), Json::from(self.kind.version()));
        for (key, value) in self.kind.write(&self.value) {
            object.insert(key, value);
        }
        let content = format!("{}\n", js::pretty(&Json::Object(object)));
        write_atomically(&self.full_path, content.as_bytes(), true)?;
        self.pending = None;
        if self.is_writable() {
            self.found = Found::Current;
        }
        Ok(())
    }

    fn understand(&mut self, text: &str, now: SystemTime) -> io::Result<Found> {
        let Some(object) = js::parse_object(text) else {
            return self.set_aside(now);
        };
        let Some(version) = version_of(object.get("version")) else {
            return self.set_aside(now);
        };
        if version > self.kind.version() {
            self.value = self.kind.read(&object).unwrap_or_else(|_| self.kind.empty());
            return Ok(Found::Newer { version });
        }
        match self.migrate(object, version).and_then(|object| self.kind.read(&object)) {
            Ok(value) => self.value = value,
            Err(_) => return self.set_aside(now),
        }
        if version < self.kind.version() {
            fs::copy(&self.full_path, sibling(&self.full_path, &format!(".v{version}.bak")))?;
            return Ok(Found::Older { version });
        }
        Ok(Found::Current)
    }

    fn migrate(&self, object: JsonObject, from: u64) -> Result<JsonObject, Unreadable> {
        let mut current = object;
        for version in from..self.kind.version() {
            let migration = self
                .kind
                .migration(version)
                .ok_or_else(|| Unreadable(format!("{} has no migration from version {version}.", self.kind.path())))?;
            current = migration(current);
        }
        Ok(current)
    }

    fn set_aside(&mut self, now: SystemTime) -> io::Result<Found> {
        let set_aside_as = sibling(&self.full_path, &format!(".damaged-{}.json", stamp(now)));
        fs::rename(&self.full_path, &set_aside_as)?;
        self.value = self.kind.empty();
        Ok(Found::Damaged { set_aside_as })
    }
}

/// A version is a whole number from 1, as JavaScript's `Number.isInteger` sees it (`1.0` is one).
fn version_of(value: Option<&Json>) -> Option<u64> {
    let number = value?.as_f64()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (number.fract() == 0.0 && (1.0..9_007_199_254_740_992.0).contains(&number)).then_some(number as u64)
}

/// The path of a file of the data folder, from its path with `/`.
pub(crate) fn path_in(folder: &Path, path: &str) -> PathBuf {
    path.split('/').fold(folder.to_path_buf(), |full, part| full.join(part))
}

/// The file beside `path` whose name ends, instead of `.json`, with `suffix`.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let text = path.as_os_str().to_string_lossy();
    let base = text.strip_suffix(".json").unwrap_or(&text);
    PathBuf::from(format!("{base}{suffix}"))
}

/// The time as `2026-11-18_09-30-05-007` in UTC: `toISOString()` with `:` and `.` as `-`, `T` as `_`, no `Z`.
fn stamp(now: SystemTime) -> String {
    let millis = now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
    let (days, of_day) = (millis / 86_400_000, millis % 86_400_000);
    let (year, month, day) = civil_from_days(i64::try_from(days).unwrap_or(0));
    let (hours, minutes, seconds, ms) = (of_day / 3_600_000, of_day / 60_000 % 60, of_day / 1000 % 60, of_day % 1000);
    format!("{year:04}-{month:02}-{day:02}_{hours:02}-{minutes:02}-{seconds:02}-{ms:03}")
}

/// The date of a day counted from 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Whether an error says the file is not there. A file in place of one of its folders says `ENOTDIR` on Linux and
/// macOS, `ENOENT` on Windows: either way it is not there.
pub(crate) fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// Makes a folder and those above it, `0700` when `private` on macOS and Linux.
fn make_folders(folder: &Path, private: bool) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    if let (true, Some(modes)) = (private, PRIVATE_MODES) {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(modes.folder);
    }
    #[cfg(not(unix))]
    let _ = private;
    builder.create(folder)
}

/// Opens a file to write it whole, `0600` when `private` on macOS and Linux, also when it was there with other modes.
fn open_to_write(path: &Path, private: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let (true, Some(modes)) = (private, PRIVATE_MODES) {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(modes.file);
        let file = options.open(path)?;
        // A file left beside by a write that did not end keeps the mode it was made with: set it again.
        file.set_permissions(fs::Permissions::from_mode(modes.file))?;
        return Ok(file);
    }
    #[cfg(not(unix))]
    let _ = private;
    options.open(path)
}

/// Writes beside, flushes, then renames over the old file (R15.4). A file of the data folder is `private`: on macOS
/// and Linux it is written `0600` in folders made `0700`; a file the user picked keeps the modes of the user's `umask`.
///
/// # Errors
/// The system's, when a folder, the file beside or the rename fails.
pub fn write_atomically(path: &Path, content: &[u8], private: bool) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        make_folders(folder, private)?;
    }
    let temporary = beside(path);
    {
        let mut file = open_to_write(&temporary, private)?;
        file.write_all(content)?;
        file.sync_all()?;
    }
    rename_with_retry(&temporary, path)
}

/// Writes a file of the data folder at once, for a file written once (an operation of the undo history).
///
/// # Errors
/// The system's.
pub fn write_once(folder: &Path, path: &str, content: &[u8]) -> io::Result<()> {
    let full_path = path_in(folder, path);
    if let Some(parent) = full_path.parent() {
        make_folders(parent, true)?;
    }
    let temporary = beside(&full_path);
    open_to_write(&temporary, true)?.write_all(content)?;
    rename_with_retry(&temporary, &full_path)
}

/// `<path>.tmp`.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let until = Instant::now() + RENAME_RETRY;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error)
                if Instant::now() < until
                    && matches!(error.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the tests of the stored files share.

    use std::path::Path;

    /// A fresh folder, deleted when dropped.
    pub(crate) fn folder() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("datardo-storage-").tempdir().unwrap()
    }

    /// The text of a file.
    pub(crate) fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// The JSON of a file.
    pub(crate) fn json(path: &Path) -> serde_json::Value {
        serde_json::from_str(&read(path)).unwrap()
    }

    /// Writes a file, making its folders.
    pub(crate) fn put(path: &Path, content: impl AsRef<[u8]>) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    /// The names in a folder, sorted.
    pub(crate) fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A recorded file of `test/fixtures`, by its path below it.
    pub(crate) fn fixture(path: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures").join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    #[derive(Clone, PartialEq, Debug)]
    struct Example {
        names: Vec<String>,
    }

    struct ExampleFile;

    fn names_of(old: JsonObject) -> JsonObject {
        let name = old.get("name").and_then(Json::as_str).unwrap_or_default();
        let mut object = JsonObject::new();
        object.insert("names".to_owned(), json!([name]));
        object
    }

    impl StoredFile for ExampleFile {
        type Value = Example;
        fn path(&self) -> String {
            "state/example.json".to_owned()
        }
        fn holds(&self) -> &'static str {
            "The example"
        }
        fn version(&self) -> u64 {
            2
        }
        fn migration(&self, from: u64) -> Option<Migration> {
            (from == 1).then_some(names_of as Migration)
        }
        fn empty(&self) -> Example {
            Example { names: vec![] }
        }
        fn read(&self, object: &JsonObject) -> Result<Example, Unreadable> {
            let names = object.get("names").and_then(Json::as_array).ok_or_else(|| Unreadable::new("names"))?;
            Ok(Example {
                names: names.iter().map(|name| name.as_str().map_or_else(|| name.to_string(), str::to_owned)).collect(),
            })
        }
        fn write(&self, value: &Example) -> JsonObject {
            let mut object = JsonObject::new();
            object.insert("names".to_owned(), json!(value.names));
            object
        }
    }

    fn example(names: &[&str]) -> Example {
        Example { names: names.iter().map(|name| (*name).to_owned()).collect() }
    }

    fn setup() -> tempfile::TempDir {
        let folder = folder();
        std::fs::create_dir(folder.path().join("state")).unwrap();
        folder
    }

    fn stored(folder: &Path, text: &str) {
        put(&folder.join("state").join("example.json"), text);
    }

    mod the_stored_files {
        use super::*;

        #[test]
        fn read_a_missing_file_as_empty_and_write_it_with_its_version_first() {
            let folder = setup();
            let mut store = Store::new(folder.path(), ExampleFile);
            assert_eq!(store.load().unwrap(), Found::Missing);
            assert_eq!(store.get(), &example(&[]));
            store.set(example(&["a"]));
            store.flush().unwrap();
            let text = read(&folder.path().join("state").join("example.json"));
            assert_eq!(text, "{\n  \"version\": 2,\n  \"names\": [\n    \"a\"\n  ]\n}\n");
        }

        #[test]
        fn migrate_an_older_file_in_memory_and_keep_the_old_one_aside_before_writing() {
            let folder = setup();
            stored(folder.path(), r#"{ "version": 1, "name": "old" }"#);
            let mut store = Store::new(folder.path(), ExampleFile);
            assert_eq!(store.load().unwrap(), Found::Older { version: 1 });
            assert_eq!(store.get(), &example(&["old"]));
            assert!(read(&folder.path().join("state").join("example.v1.bak")).contains("\"name\": \"old\""));
        }

        #[test]
        fn never_write_a_file_of_a_newer_version() {
            let folder = setup();
            stored(folder.path(), r#"{ "version": 3, "names": ["new"] }"#);
            let mut store = Store::new(folder.path(), ExampleFile);
            assert_eq!(store.load().unwrap(), Found::Newer { version: 3 });
            assert_eq!(store.get(), &example(&["new"]));
            assert!(!store.set(example(&["changed"])));
            store.flush().unwrap();
            assert_eq!(
                read(&folder.path().join("state").join("example.json")),
                r#"{ "version": 3, "names": ["new"] }"#
            );
        }

        #[test]
        fn set_a_damaged_file_aside_and_read_it_as_empty_deleting_nothing() {
            let folder = setup();
            stored(folder.path(), "{ not json");
            let mut store = Store::new(folder.path(), ExampleFile);
            // 2026-11-18T09:30:05.007Z
            let now = UNIX_EPOCH + Duration::from_millis(1_794_994_205_007);
            let found = store.load_at(now).unwrap();
            assert_eq!(
                found,
                Found::Damaged {
                    set_aside_as: folder.path().join("state").join("example.damaged-2026-11-18_09-30-05-007.json")
                }
            );
            assert_eq!(store.get(), &example(&[]));
            assert_eq!(names(&folder.path().join("state")), ["example.damaged-2026-11-18_09-30-05-007.json"]);
        }

        #[test]
        fn set_aside_a_file_without_a_version() {
            let folder = setup();
            stored(folder.path(), r#"{ "names": [] }"#);
            let mut store = Store::new(folder.path(), ExampleFile);
            assert!(matches!(store.load().unwrap(), Found::Damaged { .. }));
        }

        #[test]
        fn write_the_last_change_only_a_moment_after_it() {
            let folder = setup();
            let mut store = Store::new(folder.path(), ExampleFile);
            store.load().unwrap();
            let start = Instant::now();
            store.set_at(example(&["1"]), start);
            store.set_at(example(&["2"]), start + Duration::from_millis(100));
            assert!(!store.write_if_due(start + Duration::from_millis(300)).unwrap());
            assert!(!folder.path().join("state").join("example.json").exists());
            assert!(store.write_if_due(start + Duration::from_millis(400)).unwrap());
            store.flush().unwrap();
            assert_eq!(
                json(&folder.path().join("state").join("example.json")),
                json!({ "version": 2, "names": ["2"] })
            );
            assert_eq!(names(&folder.path().join("state")), ["example.json"]);
        }
    }

    #[test]
    fn found_crosses_as_the_typescript_union() {
        let damaged = Found::Damaged { set_aside_as: PathBuf::from("a.json") };
        assert_eq!(serde_json::to_value(&damaged).unwrap(), json!({ "kind": "damaged", "setAsideAs": "a.json" }));
        assert_eq!(
            serde_json::to_value(Found::Older { version: 1 }).unwrap(),
            json!({ "kind": "older", "version": 1 })
        );
        assert_eq!(serde_json::to_value(Found::Missing).unwrap(), json!({ "kind": "missing" }));
    }
}
