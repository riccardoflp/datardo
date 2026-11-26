//! Ported from `src/main/opened-files.ts`
//!
//! What the core lets the window have opened with the system's program (R14.10, T24): only a file a step of this
//! session wrote, and only when its type is one programs open as data; otherwise the file is shown in its folder,
//! which runs nothing. A path the window names is never opened as it is: a path no step of this session wrote is
//! refused. The steps' files are recorded by [`Services::record_written`] as the runner writes them
//! (`crate::files`).

use crate::services::Services;
use crate::stores::lock;
use std::path::{Component, Path, PathBuf};

/// A path made absolute with its `.` and `..` resolved, as Node's `path.resolve` gives it; in any case on Windows.
fn key_of(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut resolved = PathBuf::new();
    for component in full.components() {
        match component {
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

/// Whether a step of this session wrote the file with one of the writers named; the last write of a path counts.
#[must_use]
pub fn wrote_this_session(services: &Services, path: &Path, writers: &[&str]) -> bool {
    let key = key_of(path);
    let written = lock(&services.written);
    let writer = written.iter().rev().find(|(each, _)| key_of(each) == key).map(|(_, writer)| writer.as_str());
    writer.is_some_and(|writer| writers.contains(&writer))
}

/// What is done with a path the window asks to open: opened by its program, shown in its folder, or refused.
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
    if path.is_empty() || !wrote_this_session(services, Path::new(path), writers) {
        return OpenedAs::Refuse;
    }
    let extension =
        Path::new(path).extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    if opens.contains(&extension.as_str()) { OpenedAs::Open } else { OpenedAs::Show }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_key_of_a_path {
        use super::*;

        #[test]
        fn is_the_same_for_the_same_file_written_two_ways() {
            assert_eq!(key_of(Path::new("/tmp/a/../b/./c.csv")), key_of(Path::new("/tmp/b/c.csv")));
        }
    }
}
