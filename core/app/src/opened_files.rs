//! Ported from `src/main/opened-files.ts`
//!
//! What the core lets the window have opened with the system's program (R14.10, T24): only a file a step of this
//! session wrote, and only when its type is one programs open as data; otherwise the file is shown in its folder,
//! which runs nothing. A path the window names is never opened as it is: a path no step of this session wrote is
//! refused. The steps' files are recorded in [`Services::written`] as the runner writes them (`files.rs`).

use crate::services::Services;
use crate::stores::lock;
use std::path::{Component, Path, PathBuf};

/// A path as Node's `resolve` makes it: absolute, without `.` and `..`; in lower case on Windows, whose paths ignore
/// it.
fn key_of(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut resolved = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }
    let text = resolved.to_string_lossy().into_owned();
    if cfg!(windows) { text.to_lowercase() } else { text }
}

/// Whether a step of this session wrote the file with one of the writers named.
#[must_use]
pub fn wrote_this_session(services: &Services, path: &str, writers: &[&str]) -> bool {
    let key = key_of(Path::new(path));
    // The last write of a path is its writer, as the TypeScript map kept it.
    lock(&services.written)
        .iter()
        .rev()
        .find(|(written, _)| key_of(written) == key)
        .is_some_and(|(_, writer)| writers.contains(&writer.as_str()))
}

/// What is done with a path the window asks to open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenedAs {
    /// Opened by its program.
    Open,
    /// Shown in its folder.
    Show,
    /// Refused.
    Refuse,
}

/// What is done with a path the window asks to open: refused when no step of this session wrote it with one of the
/// `writers`; opened when its extension, in any case, is one of `opens` (without the dot); otherwise shown in its
/// folder.
#[must_use]
pub fn opened_as(services: &Services, path: &str, writers: &[&str], opens: &[&str]) -> OpenedAs {
    if path.is_empty() || !wrote_this_session(services, path, writers) {
        return OpenedAs::Refuse;
    }
    let extension = extension_of(path).to_lowercase();
    if opens.contains(&extension.as_str()) { OpenedAs::Open } else { OpenedAs::Show }
}

/// The extension of the last part of a path, without the dot, as Node's `extname` takes it: none for a name that
/// starts with its only dot (`.bashrc`).
fn extension_of(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => &name[dot + 1..],
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod opened_files {
        use super::*;

        #[test]
        fn takes_the_extension_as_node_s_extname_does() {
            assert_eq!(extension_of("/tmp/orders.JSON"), "JSON");
            assert_eq!(extension_of("/tmp/.bashrc"), "");
            assert_eq!(extension_of("C:\\exports\\orders.csv"), "csv");
            assert_eq!(extension_of("/tmp/archive.tar.gz"), "gz");
            assert_eq!(extension_of("/tmp/folder.d/name"), "");
        }

        #[test]
        fn resolves_a_path_before_comparing_it() {
            assert_eq!(key_of(Path::new("/tmp/a/../b/./c.json")), key_of(Path::new("/tmp/b/c.json")));
        }
    }
}
