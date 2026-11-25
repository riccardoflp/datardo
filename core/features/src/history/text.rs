//! Ported from `src/features/history/text.ts`
//! The text of the interface of the document history, word for word as the cards write it (R10.1).

use super::types::WriteKind;
use datardo_shared::text_units::group_thousands;

/// `1 field`, `3 fields`, with the thousands grouped; `plural` is the singular with an `s` when it is `None`.
#[must_use]
pub fn counted(count: usize, singular: &str, plural: Option<&str>) -> String {
    #[allow(clippy::cast_precision_loss)]
    let grouped = group_thousands(count as f64);
    let word =
        if count == 1 { singular.to_owned() } else { plural.map_or_else(|| format!("{singular}s"), str::to_owned) };
    format!("{grouped} {word}")
}

/// What `history.oplog-window` and `history.read-writes` refuse.
#[allow(missing_docs)]
pub mod oplog_text {
    use datardo_shared::text_units::js_number_text;

    pub const SHARDED: &str = "This is a sharded cluster (mongos): each shard has its own oplog. Connect to the replica set of the shard that holds the document to see its history.";
    pub const STANDALONE: &str = "A standalone server has no oplog, so there is no history of the writes: it needs a replica set. A single-node one is enough (mongod --replSet rs0, then rs.initiate()).";
    pub const NOT_AUTHORIZED: &str = "Not authorized to read the oplog: reading local.oplog.rs needs a role such as clusterMonitor or readAnyDatabase (or read on the local database). Atlas shared tiers (M0, Flex) don't allow it at all.";

    #[must_use]
    pub fn view(collection: &str) -> String {
        format!(
            "{collection} is a view: its documents are written in its source collection. Open the history from there."
        )
    }

    #[must_use]
    pub fn too_slow(seconds: f64) -> String {
        format!(
            "Reading the oplog took more than {} s without reaching any entry: the server may be too busy, try again.",
            js_number_text(seconds)
        )
    }
}

/// What happened to the collection, from a command of its database (`history.document-writes`, rule 3).
#[allow(missing_docs)]
pub mod command_text {
    pub const COLLECTION_DROPPED: &str = "collection dropped";
    pub const DATABASE_DROPPED: &str = "database dropped";

    #[must_use]
    pub fn renamed_to(to: &str) -> String {
        format!("collection renamed to {to}")
    }

    #[must_use]
    pub fn renamed_from(from: &str) -> String {
        format!("renamed into this collection from {from}")
    }
}

/// The **changes** column (`history.update-changes`, `history.show`).
#[allow(missing_docs)]
pub mod changes_text {
    use super::counted;

    pub const NO_CHANGE: &str = "no change";
    pub const DELETED: &str = "deleted";

    #[must_use]
    pub fn set(paths: &str) -> String {
        format!("set {paths}")
    }

    #[must_use]
    pub fn unset(paths: &str) -> String {
        format!("unset {paths}")
    }

    #[must_use]
    pub fn resized(arrays: &str) -> String {
        format!("resized {arrays}")
    }

    #[must_use]
    pub fn resized_to(array: &str, length: &str) -> String {
        format!("{array} to {length}")
    }

    #[must_use]
    pub fn inserted(fields: usize) -> String {
        format!("inserted a document of {}", counted(fields, "field", None))
    }

    #[must_use]
    pub fn replaced(fields: usize) -> String {
        format!("replaced with a document of {}", counted(fields, "field", None))
    }
}

/// Why a version could not be rebuilt from the one before (`history.versions`).
#[allow(missing_docs)]
pub mod mismatch_text {
    pub const NOT_AN_ARRAY: &str = "An array diff on a value that is not an array";
    pub const NOT_A_SUB_DOCUMENT: &str = "A sub-document diff on a value that is not a sub-document";
    pub const UPDATE_AFTER_DELETE: &str = "An update of a document that was deleted";

    #[must_use]
    pub fn missing_field(field: &str) -> String {
        format!("The diff changes {field}, which the document doesn't have")
    }

    #[must_use]
    pub fn missing_element(index: usize) -> String {
        format!("The diff changes the element {index}, which the array doesn't have")
    }

    #[must_use]
    pub fn not_an_index(key: &str) -> String {
        format!("{key} is not an index of an array")
    }

    #[must_use]
    pub fn cannot_hold_fields(path: &str) -> String {
        format!("{path} can't hold fields")
    }

    #[must_use]
    pub fn unknown_format(keys: &str) -> String {
        format!("Unknown update format: {keys}")
    }

    #[must_use]
    pub fn unknown_section(section: &str) -> String {
        format!("Unknown diff section {section}")
    }

    #[must_use]
    pub fn unknown_array_section(section: &str) -> String {
        format!("Unknown array diff section {section}")
    }
}

/// The document history page (`history.show`).
#[allow(missing_docs)]
pub mod show_text {
    use super::{WriteKind, counted};

    pub const COMMAND: &str = "Document history";
    pub const NO_DOCUMENT: &str = "Open a document of a collection first: a new document has no history yet.";
    pub const OPEN_DOCUMENT: &str = "Open document";
    pub const OPEN_DOCUMENT_TIP: &str = "Open the document as it is now in a document tab";
    pub const REFRESH: &str = "Refresh";
    pub const REFRESH_TIP: &str = "Read the oplog again";
    pub const OPLOG_EMPTY: &str = "The oplog is empty.";
    pub const CONFLICT: &str = "Some writes rebuilt from an insert lead to a different document than the one there is now (writes missing from the oplog read, or made while reading): those versions are shown from the current document instead.";
    pub const DATARDO: &str = "Datardo";
    pub const TRANSACTION: &str = "transaction";
    pub const LARGE_TRANSACTION: &str = "part of a large transaction (several oplog entries)";
    pub const PREPARED_TRANSACTION: &str = "prepared transaction";
    pub const BATCH: &str = "batch";
    pub const BATCH_TIP: &str = "One command writing several documents, logged as one applyOps";
    pub const RETRYABLE_WRITE: &str = "retryable write";
    pub const CHUNK_MIGRATION: &str = "chunk migration";
    pub const CHUNK_MIGRATION_TIP: &str = "Written by the balancer moving a chunk to another shard, not by a client";
    pub const CURRENT: &str = "current";
    pub const CURRENT_TIP: &str = "The document as it is now";
    pub const PARTIAL: &str = "partial";
    pub const UNKNOWN: &str = "unknown";
    pub const UNKNOWN_TIP: &str =
        "What the document was at this point isn't known: the write before it isn't in the part of the oplog read";
    pub const ABSENT: &str = "no document";
    pub const ABSENT_TIP: &str = "The document didn't exist after this write";
    pub const RESTORE: &str = "Restore…";
    pub const INSERT_AGAIN: &str = "Insert again…";
    pub const RESTORE_TIP: &str = "Replace the document as it is now with this version (after a confirmation)";
    pub const INSERT_AGAIN_TIP: &str =
        "The document was deleted: insert it again as it was in this version (after a confirmation)";
    pub const OLDER_GONE: &str = "Older versions are no longer in the oplog.";
    pub const LOAD_OLDER: &str = "Load older";
    pub const LOAD_OLDER_TIP: &str = "Read the older part of the oplog";
    pub const LOADING: &str = "Reading the oplog…";
    pub const LOADING_OLDER: &str = "Reading older entries of the oplog…";
    pub const EMPTY_PART: &str =
        "No write to this document in the part of the oplog read: Load older reads further back.";

    /// The headers of the columns.
    pub mod columns {
        pub const TIME: &str = "time";
        pub const WRITE: &str = "write";
        pub const CHANGES: &str = "changes";
        pub const BY: &str = "by";
        pub const VERSION: &str = "version";
    }

    #[must_use]
    pub fn tab_title(id: &str) -> String {
        format!("History: {id}")
    }

    #[must_use]
    pub fn oplog_back(date: &str, duration: &str) -> String {
        format!("The oplog goes back to {date} ({duration}): older writes are no longer there.")
    }

    #[must_use]
    pub fn found(writes: usize, seconds: &str) -> String {
        format!("{} found in {seconds} s.", counted(writes, "write", None))
    }

    /// The name of a kind of write.
    #[must_use]
    pub fn kinds(kind: WriteKind) -> &'static str {
        match kind {
            WriteKind::Insert => "Insert",
            WriteKind::Update => "Update",
            WriteKind::Replace => "Replace",
            WriteKind::Delete => "Delete",
            WriteKind::Drop => "Removed",
            WriteKind::Renamed => "Renamed",
        }
    }

    #[must_use]
    pub fn datardo_tip(title: &str) -> String {
        format!("Written from Datardo: {title} (in the Undo history)")
    }

    #[must_use]
    pub fn session(session: &str) -> String {
        format!("session {session}")
    }

    #[must_use]
    pub fn transaction_number(number: &str) -> String {
        format!("txnNumber {number}")
    }

    #[must_use]
    pub fn partial_tip(paths: &str) -> String {
        format!("Some values of this version aren't known: {paths}")
    }

    #[must_use]
    pub fn read_only(name: &str) -> String {
        format!("The connection {name} is read-only.")
    }

    #[must_use]
    pub fn read_back(date: &str) -> String {
        format!("The oplog was read back to {date}. Older writes of this document may be in the rest.")
    }

    #[must_use]
    pub fn time_limit(date: &str) -> String {
        format!(
            "Reading stopped at the time limit: the oplog was read back to {date}. Older writes of this document may be in the rest."
        )
    }

    #[must_use]
    pub fn empty_whole(date: &str) -> String {
        format!("No write to this document is left in the oplog: it was last written before {date}.")
    }
}

/// A version in the inspector (`history.version-detail`).
#[allow(missing_docs)]
pub mod detail_text {
    pub const RESTORE: &str = "Restore this version…";
    pub const INSERT_AGAIN: &str = "Insert again…";
    pub const COPY: &str = "Copy";
    pub const COPY_TIP: &str = "Copy this version of the document";
    pub const UNKNOWN: &str = "The document at this point isn't known: it was rebuilt neither from an insert or replacement in the oplog nor back from the current document.";
    pub const UNKNOWN_VALUE: &str = "?";
    pub const UNKNOWN_VALUE_TIP: &str =
        "Not known: the oplog keeps the new values of an update, not the old ones (it may also have been missing)";
    pub const MISSING: &str = "—";
    pub const MISSING_TIP: &str = "The field is missing";
    pub const NO_CHANGE: &str = "No field changed.";
    pub const DOCUMENT: &str = "Document after this write";
    pub const PARTIAL_DOCUMENT: &str = "Document after this write (partial)";
    pub const NOTHING_SELECTED: &str = "Select a write to see what it changed.";

    /// The headers of the columns.
    pub mod columns {
        pub const FIELD: &str = "field";
        pub const BEFORE: &str = "before";
        pub const AFTER: &str = "after";
    }

    #[must_use]
    pub fn heading(date: &str, timestamp: &str) -> String {
        format!("{date} · {timestamp}")
    }

    #[must_use]
    pub fn partial(paths: &str) -> String {
        format!(
            "Partial: the values marked ? aren't known ({paths}). The oplog keeps the new values of an update, not the old ones: a version is known in full from an insert or a replacement still in the oplog, or when it is the current document."
        )
    }

    #[must_use]
    pub fn mismatch(reason: &str) -> String {
        format!(
            "This write doesn't fit the version before as rebuilt ({reason}): some writes are missing from the part of the oplog read."
        )
    }

    #[must_use]
    pub fn datardo(title: &str) -> String {
        format!("Written from Datardo: {title}.")
    }
}

/// Copying a version (`history.copy-version`).
#[allow(missing_docs)]
pub mod copy_text {
    pub const TITLE: &str = "Copy this version of the document";
    pub const COPIED: &str = "Copied to the clipboard";
    pub const CANNOT_UNDO: &str = "Cannot be undone: nothing is written.";
}
