//! Ported from `src/features/backup/text.ts`
//! The text of the interface of the backup area, word for word as the cards write it (R10.1).

use datardo_shared::text_units::group_thousands;
use datardo_shared::js::{js_number_text, math_round, to_fixed};

use serde::{Deserialize, Serialize};

/// `1 collection`, `3 collections`, with the thousands grouped; the word for many is the word for one and `s` when
/// `plural` is `None`.
#[must_use]
pub fn counted(count: f64, singular: &str, plural: Option<&str>) -> String {
    if count == 1.0 {
        return format!("{} {singular}", group_thousands(count));
    }
    match plural {
        Some(plural) => format!("{} {plural}", group_thousands(count)),
        None => format!("{} {singular}s", group_thousands(count)),
    }
}

/// A size in bytes as the result says it: `512 B`, `1.5 KB`, `12 MB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    let number = if size < 10.0 && unit > 0 { to_fixed(size, 1) } else { js_number_text(math_round(size)) };
    format!("{number} {}", UNITS.get(unit).copied().unwrap_or("B"))
}

/// What a finished backup counted, for its message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BackupTotals {
    /// The collections.
    pub collections: f64,
    /// The documents.
    pub documents: f64,
    /// The size of the documents before compression.
    pub bytes: f64,
}

/// What a restore did, for its message (`backup.restore`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreTotals {
    /// The documents inserted.
    pub inserted: f64,
    /// The documents skipped because their `_id` existed.
    pub skipped: f64,
    /// The documents that failed.
    pub failed: f64,
    /// The first error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_error: Option<String>,
    /// The indexes created.
    pub indexes: f64,
    /// The collections.
    pub collections: f64,
    /// The errors of the indexes.
    pub index_errors: Vec<String>,
    /// What was not restored.
    pub not_restored: Vec<String>,
    /// How many operations of the undo history were recorded.
    pub recorded: f64,
}

/// The texts of `archiveText`.
pub mod archive_text {
    /// `${file} is not a mongodump archive (mongodump --archive, with or without --gzip).`
    #[must_use]
    pub fn not_an_archive(file: &str) -> String {
        format!("{file} is not a mongodump archive (mongodump --archive, with or without --gzip).")
    }

    /// `${file} is not a mongodump archive (invalid document at byte ${byte}).`, or `a BSON file` for a `.bson` file.
    #[must_use]
    pub fn invalid_document(file: &str, archive: bool, byte: &str) -> String {
        let what = if archive { "a mongodump archive" } else { "a BSON file" };
        format!("{file} is not {what} (invalid document at byte {byte}).")
    }

    /// `${file} is truncated: it ends in its list of collections.`
    #[must_use]
    pub fn ends_in_list(file: &str) -> String {
        format!("{file} is truncated: it ends in its list of collections.")
    }

    /// `${file} is truncated: ${namespace} is incomplete.`
    #[must_use]
    pub fn incomplete(file: &str, namespace: &str) -> String {
        format!("{file} is truncated: {namespace} is incomplete.")
    }

    /// `${file} is truncated: its last document is incomplete.`
    #[must_use]
    pub fn last_document_incomplete(file: &str) -> String {
        format!("{file} is truncated: its last document is incomplete.")
    }

    /// `${file} is damaged: the checksum of ${namespace} doesn't match its documents.`
    #[must_use]
    pub fn damaged(file: &str, namespace: &str) -> String {
        format!("{file} is damaged: the checksum of {namespace} doesn't match its documents.")
    }

    /// `${file} is damaged: the metadata of ${namespace} can't be read.`
    #[must_use]
    pub fn invalid_metadata(file: &str, namespace: &str) -> String {
        format!("{file} is damaged: the metadata of {namespace} can't be read.")
    }
}

/// The texts of `createText`.
pub mod create_text {
    use crate::backup::text::{BackupTotals, counted, size_text};

    /// *Back up…*
    pub const COMMAND: &str = "Back up…";

    /// `Back up ${what}: ${step}`
    #[must_use]
    pub fn title(what: &str, step: &str) -> String {
        format!("Back up {what}: {step}")
    }

    /// *databases*
    pub const DATABASES_STEP: &str = "databases";

    /// *collections*
    pub const COLLECTIONS_STEP: &str = "collections";

    /// *format*
    pub const FORMAT_STEP: &str = "format";

    /// *archive*
    pub const ARCHIVE_STEP: &str = "archive";

    /// *folder*
    pub const FOLDER_STEP: &str = "folder";

    /// *view*
    pub const VIEW: &str = "view";

    /// *time series*
    pub const TIMESERIES: &str = "time series";

    /// The texts of `formats`.
    pub mod formats {
        /// The texts of `archive`.
        pub mod archive {
            /// *Archive (.agz)*
            pub const LABEL: &str = "Archive (.agz)";

            /// *a single gzipped file; restore with mongorestore --gzip --archive*
            pub const DESCRIPTION: &str = "a single gzipped file; restore with mongorestore --gzip --archive";
        }

        /// The texts of `gzip`.
        pub mod gzip {
            /// *Folder, compressed (gzip)*
            pub const LABEL: &str = "Folder, compressed (gzip)";

            /// *.bson.gz files; restore with mongorestore --gzip --dir*
            pub const DESCRIPTION: &str = ".bson.gz files; restore with mongorestore --gzip --dir";
        }

        /// The texts of `plain`.
        pub mod plain {
            /// *Folder, uncompressed*
            pub const LABEL: &str = "Folder, uncompressed";

            /// *.bson files*
            pub const DESCRIPTION: &str = ".bson files";
        }
    }

    /// *mongodump archive (gzip)*
    pub const ARCHIVE_FILTER: &str = "mongodump archive (gzip)";

    /// *Back up*
    pub const BACK_UP: &str = "Back up";

    /// *Back up here*
    pub const BACK_UP_HERE: &str = "Back up here";

    /// *Choose*
    pub const CHOOSE: &str = "Choose";

    /// `${connection} has no databases to back up.`
    #[must_use]
    pub fn no_databases(connection: &str) -> String {
        format!("{connection} has no databases to back up.")
    }

    /// `Could not connect to ${connection}: ${error}`
    #[must_use]
    pub fn not_connected(connection: &str, error: &str) -> String {
        format!("Could not connect to {connection}: {error}")
    }

    /// *not connected*
    pub const NOT_CONNECTED_ERROR: &str = "not connected";

    /// *Nothing to back up: time series collections aren't supported (use mongodump).*
    pub const ONLY_TIME_SERIES: &str = "Nothing to back up: time series collections aren't supported (use mongodump).";

    /// `Nothing to back up in ${what}.`
    #[must_use]
    pub fn empty(what: &str) -> String {
        format!("Nothing to back up in {what}.")
    }

    /// `Back up ${what}`
    #[must_use]
    pub fn plan_title(what: &str) -> String {
        format!("Back up {what}")
    }

    /// *A backup writes files, not a deployment: there is nothing to undo.*
    pub const CANNOT_UNDO: &str = "A backup writes files, not a deployment: there is nothing to undo.";

    /// `Backing up ${what}`
    #[must_use]
    pub fn progress_title(what: &str) -> String {
        format!("Backing up {what}")
    }

    /// `${namespace}: ${counted(documents, 'document')}`
    #[must_use]
    pub fn progress(namespace: &str, documents: f64) -> String {
        format!("{namespace}: {}", counted(documents, "document", None))
    }

    /// `Backed up ${what} (${collections}, ${documents}, ${size}) to ${path} in ${seconds} s.`
    #[must_use]
    pub fn done(what: &str, totals: &BackupTotals, path: &str, seconds: &str) -> String {
        format!(
            "Backed up {what} ({}, {}, {}) to {path} in {seconds} s.",
            counted(totals.collections, "collection", None),
            counted(totals.documents, "document", None),
            size_text(totals.bytes)
        )
    }

    /// ` Time series collections aren't supported and were left out (use mongodump): ${namespaces.join(', ')}.`
    #[must_use]
    pub fn left_out(namespaces: &[String]) -> String {
        format!(
            " Time series collections aren't supported and were left out (use mongodump): {}.",
            namespaces.join(", ")
        )
    }

    /// *Copy mongorestore command*
    pub const COPY_COMMAND: &str = "Copy mongorestore command";

    /// *Reveal file*
    pub const REVEAL_FILE: &str = "Reveal file";

    /// *Reveal folder*
    pub const REVEAL_FOLDER: &str = "Reveal folder";

    /// `Backup failed: ${error}`
    #[must_use]
    pub fn failed_before(error: &str) -> String {
        format!("Backup failed: {error}")
    }

    /// `Backup of ${what} failed: ${error}`
    #[must_use]
    pub fn failed(what: &str, error: &str) -> String {
        format!("Backup of {what} failed: {error}")
    }

    /// `Backup of ${what} cancelled: the incomplete backup was deleted.`
    #[must_use]
    pub fn cancelled(what: &str) -> String {
        format!("Backup of {what} cancelled: the incomplete backup was deleted.")
    }
}

/// The texts of `restoreText`.
pub mod restore_text {
    use crate::backup::text::{RestoreTotals, counted};
    use datardo_shared::text_units::group_thousands;

    /// *Restore from backup…*
    pub const COMMAND: &str = "Restore from backup…";

    /// `Restore into ${where}: ${step}`
    #[must_use]
    pub fn title(where_: &str, step: &str) -> String {
        format!("Restore into {where_}: {step}")
    }

    /// `Restore into ${where}`
    #[must_use]
    pub fn plan_title(where_: &str) -> String {
        format!("Restore into {where_}")
    }

    /// *backup*
    pub const BACKUP_STEP: &str = "backup";

    /// The texts of `kinds`.
    pub mod kinds {
        /// The texts of `archive`.
        pub mod archive {
            /// *Archive*
            pub const LABEL: &str = "Archive";

            /// *a single .agz or .archive file (mongodump --archive)*
            pub const DESCRIPTION: &str = "a single .agz or .archive file (mongodump --archive)";
        }

        /// The texts of `folder`.
        pub mod folder {
            /// *Folder*
            pub const LABEL: &str = "Folder";

            /// *a folder backup (mongodump --out), or the folder of one database*
            pub const DESCRIPTION: &str = "a folder backup (mongodump --out), or the folder of one database";
        }
    }

    /// *archive*
    pub const ARCHIVE_STEP: &str = "archive";

    /// *backup folder*
    pub const FOLDER_STEP: &str = "backup folder";

    /// *mongodump archive*
    pub const ARCHIVE_FILTER: &str = "mongodump archive";

    /// *All files*
    pub const ALL_FILES: &str = "All files";

    /// *Restore*
    pub const RESTORE: &str = "Restore";

    /// *Choose*
    pub const CHOOSE: &str = "Choose";

    /// *databases*
    pub const DATABASES_STEP: &str = "databases";

    /// *database of the backup*
    pub const DATABASE_OF_BACKUP_STEP: &str = "database of the backup";

    /// *database*
    pub const DATABASE_STEP: &str = "database";

    /// `Database on ${connection} to restore ${database} into`
    #[must_use]
    pub fn database_prompt(connection: &str, database: &str) -> String {
        format!("Database on {connection} to restore {database} into")
    }

    /// *Enter a database name*
    pub const DATABASE_NEEDED: &str = "Enter a database name";

    /// ` (its own name isn't proposed: ${why})`
    #[must_use]
    pub fn own_name_not_proposed(why: &str) -> String {
        format!(" (its own name isn't proposed: {why})")
    }

    /// *a system database*
    pub const SYSTEM_DATABASE: &str = "a system database";

    /// *not a valid database name*
    pub const INVALID_DATABASE: &str = "not a valid database name";

    /// `Not offered: ${list.join(', ')}`
    #[must_use]
    pub fn not_offered(list: &[String]) -> String {
        format!("Not offered: {}", list.join(", "))
    }

    /// `Nothing of ${file} is restored under the names it gives: ${list.join(', ')}. ` + 'To restore one of them, use Restore from backup… on the database to restore it into.'
    #[must_use]
    pub fn nothing_under_its_names(file: &str, list: &[String]) -> String {
        format!(
            "Nothing of {file} is restored under the names it gives: {}. To restore one of them, use Restore from backup… on the database to restore it into.",
            list.join(", ")
        )
    }

    /// `The backup has a view in place of ${namespaces.length === 1 ? 'this collection, which is dropped with its' : 'these collections, which are dropped with their'} documents: ${namespaces.join(', ')}.`
    #[must_use]
    pub fn views_replace(namespaces: &[String]) -> String {
        format!(
            "The backup has a view in place of {} documents: {}.",
            if namespaces.len() as f64 == 1.0 {
                "this collection, which is dropped with its"
            } else {
                "these collections, which are dropped with their"
            },
            namespaces.join(", ")
        )
    }

    /// `Index not created — ${index}: a TTL index (expireAfterSeconds) would make the server delete documents that were already in the collection; create it from the Indexes section if it's wanted`
    #[must_use]
    pub fn ttl_kept_off(index: &str) -> String {
        format!(
            "Index not created — {index}: a TTL index (expireAfterSeconds) would make the server delete documents that were already in the collection; create it from the Indexes section if it's wanted"
        )
    }

    /// `collections of ${database}`
    #[must_use]
    pub fn collections_step(database: &str) -> String {
        format!("collections of {database}")
    }

    /// *view or metadata only*
    pub const METADATA_ONLY: &str = "view or metadata only";

    /// *BSON file or archive*
    pub const BSON_STEP: &str = "BSON file or archive";

    /// *BSON or archive (mongodump)*
    pub const BSON_FILTER: &str = "BSON or archive (mongodump)";

    /// *collection of the archive*
    pub const COLLECTION_OF_ARCHIVE_STEP: &str = "collection of the archive";

    /// *existing collections*
    pub const EXISTING_STEP: &str = "existing collections";

    /// The texts of `modes`.
    pub mod modes {
        /// The texts of `add`.
        pub mod add {
            /// *Add documents*
            pub const LABEL: &str = "Add documents";

            /// *documents whose _id already exists are kept and skipped*
            pub const DESCRIPTION: &str = "documents whose _id already exists are kept and skipped";
        }

        /// The texts of `drop`.
        pub mod drop {
            /// *Drop and restore*
            pub const LABEL: &str = "Drop and restore";

            /// *each collection is dropped first, like mongorestore --drop*
            pub const DESCRIPTION: &str = "each collection is dropped first, like mongorestore --drop";
        }
    }

    /// `Restore ${counted(count, 'collection')} into ${connection} › ${databases}?`
    #[must_use]
    pub fn confirm(count: f64, connection: &str, databases: &str) -> String {
        format!("Restore {} into {connection} › {databases}?", counted(count, "collection", None))
    }

    /// `From ${path}.`
    #[must_use]
    pub fn from(path: &str) -> String {
        format!("From {path}.")
    }

    /// *Existing collections with the same names are dropped first, with their documents and indexes: this can't be undone.*
    pub const DROPPED: &str = "Existing collections with the same names are dropped first, with their documents and indexes: this can't be undone.";

    /// *Documents are added; those whose _id already exists are skipped.*
    pub const ADDED: &str = "Documents are added; those whose _id already exists are skipped.";

    /// *It can be undone from the Undo history, for collections of up to 10,000 documents.*
    pub const UNDOABLE: &str = "It can be undone from the Undo history, for collections of up to 10,000 documents.";

    /// *Existing collections are dropped first: this can't be undone.*
    pub const CANNOT_UNDO: &str = "Existing collections are dropped first: this can't be undone.";

    /// `Restore ${file}`
    #[must_use]
    pub fn undo_title_folder(file: &str) -> String {
        format!("Restore {file}")
    }

    /// `Restore ${collection} from ${archive}`
    #[must_use]
    pub fn undo_title_archive(collection: &str, archive: &str) -> String {
        format!("Restore {collection} from {archive}")
    }

    /// `The connection ${connection} is read-only: nothing can be restored into it.`
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: nothing can be restored into it.")
    }

    /// `Can't read ${file}: ${error}`
    #[must_use]
    pub fn unreadable(file: &str, error: &str) -> String {
        format!("Can't read {file}: {error}")
    }

    /// `${file} has no collections to restore.`
    #[must_use]
    pub fn empty(file: &str) -> String {
        format!("{file} has no collections to restore.")
    }

    /// `No backup found in ${folder}: expected <collection>.bson and <collection>.metadata.json files (mongodump), ` + 'or a folder of them per database.'
    #[must_use]
    pub fn no_backup(folder: &str) -> String {
        format!(
            "No backup found in {folder}: expected <collection>.bson and <collection>.metadata.json files (mongodump), or a folder of them per database."
        )
    }

    /// *a time series collection (use mongorestore)*
    pub const TIME_SERIES: &str = "a time series collection (use mongorestore)";

    /// *a view that already exists*
    pub const VIEW_EXISTS: &str = "a view that already exists";

    /// `Restoring into ${where}`
    #[must_use]
    pub fn progress_title(where_: &str) -> String {
        format!("Restoring into {where_}")
    }

    /// `${documents} and ${indexes} in ${collections}`: what a restore did.
    #[must_use]
    pub fn summary(totals: &RestoreTotals) -> String {
        format!(
            "{} and {} in {}",
            counted(totals.inserted, "document", None),
            counted(totals.indexes, "index", Some("indexes")),
            counted(totals.collections, "collection", None)
        )
    }

    /// `Restored ${summary} into ${connection} › ${databases} in ${seconds} s.`
    #[must_use]
    pub fn done(summary: &str, connection: &str, databases: &str, seconds: &str) -> String {
        format!("Restored {summary} into {connection} › {databases} in {seconds} s.")
    }

    /// `${groupThousands(count)} skipped (their _id already existed)`
    #[must_use]
    pub fn skipped(count: f64) -> String {
        format!("{} skipped (their _id already existed)", group_thousands(count))
    }

    /// `${groupThousands(count)} failed: ${error}`
    #[must_use]
    pub fn failed_some(count: f64, error: &str) -> String {
        format!("{} failed: {error}", group_thousands(count))
    }

    /// `Index not created — ${index}`
    #[must_use]
    pub fn index_not_created(index: &str) -> String {
        format!("Index not created — {index}")
    }

    /// `Not restored: ${list.join(', ')}`
    #[must_use]
    pub fn not_restored(list: &[String]) -> String {
        format!("Not restored: {}", list.join(", "))
    }

    /// *Undo from the Undo history, one operation per collection*
    pub const UNDO_EACH: &str = "Undo from the Undo history, one operation per collection";

    /// `Restore into ${where} failed: ${error}`
    #[must_use]
    pub fn failed(where_: &str, error: &str) -> String {
        format!("Restore into {where_} failed: {error}")
    }

    /// ` Restored before the error: ${summary}.`
    #[must_use]
    pub fn restored_before(summary: &str) -> String {
        format!(" Restored before the error: {summary}.")
    }

    /// `Restore into ${where} cancelled after ${summary}; those stay.`
    #[must_use]
    pub fn cancelled(where_: &str, summary: &str) -> String {
        format!("Restore into {where_} cancelled after {summary}; those stay.")
    }
}
