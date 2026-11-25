//! Ported from `src/features/gridfs/text.ts`
//! The text of the interface of the GridFS area, word for word from the cards of `docs/features/gridfs.md` (R10.1).
//! Each object of the TypeScript `text` is a module here; a text with parts is a function.

use datardo_shared::text_units::group_thousands;

/// `1,234 files`, `1 file`.
#[allow(clippy::float_cmp)]
fn files(count: f64) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { "file" } else { "files" })
}

/// The bucket's page.
pub mod page {
    use super::{files, group_thousands};

    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by name, or { metadata.contentType: \"image/png\" }";
    /// **Upload…**.
    pub const UPLOAD: &str = "Upload…";
    /// Its tooltip.
    pub const UPLOAD_TOOLTIP: &str = "Upload files from disk";
    /// **Refresh**.
    pub const REFRESH: &str = "Refresh";
    /// Its tooltip.
    pub const REFRESH_TOOLTIP: &str = "Reload the files";
    /// **‹ Previous**.
    pub const PREVIOUS: &str = "‹ Previous";
    /// **Next ›**.
    pub const NEXT: &str = "Next ›";
    /// When no file matches the filter.
    pub const NO_MATCH: &str = "No file matches the filter.";
    /// An empty bucket.
    pub const EMPTY: &str = "The bucket is empty: Upload… adds files.";
    /// An empty bucket on a read-only connection.
    pub const EMPTY_READ_ONLY: &str = "The bucket is empty.";
    /// The badge of a read-only connection.
    pub const READ_ONLY: &str = "Read-only";
    /// Its tooltip.
    pub const READ_ONLY_TOOLTIP: &str = "The connection is read-only: files can't be uploaded, renamed or deleted";
    /// The plan that opens the page.
    pub const OPEN_PLAN: &str = "Open GridFS bucket";
    /// The name of the table.
    pub const TABLE: &str = "Files";

    /// The columns of the table.
    pub mod columns {
        /// **Name**.
        pub const NAME: &str = "Name";
        /// **Size**.
        pub const SIZE: &str = "Size";
        /// **Uploaded**.
        pub const UPLOADED: &str = "Uploaded";
        /// **Type**.
        pub const TYPE: &str = "Type";
        /// **Metadata**.
        pub const METADATA: &str = "Metadata";
        /// **_id**.
        pub const ID: &str = "_id";
        /// The column of the menus.
        pub const MENU: &str = "More";
    }

    /// `12 files · 3.4 MB`.
    #[must_use]
    pub fn summary(count: f64, size: &str) -> String {
        format!("{} · {size}", files(count))
    }

    /// The tooltip of a size: `1,536 bytes · chunks of 255 KB`.
    #[must_use]
    pub fn size_tooltip(bytes: f64, chunk: &str) -> String {
        format!("{} bytes · chunks of {chunk}", group_thousands(bytes))
    }

    /// `1–50 of 1,234`.
    #[must_use]
    pub fn range(first: f64, last: f64, total: f64) -> String {
        format!("{}–{} of {}", group_thousands(first), group_thousands(last), group_thousands(total))
    }

    /// The name of a row's menu button.
    #[must_use]
    pub fn more(name: &str) -> String {
        format!("More for {name}")
    }
}

/// The menu of a file.
pub mod menu {
    /// **Open**.
    pub const OPEN: &str = "Open";
    /// Its tooltip.
    pub const OPEN_TOOLTIP: &str = "Open the file with the system's application (a temporary copy)";
    /// **Download…**.
    pub const DOWNLOAD: &str = "Download…";
    /// Its tooltip.
    pub const DOWNLOAD_TOOLTIP: &str = "Save the file to disk";
    /// **Rename…**.
    pub const RENAME: &str = "Rename…";
    /// **Delete**.
    pub const DELETE: &str = "Delete";
    /// Its tooltip.
    pub const DELETE_TOOLTIP: &str = "Delete the file and its chunks";
}

/// The inspector of a file.
pub mod inspector {
    use super::group_thousands;

    /// **Edit metadata**.
    pub const EDIT_METADATA: &str = "Edit metadata";
    /// **Show document**.
    pub const SHOW_DOCUMENT: &str = "Show document";
    /// Its tooltip.
    pub const DOCUMENT_TOOLTIP: &str = "Open the files document in a document tab; saving it writes it back";
    /// **Copy _id**.
    pub const COPY_ID: &str = "Copy _id";
    /// **Copy name**.
    pub const COPY_NAME: &str = "Copy name";
    /// The heading of the files document.
    pub const FILES_DOCUMENT: &str = "Files document";
    /// With no file selected.
    pub const NOTHING: &str = "Select a file to see it here.";
    /// While the preview loads.
    pub const LOADING: &str = "Loading the preview…";
    /// A binary file.
    pub const BINARY: &str = "Binary file";

    /// A preview cut: `The first 64 KB of 3.4 MB: Open shows the whole file.`.
    #[must_use]
    pub fn cut(shown: &str, size: &str) -> String {
        format!("The first {shown} of {size}: Open shows the whole file.")
    }

    /// `Binary file: the first 512 bytes`.
    #[must_use]
    pub fn binary_cut(bytes: f64) -> String {
        format!("Binary file: the first {} bytes", group_thousands(bytes))
    }

    /// An image too large to preview.
    #[must_use]
    pub fn too_large(most: &str) -> String {
        format!("The image is larger than {most}: Open shows it.")
    }
}

/// When the file no longer exists.
pub const GONE: &str = "The file no longer exists.";

/// The refusal on a read-only connection.
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only: files can't be changed.")
}

/// The page's note on a read-only connection.
#[must_use]
pub fn read_only_bucket(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}

/// `Filter: <the parser's message>`.
#[must_use]
pub fn filter_error(message: &str) -> String {
    format!("Filter: {message}")
}

/// gridfs.upload.
pub mod upload {
    use super::{files, group_thousands};

    /// **Upload**.
    pub const BUTTON: &str = "Upload";
    /// The heading of the names that exist.
    pub const EXISTING: &str = "Names that exist";
    /// **Add a new revision**.
    pub const REVISION: &str = "Add a new revision";
    /// Its note.
    pub const REVISION_NOTE: &str = "GridFS keeps both; reading by name gives the newest";
    /// **Replace**.
    pub const REPLACE: &str = "Replace";
    /// Its note.
    pub const REPLACE_NOTE: &str = "delete the files with the same name once the new one is uploaded";
    /// **Skip**.
    pub const SKIP: &str = "Skip";
    /// Its note.
    pub const SKIP_NOTE: &str = "upload only the new names";
    /// The detail of the confirmation of a replace.
    pub const REPLACE_DETAIL: &str = "The files with these names are deleted, with all their revisions, once the new ones are uploaded. This can't be undone.";
    /// Why it cannot be undone.
    pub const UNDO: &str = "It cannot be undone from the undo history: GridFS files are not recorded. A file uploaded by mistake is deleted with Delete; a file replaced is gone.";
    /// **Open**.
    pub const OPEN: &str = "Open";
    /// **Upload nothing**.
    pub const NOTHING: &str = "Upload nothing";

    /// The title of the dialog.
    #[must_use]
    pub fn dialog(place: &str) -> String {
        format!("Upload files to {place}")
    }

    /// `a.png, b.png, c.png and 2 more already in shop.fs`.
    #[must_use]
    pub fn existing_title(names: &[String], place: &str) -> String {
        let first = names.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
        #[allow(clippy::cast_precision_loss)]
        let more = if names.len() > 3 {
            format!(" and {} more", group_thousands((names.len() - 3) as f64))
        } else {
            String::new()
        };
        format!("{first}{more} already in {place}")
    }

    /// The title of the plan.
    #[must_use]
    pub fn plan(place: &str) -> String {
        format!("Upload files to {place}")
    }

    /// The question before a replace.
    #[must_use]
    pub fn replace_question(count: f64, place: &str) -> String {
        format!("Replace {} in {place}?", files(count))
    }

    /// The title of the progress.
    #[must_use]
    pub fn progress_title(place: &str) -> String {
        format!("Uploading to {place}")
    }

    /// Where an upload is, for [`progress`].
    #[derive(Clone, Debug)]
    pub struct ProgressAt<'a> {
        /// The file's name.
        pub name: &'a str,
        /// Its index, from 1.
        pub index: f64,
        /// How many files.
        pub count: f64,
        /// The bytes sent, in words.
        pub done: &'a str,
        /// The bytes to send, in words.
        pub total: &'a str,
    }

    /// `a.png (1 of 3) · 1.0 MB of 4.0 MB`.
    #[must_use]
    pub fn progress(at: &ProgressAt<'_>) -> String {
        format!(
            "{} ({} of {}) · {} of {}",
            at.name,
            group_thousands(at.index),
            group_thousands(at.count),
            at.done,
            at.total
        )
    }

    /// `Uploaded 3 files (4.0 MB) to shop.fs, skipped 1 that already existed, cancelled.`.
    #[must_use]
    pub fn uploaded(count: f64, size: &str, place: &str, skipped: f64, cancelled: bool) -> String {
        let skipped_text = if skipped > 0.0 {
            format!(", skipped {} that already existed", group_thousands(skipped))
        } else {
            String::new()
        };
        let cancelled_text = if cancelled { ", cancelled" } else { "" };
        format!("Uploaded {} ({size}) to {place}{skipped_text}{cancelled_text}.", files(count))
    }

    /// `×16`.
    #[must_use]
    pub fn chunks(count: f64) -> String {
        format!("×{}", group_thousands(count))
    }

    /// The step that checks the files on the disk.
    #[must_use]
    pub fn check_step(names: &[String]) -> String {
        format!("check the files on the disk: {}", names.join(", "))
    }

    /// A file that changed since it was chosen.
    #[must_use]
    pub fn changed(path: &str) -> String {
        format!("{path} changed since it was chosen: nothing was uploaded.")
    }
}

/// gridfs.create-bucket.
pub mod create_bucket {
    /// **Bucket name**.
    pub const NAME: &str = "Bucket name";
    /// **Choose files…**.
    pub const BUTTON: &str = "Choose files…";
    /// A name that cannot be.
    pub const BAD_NAME: &str = "Enter a name without spaces or $";

    /// The title of the dialog.
    #[must_use]
    pub fn title(place: &str) -> String {
        format!("Upload files to GridFS in {place}")
    }

    /// The note under the name.
    #[must_use]
    pub fn note(bucket: &str) -> String {
        format!("Bucket name: its files go in {bucket}.files and {bucket}.chunks")
    }
}

/// gridfs.download.
pub mod download {
    /// When the user cancelled.
    pub const CANCELLED: &str = "Download cancelled.";
    /// Why it cannot be undone.
    pub const UNDO: &str =
        "It cannot be undone from the undo history: it writes a file on the disk, which the user deletes.";

    /// The title of the dialog.
    #[must_use]
    pub fn dialog(name: &str) -> String {
        format!("Download {name}")
    }

    /// The title of the plan.
    #[must_use]
    pub fn plan(name: &str) -> String {
        format!("Download {name}")
    }

    /// The title of the progress.
    #[must_use]
    pub fn progress(name: &str) -> String {
        format!("Downloading {name}")
    }

    /// `1.0 MB of 4.0 MB`.
    #[must_use]
    pub fn progress_bytes(done: &str, total: &str) -> String {
        format!("{done} of {total}")
    }

    /// The notification once done.
    #[must_use]
    pub fn done(name: &str, size: &str, path: &str) -> String {
        format!("Downloaded {name} ({size}) to {path}.")
    }
}

/// gridfs.open.
pub mod open {
    /// The step.
    pub const STEP: &str = "open the copy with the system's application";
    /// A type Datardo does not open.
    pub const TYPE: &str = "Datardo doesn't open files of this type: download it instead.";
    /// Why it cannot be undone.
    pub const UNDO: &str =
        "It cannot be undone from the undo history: it writes a temporary copy, deleted when Datardo quits.";

    /// The title of the plan.
    #[must_use]
    pub fn plan(name: &str) -> String {
        format!("Open {name}")
    }

    /// The title of the progress.
    #[must_use]
    pub fn progress(name: &str) -> String {
        format!("Opening {name}")
    }
}

/// gridfs.rename.
pub mod rename {
    /// **Name**.
    pub const NAME: &str = "Name";
    /// **Rename**.
    pub const BUTTON: &str = "Rename";
    /// An empty name.
    pub const EMPTY: &str = "Enter a name";
    /// Why it cannot be undone.
    pub const UNDO: &str =
        "It cannot be undone from the undo history: GridFS files are not recorded. Renaming it back reverses it.";

    /// The title of the dialog.
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Rename {name}")
    }

    /// The title of the plan.
    #[must_use]
    pub fn plan(from: &str, to: &str) -> String {
        format!("Rename {from} to {to}")
    }

    /// The notification once done.
    #[must_use]
    pub fn renamed(from: &str, to: &str) -> String {
        format!("Renamed {from} to {to}.")
    }
}

/// gridfs.edit-metadata.
pub mod edit_metadata {
    /// The title of the plan.
    pub const PLAN: &str = "Open the files document";
}

/// gridfs.delete-file.
pub mod delete_file {
    /// The detail of the confirmation.
    pub const DETAIL: &str = "Its chunks are deleted too. This can't be undone.";
    /// **Delete**.
    pub const BUTTON: &str = "Delete";
    /// Why it cannot be undone.
    pub const UNDO: &str =
        "It cannot be undone from the undo history: GridFS files are not recorded. Download the file first to keep it.";

    /// The question.
    #[must_use]
    pub fn question(name: &str, size: &str, place: &str) -> String {
        format!("Delete {name} ({size}) from {place}?")
    }

    /// The title of the plan.
    #[must_use]
    pub fn plan(name: &str) -> String {
        format!("Delete {name}")
    }

    /// The notification once done.
    #[must_use]
    pub fn deleted(name: &str) -> String {
        format!("Deleted {name}.")
    }
}

/// gridfs.drop-bucket.
pub mod drop_bucket {
    use super::files;

    /// **Delete**.
    pub const BUTTON: &str = "Delete";
    /// Why it cannot be undone.
    pub const UNDO: &str = "It cannot be undone from the undo history: GridFS files are not recorded, and a dropped collection is not a write to documents. A backup of the database is the way to keep the files.";

    /// The question.
    #[must_use]
    #[allow(clippy::float_cmp)]
    pub fn question(place: &str, count: f64) -> String {
        let counted = if count == 1.0 { "1 file".to_owned() } else { files(count) };
        format!("Delete the GridFS bucket {place} and its {counted}?")
    }

    /// The detail of the confirmation.
    #[must_use]
    pub fn detail(bucket: &str) -> String {
        format!("Drops {bucket}.files and {bucket}.chunks. This can't be undone.")
    }

    /// The title of the plan.
    #[must_use]
    pub fn plan(place: &str) -> String {
        format!("Delete the GridFS bucket {place}")
    }

    /// The notification once done.
    #[must_use]
    pub fn dropped(place: &str) -> String {
        format!("Deleted the GridFS bucket {place}.")
    }
}

/// The names of the commands of the palette.
pub mod commands {
    /// gridfs.show.
    pub const SHOW: &str = "Open GridFS bucket";
    /// gridfs.upload.
    pub const UPLOAD: &str = "Upload files to GridFS bucket…";
    /// gridfs.create-bucket.
    pub const CREATE_BUCKET: &str = "Upload files to GridFS…";
    /// gridfs.download.
    pub const DOWNLOAD: &str = "Download file…";
    /// gridfs.open.
    pub const OPEN: &str = "Open file";
    /// gridfs.rename.
    pub const RENAME: &str = "Rename file…";
    /// gridfs.edit-metadata.
    pub const EDIT_METADATA: &str = "Edit metadata";
    /// gridfs.delete-file.
    pub const DELETE: &str = "Delete file";
    /// gridfs.drop-bucket.
    pub const DROP_BUCKET: &str = "Delete GridFS bucket…";
}
