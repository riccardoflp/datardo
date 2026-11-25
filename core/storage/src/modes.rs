//! The modes of the data folder, set again at each start (platform.md, "Per system"; R14.11, T25): on macOS and Linux
//! the folder and Datardo's folders in it `0700`, Datardo's files `0600`, so that what an older version made with the
//! `umask`'s modes is closed too. `chromium/` is Electron's and is left as it is; a link is never followed. A mode that
//! cannot be set is said once and stops nothing.
//!
//! Ported from `src/storage/modes.ts`.

use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};

/// The folders of the data folder that are Datardo's own (data.md, "The data folder").
pub const OWN_FOLDERS: [&str; 4] = ["state", "saved-queries", "undo", "tasks"];

/// What was changed, and the first path whose mode could not be set.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModesSet {
    /// How many modes were set.
    pub changed: u32,
    /// How many could not be.
    pub failed: u32,
    /// The first path whose mode could not be set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_failure: Option<PathBuf>,
}

/// Sets one mode: `chmod`, replaced by the tests.
pub type ChangeMode<'a> = &'a mut dyn FnMut(&Path, u32) -> io::Result<()>;

/// [`close_data_folder_with`] with the system's `chmod`, and nothing said.
pub fn close_data_folder(folder: &Path) -> ModesSet {
    close_data_folder_with(folder, &mut |_| (), &mut chmod)
}

/// Sets the modes of the data folder `folder` and of what it holds of Datardo's own: its files, and the folders
/// [`OWN_FOLDERS`] with all they hold. Nothing is done on Windows. `said` is told once when a mode could not be set;
/// `change` sets one mode.
pub fn close_data_folder_with(folder: &Path, said: &mut dyn FnMut(&str), change: ChangeMode<'_>) -> ModesSet {
    let mut tally = ModesSet::default();
    close(folder, &mut tally, change);
    if tally.failed > 0 {
        let first = tally.first_failure.as_deref().unwrap_or(folder).display().to_string();
        let modes = if tally.failed == 1 { "mode" } else { "modes" };
        said(&format!(
            "The data folder could not be made readable only by you: {} {modes} not set, the first of {first}.",
            tally.failed
        ));
    }
    tally
}

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn chmod(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn close(folder: &Path, tally: &mut ModesSet, change: ChangeMode<'_>) {
    use crate::store::PRIVATE_MODES;
    let Some(modes) = PRIVATE_MODES else { return };
    let Ok(found) = std::fs::symlink_metadata(folder) else { return };
    if !found.is_dir() {
        return;
    }
    set_mode(folder, &found, modes.folder, tally, change);
    for name in names_in(folder, tally) {
        let path = folder.join(&name);
        let Ok(entry) = std::fs::symlink_metadata(&path) else { continue };
        if entry.is_file() {
            set_mode(&path, &entry, modes.file, tally, change);
        } else if entry.is_dir() && OWN_FOLDERS.contains(&name.as_str()) {
            close_folder(&path, &entry, tally, change);
        }
    }
}

#[cfg(not(unix))]
fn close(_folder: &Path, _tally: &mut ModesSet, _change: ChangeMode<'_>) {}

#[cfg(unix)]
fn close_folder(folder: &Path, found: &std::fs::Metadata, tally: &mut ModesSet, change: ChangeMode<'_>) {
    use crate::store::PRIVATE_MODES;
    let Some(modes) = PRIVATE_MODES else { return };
    set_mode(folder, found, modes.folder, tally, change);
    for name in names_in(folder, tally) {
        let path = folder.join(&name);
        let Ok(entry) = std::fs::symlink_metadata(&path) else { continue };
        if entry.is_file() {
            set_mode(&path, &entry, modes.file, tally, change);
        } else if entry.is_dir() {
            close_folder(&path, &entry, tally, change);
        }
    }
}

#[cfg(unix)]
fn names_in(folder: &Path, tally: &mut ModesSet) -> Vec<String> {
    match std::fs::read_dir(folder) {
        Ok(entries) => {
            let mut names: Vec<String> =
                entries.filter_map(Result::ok).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
        Err(_) => {
            failed(folder, tally);
            Vec::new()
        }
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, found: &std::fs::Metadata, wanted: u32, tally: &mut ModesSet, change: ChangeMode<'_>) {
    use std::os::unix::fs::MetadataExt as _;
    if found.mode() & 0o777 == wanted {
        return;
    }
    match change(path, wanted) {
        Ok(()) => tally.changed += 1,
        Err(_) => failed(path, tally),
    }
}

#[cfg(unix)]
fn failed(path: &Path, tally: &mut ModesSet) {
    tally.failed += 1;
    if tally.first_failure.is_none() {
        tally.first_failure = Some(path.to_path_buf());
    }
}

#[cfg(all(test, unix))]
mod tests {
    //! Ported from `test/integration/storage/modes.test.ts`, which needs no server.

    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store, StoredFile, Unreadable, write_atomically, write_once};
    use datardo_shared::json::JsonObject;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
    use std::sync::Mutex;

    /// The `umask` is the process's: the tests that rely on it take turns.
    static UMASK: Mutex<()> = Mutex::new(());

    struct Names;

    impl StoredFile for Names {
        type Value = Vec<String>;
        fn path(&self) -> String {
            "state/c1.json".to_owned()
        }
        fn holds(&self) -> &'static str {
            "The names"
        }
        fn version(&self) -> u64 {
            1
        }
        fn empty(&self) -> Vec<String> {
            vec![]
        }
        fn read(&self, _object: &JsonObject) -> Result<Vec<String>, Unreadable> {
            Ok(vec![])
        }
        fn write(&self, value: &Vec<String>) -> JsonObject {
            let mut object = JsonObject::new();
            object.insert("names".to_owned(), serde_json::json!(value));
            object
        }
    }

    fn mode_of(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().mode() & 0o777
    }

    fn make(path: &Path, mode: u32) {
        fs::DirBuilder::new().recursive(true).mode(mode).create(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn file(path: &Path, mode: u32) {
        fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    mod the_modes_of_the_data_folder {
        use super::*;

        #[test]
        fn writes_a_stored_file_0600_in_folders_0700_with_a_umask_of_022() {
            let _turn = UMASK.lock();
            let root = folder();
            let folder = root.path().join("data");
            let mut store = Store::new(&folder, Names);
            assert_eq!(store.load().unwrap(), Found::Missing);
            store.set(vec!["Ada".to_owned()]);
            store.flush().unwrap();
            assert_eq!(mode_of(&folder.join("state").join("c1.json")), 0o600);
            assert_eq!(mode_of(&folder.join("state")), 0o700);
            assert_eq!(mode_of(&folder), 0o700);
            write_once(&folder, "undo/op-1.json.gz", b"x").unwrap();
            assert_eq!(mode_of(&folder.join("undo").join("op-1.json.gz")), 0o600);
            assert_eq!(mode_of(&folder.join("undo")), 0o700);
        }

        #[test]
        fn closes_again_a_file_left_beside_by_a_write_that_did_not_end() {
            let root = folder();
            let folder = root.path().join("data");
            fs::create_dir_all(&folder).unwrap();
            file(&folder.join("settings.json.tmp"), 0o644);
            write_atomically(&folder.join("settings.json"), b"{}", true).unwrap();
            assert_eq!(mode_of(&folder.join("settings.json")), 0o600);
        }

        #[test]
        fn leaves_a_file_the_user_picked_to_the_umask() {
            let _turn = UMASK.lock();
            let root = folder();
            let path = root.path().join("data").join("export").join("orders.json");
            write_atomically(&path, b"[]", false).unwrap();
            let umask = !mode_of(&path) & 0o666;
            // With the usual umask of 022 the file is 0644: whatever it is, it is the umask's, not 0600.
            assert_eq!(mode_of(&path), 0o666 & !umask);
            assert_ne!(umask, 0o066);
        }

        #[test]
        fn sets_0600_and_0700_at_start_on_files_and_folders_made_0644_and_0755_by_hand_and_leaves_chromium() {
            let root = folder();
            let folder = root.path().join("data");
            for each in ["state", "saved-queries", "undo/deep", "tasks", "chromium/Cache"] {
                make(&path_of(&folder, each), 0o755);
            }
            let files = [
                "settings.json",
                "secrets.json",
                "connections.damaged-2026-01-01_10-00-00-000.json",
                "state/c1.json",
                "saved-queries/c1.json",
                "undo/index.json",
                "undo/deep/op.json.gz",
                "tasks/tasks.json",
                "chromium/Cache/data_0",
            ];
            for each in files {
                file(&path_of(&folder, each), 0o644);
            }
            for each in ["undo", "chromium"] {
                fs::set_permissions(folder.join(each), fs::Permissions::from_mode(0o755)).unwrap();
            }
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
            let outside = root.path().join("outside");
            make(&outside, 0o755);
            std::os::unix::fs::symlink(&outside, folder.join("state").join("linked")).unwrap();
            let mut said = Vec::new();
            let set = close_data_folder_with(&folder, &mut |text| said.push(text.to_owned()), &mut chmod);
            assert!(said.is_empty());
            assert_eq!(mode_of(&folder), 0o700);
            for each in ["state", "saved-queries", "undo", "undo/deep", "tasks"] {
                assert_eq!(mode_of(&path_of(&folder, each)), 0o700, "{each}");
            }
            for each in files.iter().filter(|file| !file.starts_with("chromium/")) {
                assert_eq!(mode_of(&path_of(&folder, each)), 0o600, "{each}");
            }
            assert_eq!(mode_of(&folder.join("chromium")), 0o755);
            assert_eq!(mode_of(&folder.join("chromium").join("Cache").join("data_0")), 0o644);
            assert_eq!(mode_of(&outside), 0o755);
            assert_eq!(set.changed, 14);
            assert_eq!(close_data_folder(&folder).changed, 0);
        }

        #[test]
        fn says_once_in_the_log_the_modes_it_cannot_set_and_stops_nothing() {
            let root = folder();
            let folder = root.path().join("data");
            fs::create_dir_all(folder.join("state")).unwrap();
            for each in ["a.json", "b.json", "c.json"] {
                file(&folder.join("state").join(each), 0o644);
            }
            let refused = [folder.join("state").join("a.json"), folder.join("state").join("b.json")];
            let mut said = Vec::new();
            let set = close_data_folder_with(&folder, &mut |text| said.push(text.to_owned()), &mut |path, mode| {
                if refused.iter().any(|each| each == path) {
                    Err(io::Error::from(io::ErrorKind::PermissionDenied))
                } else {
                    chmod(path, mode)
                }
            });
            assert_eq!(mode_of(&folder.join("state").join("c.json")), 0o600);
            assert_eq!(mode_of(&folder.join("state")), 0o700);
            assert_eq!(set.failed, 2);
            assert_eq!(said.len(), 1);
            let prefix = "The data folder could not be made readable only by you: 2 modes not set, the first of ";
            assert!(said[0].starts_with(prefix), "{}", said[0]);
            assert!(said[0].ends_with("state/a.json.") || said[0].ends_with("state/b.json."), "{}", said[0]);
        }

        #[test]
        fn does_nothing_when_the_data_folder_is_not_there_yet() {
            let root = folder();
            assert_eq!(close_data_folder(&root.path().join("data").join("missing")), ModesSet::default());
        }
    }

    fn path_of(folder: &Path, path: &str) -> std::path::PathBuf {
        crate::store::path_in(folder, path)
    }
}
