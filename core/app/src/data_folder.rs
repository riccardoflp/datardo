//! The data folder Datardo opens, and the lock that makes it one Datardo per data folder (`window.single-instance`,
//! data.md). Ported from `src/main/index.ts` and `scripts/dev.mjs`, which chose it, and from Electron's
//! `requestSingleInstanceLock`, which locked it.
//!
//! The folder is `DATARDO_DATA` when it is set; else `./.data` of the sources when Datardo runs from them (a debug
//! build), so that it never touches an installed one; else the system's folder of application data with the name
//! Electron gave it (`~/.config/Datardo`, `~/Library/Application Support/Datardo`, `%APPDATA%\Datardo`), so that the
//! Rust application opens the Electron application's folder (D77).
//!
//! The lock is a file of the folder, `datardo.lock`, held by the system for as long as Datardo runs: a second Datardo
//! on the same folder finds it taken, wakes the first one (`crate::wake`) and quits.

use datardo_storage::electron::ELECTRON_APP_NAME;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// The variable of the environment that names the data folder (`npm run dev`, the tests).
pub const DATA_VARIABLE: &str = "DATARDO_DATA";

/// The file of the data folder that Datardo holds locked while it runs.
pub const LOCK_FILE: &str = "datardo.lock";

/// What the choice of the data folder reads: the environment, the system, and the sources when Datardo runs from them.
pub struct Environment<'a> {
    /// A variable of the environment.
    pub variable: &'a dyn Fn(&str) -> Option<OsString>,
    /// The system, as `std::env::consts::OS` names it.
    pub os: &'a str,
    /// The root of the sources, when Datardo runs from them.
    pub sources: Option<&'a Path>,
    /// The folder relative paths are taken from.
    pub current: Option<&'a Path>,
}

fn non_empty(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The system's folder of application data, as Electron's `appData` is: `%APPDATA%` on Windows, `~/Library/Application
/// Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` elsewhere.
fn app_data(environment: &Environment<'_>) -> Option<PathBuf> {
    let variable = environment.variable;
    match environment.os {
        "windows" => non_empty(variable("APPDATA")),
        "macos" => non_empty(variable("HOME")).map(|home| home.join("Library").join("Application Support")),
        _ => non_empty(variable("XDG_CONFIG_HOME"))
            .filter(|folder| folder.is_absolute())
            .or_else(|| non_empty(variable("HOME")).map(|home| home.join(".config"))),
    }
}

/// The data folder in this environment; none when the system names no folder of application data.
#[must_use]
pub fn data_folder(environment: &Environment<'_>) -> Option<PathBuf> {
    // The variable is a path as the user typed it: relative to the folder Datardo was started in.
    let given = non_empty((environment.variable)(DATA_VARIABLE)).map(|given| match environment.current {
        Some(current) if given.is_relative() => current.join(given),
        _ => given,
    });
    given
        .or_else(|| environment.sources.map(|root| root.join(".data")))
        .or_else(|| app_data(environment).map(|folder| folder.join(ELECTRON_APP_NAME)))
}

/// The root of the sources when this Datardo was built from them for development (a debug build); none in a release.
#[must_use]
pub fn sources_root() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).map(Path::to_path_buf)
    } else {
        None
    }
}

/// The data folder of this Datardo, from its own environment.
#[must_use]
pub fn chosen_data_folder() -> Option<PathBuf> {
    let sources = sources_root();
    let current = std::env::current_dir().ok();
    data_folder(&Environment {
        variable: &|name| std::env::var_os(name),
        os: std::env::consts::OS,
        sources: sources.as_deref(),
        current: current.as_deref(),
    })
}

/// The lock of a data folder, held until it is dropped: when Datardo ends.
#[derive(Debug)]
pub struct DataFolderLock {
    _file: File,
}

/// What locking a data folder found.
#[derive(Debug)]
pub enum Locked {
    /// This Datardo holds the folder.
    Held(DataFolderLock),
    /// Another Datardo holds it.
    Taken,
}

/// Locks the data folder, making it when it is missing.
///
/// # Errors
/// The system's, when the folder or its lock file cannot be made or opened.
pub fn lock_data_folder(folder: &Path) -> io::Result<Locked> {
    fs::create_dir_all(folder)?;
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(folder.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(Locked::Held(DataFolderLock { _file: file })),
        Err(TryLockError::WouldBlock) => Ok(Locked::Taken),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use std::collections::HashMap;

    fn chosen(os: &str, variables: &[(&str, &str)], sources: Option<&Path>) -> Option<PathBuf> {
        let variables: HashMap<String, OsString> =
            variables.iter().map(|(name, value)| ((*name).to_owned(), OsString::from(value))).collect();
        data_folder(&Environment {
            variable: &|name| variables.get(name).cloned(),
            os,
            sources,
            current: Some(Path::new("/work")),
        })
    }

    mod the_data_folder {
        use super::*;

        #[test]
        fn is_the_folder_datardo_data_names_first() {
            let sources = Path::new("/src/datardo");
            assert_eq!(
                chosen("linux", &[("DATARDO_DATA", "/tmp/d"), ("HOME", "/home/ada")], Some(sources)),
                Some(PathBuf::from("/tmp/d"))
            );
            assert_eq!(chosen("linux", &[("DATARDO_DATA", "rel")], None), Some(PathBuf::from("/work/rel")));
        }

        #[test]
        fn is_the_data_folder_of_the_sources_when_datardo_runs_from_them() {
            let sources = Path::new("/src/datardo");
            assert_eq!(
                chosen("linux", &[("DATARDO_DATA", ""), ("HOME", "/home/ada")], Some(sources)),
                Some(PathBuf::from("/src/datardo/.data"))
            );
        }

        #[test]
        fn is_the_electron_applications_folder_otherwise() {
            assert_eq!(
                chosen("linux", &[("HOME", "/home/ada")], None),
                Some(PathBuf::from("/home/ada/.config/Datardo"))
            );
            assert_eq!(
                chosen("linux", &[("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "/cfg")], None),
                Some(PathBuf::from("/cfg/Datardo"))
            );
            assert_eq!(
                chosen("linux", &[("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "relative")], None),
                Some(PathBuf::from("/home/ada/.config/Datardo"))
            );
            assert_eq!(
                chosen("macos", &[("HOME", "/Users/ada")], None),
                Some(PathBuf::from("/Users/ada/Library/Application Support/Datardo"))
            );
            assert_eq!(
                chosen("windows", &[("APPDATA", "C:\\Users\\ada\\AppData\\Roaming")], None),
                Some(PathBuf::from("C:\\Users\\ada\\AppData\\Roaming").join("Datardo"))
            );
            assert_eq!(chosen("linux", &[], None), None);
        }
    }

    mod the_lock {
        use super::*;

        #[test]
        fn is_held_by_one_datardo_per_data_folder_until_it_ends() {
            let folder = tempfile::tempdir().unwrap();
            let first = lock_data_folder(folder.path()).unwrap();
            assert!(matches!(first, Locked::Held(_)));
            assert!(matches!(lock_data_folder(folder.path()).unwrap(), Locked::Taken));
            let other = tempfile::tempdir().unwrap();
            assert!(matches!(lock_data_folder(other.path()).unwrap(), Locked::Held(_)));
            drop(first);
            assert!(matches!(lock_data_folder(folder.path()).unwrap(), Locked::Held(_)));
        }

        #[test]
        fn makes_the_data_folder_when_it_is_missing() {
            let folder = tempfile::tempdir().unwrap();
            let inside = folder.path().join("new").join("data");
            assert!(matches!(lock_data_folder(&inside).unwrap(), Locked::Held(_)));
            assert!(inside.join(LOCK_FILE).is_file());
        }
    }
}
