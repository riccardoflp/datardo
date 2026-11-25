//! Ported from `src/features/undo/text.ts`
//! The text of the interface of the undo history, word for word from its cards (R10.1).

use datardo_shared::text_units::group_thousands;

/// `1 document`, `2,500 documents`.
#[must_use]
pub fn counted(count: f64, word: &str) -> String {
    format!("{} {word}{}", group_thousands(count), if count == 1.0 { "" } else { "s" })
}

/// The texts of `recordText`.
pub mod record_text {
    use crate::undo::text::counted;
    use datardo_shared::text_units::group_thousands;

    /// *It can be undone from the Undo history.*
    pub const CAN_BE_UNDONE: &str = "It can be undone from the Undo history.";

    /// *The undo history is off for this connection: this can't be undone.*
    pub const OFF: &str = "The undo history is off for this connection: this can't be undone.";

    /// `This can't be undone: the undo history keeps operations of up to ${counted(limit, unit)}.`
    #[must_use]
    pub fn over_limit(limit: f64, unit: &str) -> String {
        format!("This can't be undone: the undo history keeps operations of up to {}.", counted(limit, unit))
    }

    /// `more than ${counted(limit, unit)}`
    #[must_use]
    pub fn more_than_count(limit: f64, unit: &str) -> String {
        format!("more than {}", counted(limit, unit))
    }

    /// `more than ${groupThousands(megabytes)} MB`
    #[must_use]
    pub fn more_than_size(megabytes: f64) -> String {
        format!("more than {} MB", group_thousands(megabytes))
    }

    /// `${action} without the possibility to undo?`
    #[must_use]
    pub fn question(action: &str) -> String {
        format!("{action} without the possibility to undo?")
    }

    /// `The documents matching the filter are ${reason}: too many for the undo history (settings datardo.undo).`
    #[must_use]
    pub fn too_many_documents(reason: &str) -> String {
        format!(
            "The documents matching the filter are {reason}: too many for the undo history (settings datardo.undo)."
        )
    }

    /// `The keys are ${reason}: too many for the undo history (settings datardo.undo).`
    #[must_use]
    pub fn too_many_keys(reason: &str) -> String {
        format!("The keys are {reason}: too many for the undo history (settings datardo.undo).")
    }

    /// `The keys can't be kept for the undo history: ${error}`
    #[must_use]
    pub fn keys_not_kept(error: &str) -> String {
        format!("The keys can't be kept for the undo history: {error}")
    }

    /// `${action} without undo`
    #[must_use]
    pub fn without_undo(action: &str) -> String {
        format!("{action} without undo")
    }

    /// *Continue*
    pub const CONTINUE: &str = "Continue";

    /// `The change was made, but couldn't be saved in the undo history: ${error}`
    #[must_use]
    pub fn not_saved(error: &str) -> String {
        format!("The change was made, but couldn't be saved in the undo history: {error}")
    }

    /// `write ${path}`
    #[must_use]
    pub fn write_file(path: &str) -> String {
        format!("write {path}")
    }

    /// `add the operation "${title}" to the undo history`
    #[must_use]
    pub fn add_operation(title: &str) -> String {
        format!("add the operation \"{title}\" to the undo history")
    }

    /// *It is what makes the other writes undoable: a recorded operation can be removed or cleared.*
    pub const RECORD_CANNOT_UNDO: &str =
        "It is what makes the other writes undoable: a recorded operation can be removed or cleared.";
}

/// The texts of `pageText`.
pub mod page_text {
    use crate::undo::text::counted;
    use datardo_shared::text_units::group_thousands;

    /// *Undo history*
    pub const TITLE: &str = "Undo history";

    /// *Opening a page writes nothing.*
    pub const OPENS_NOTHING: &str = "Opening a page writes nothing.";

    /// *Filter by connection, target or operation*
    pub const FILTER: &str = "Filter by connection, target or operation";

    /// *Undo last change*
    pub const UNDO_LAST: &str = "Undo last change";

    /// *Settings*
    pub const SETTINGS: &str = "Settings";

    /// *Clear history…*
    pub const CLEAR: &str = "Clear history…";

    /// *The undo history is off (setting datardo.undo.enabled): new changes aren't recorded.*
    pub const OFF: &str = "The undo history is off (setting datardo.undo.enabled): new changes aren't recorded.";

    /// The columns of the table.
    pub const COLUMNS: [&str; 5] = ["when", "target", "operation", "changes", "size"];

    /// *Undo*
    pub const UNDO: &str = "Undo";

    /// *Undoing…*
    pub const UNDOING: &str = "Undoing…";

    /// *Put the documents back as they were before this operation*
    pub const UNDO_DOCUMENTS: &str = "Put the documents back as they were before this operation";

    /// *Put the keys back as they were before this operation*
    pub const UNDO_KEYS: &str = "Put the keys back as they were before this operation";

    /// *✕*
    pub const REMOVE: &str = "✕";

    /// *Remove from the history (the operation can no longer be undone)*
    pub const REMOVE_TOOLTIP: &str = "Remove from the history (the operation can no longer be undone)";

    /// *undone*
    pub const UNDONE: &str = "undone";

    /// `Undone ${when}`
    #[must_use]
    pub fn undone_at(when: &str) -> String {
        format!("Undone {when}")
    }

    /// *No operations yet: changes made from Datardo to documents and keys show up here, to undo them.*
    pub const EMPTY: &str =
        "No operations yet: changes made from Datardo to documents and keys show up here, to undo them.";

    /// *No operations match the filter.*
    pub const NO_MATCH: &str = "No operations match the filter.";

    /// `yesterday ${time}`
    #[must_use]
    pub fn yesterday(time: &str) -> String {
        format!("yesterday {time}")
    }

    /// `${counted(operations, 'operation')} · ${used} of ${most}`
    #[must_use]
    pub fn summary(operations: f64, used: &str, most: &str) -> String {
        format!("{} · {used} of {most}", counted(operations, "operation"))
    }

    /// `${groupThousands(count)} shown`
    #[must_use]
    pub fn shown(count: f64) -> String {
        format!("{} shown", group_thousands(count))
    }

    /// `Kept for ${counted(days, 'day')}, up to ${counted(operations, 'operation')} and ${size}; operations of more than ${groupThousands(documents)} documents or keys aren't recorded.`
    #[must_use]
    pub fn limits(days: f64, operations: f64, size: &str, documents: f64) -> String {
        format!(
            "Kept for {}, up to {} and {size}; operations of more than {} documents or keys aren't recorded.",
            counted(days, "day"),
            counted(operations, "operation"),
            group_thousands(documents)
        )
    }
}

/// The texts of `detailsText`.
pub mod details_text {
    use crate::undo::text::counted;
    use datardo_shared::text_units::group_thousands;

    /// *Loading…*
    pub const LOADING: &str = "Loading…";

    /// `First ${groupThousands(shown)} of ${counted(total, unit)}.`
    #[must_use]
    pub fn first_of(shown: f64, total: f64, unit: &str) -> String {
        format!("First {} of {}.", group_thousands(shown), counted(total, unit))
    }

    /// *inserted: the undo deletes it*
    pub const INSERTED: &str = "inserted: the undo deletes it";

    /// *updated: the undo restores it*
    pub const UPDATED: &str = "updated: the undo restores it";

    /// *deleted: the undo inserts it again*
    pub const DELETED: &str = "deleted: the undo inserts it again";

    /// *created: the undo deletes it*
    pub const CREATED: &str = "created: the undo deletes it";

    /// *changed: the undo restores it*
    pub const CHANGED: &str = "changed: the undo restores it";

    /// *deleted: the undo creates it again*
    pub const DELETED_KEY: &str = "deleted: the undo creates it again";

    /// *changed since*
    pub const CHANGED_SINCE: &str = "changed since";

    /// `${counted(count, unit)} changed after the operation: undoing overwrites those changes too.`
    #[must_use]
    pub fn some_changed(count: f64, unit: &str) -> String {
        format!("{} changed after the operation: undoing overwrites those changes too.", counted(count, unit))
    }

    /// *field*
    pub const FIELD: &str = "field";

    /// *now*
    pub const NOW: &str = "now";

    /// *after the undo*
    pub const AFTER_UNDO: &str = "after the undo";

    /// *—*
    pub const MISSING: &str = "—";

    /// *Missing now*
    pub const MISSING_NOW: &str = "Missing now";

    /// *Missing after the undo*
    pub const MISSING_AFTER: &str = "Missing after the undo";

    /// *(document)*
    pub const WHOLE_DOCUMENT: &str = "(document)";

    /// *Already as it was: the undo changes nothing.*
    pub const ALREADY_AS_IT_WAS: &str = "Already as it was: the undo changes nothing.";

    /// *Already deleted.*
    pub const ALREADY_DELETED: &str = "Already deleted.";

    /// *no expiry*
    pub const NO_EXPIRY: &str = "no expiry";

    /// `expires in ${groupThousands(seconds)} s`
    #[must_use]
    pub fn expires_in(seconds: f64) -> String {
        format!("expires in {} s", group_thousands(seconds))
    }
}

/// The texts of `revertText`.
pub mod revert_text {
    use crate::undo::text::counted;
    use datardo_shared::text_units::group_thousands;

    /// *Undo*
    pub const UNDO: &str = "Undo";

    /// *Undo anyway*
    pub const UNDO_ANYWAY: &str = "Undo anyway";

    /// *Undo all*
    pub const UNDO_ALL: &str = "Undo all";

    /// *Undo unchanged only*
    pub const UNDO_UNCHANGED: &str = "Undo unchanged only";

    /// *What to undo*
    pub const CHOICE: &str = "What to undo";

    /// `The ${unit} changed after the operation: undoing overwrites those changes too.`
    #[must_use]
    pub fn one_changed(unit: &str) -> String {
        format!("The {unit} changed after the operation: undoing overwrites those changes too.")
    }

    /// *All of them changed after the operation: undoing overwrites those changes too.*
    pub const ALL_CHANGED: &str = "All of them changed after the operation: undoing overwrites those changes too.";

    /// `${groupThousands(count)} of them changed after the operation: undoing overwrites those changes too.`
    #[must_use]
    pub fn some_changed(count: f64) -> String {
        format!("{} of them changed after the operation: undoing overwrites those changes too.", group_thousands(count))
    }

    /// `Undo "${title}" in ${where}?`
    #[must_use]
    pub fn question(title: &str, where_: &str) -> String {
        format!("Undo \"{title}\" in {where_}?")
    }

    /// `The undo ${parts.join(', ')}.`
    #[must_use]
    pub fn documents_what(parts: &[String]) -> String {
        format!("The undo {}.", parts.join(", "))
    }

    /// `deletes ${counted(count, 'inserted document')}`
    #[must_use]
    pub fn deletes_inserted(count: f64) -> String {
        format!("deletes {}", counted(count, "inserted document"))
    }

    /// `restores ${counted(count, 'updated document')}`
    #[must_use]
    pub fn restores_updated(count: f64) -> String {
        format!("restores {}", counted(count, "updated document"))
    }

    /// `inserts again ${counted(count, 'deleted document')}`
    #[must_use]
    pub fn inserts_deleted(count: f64) -> String {
        format!("inserts again {}", counted(count, "deleted document"))
    }

    /// `deletes ${counted(count, 'created key')}`
    #[must_use]
    pub fn deletes_created(count: f64) -> String {
        format!("deletes {}", counted(count, "created key"))
    }

    /// `restores ${counted(count, 'changed key')}`
    #[must_use]
    pub fn restores_changed(count: f64) -> String {
        format!("restores {}", counted(count, "changed key"))
    }

    /// `creates again ${counted(count, 'deleted key')}`
    #[must_use]
    pub fn creates_deleted(count: f64) -> String {
        format!("creates again {}", counted(count, "deleted key"))
    }

    /// *This operation is no longer in the undo history.*
    pub const GONE: &str = "This operation is no longer in the undo history.";

    /// *This operation was already undone.*
    pub const ALREADY_UNDONE: &str = "This operation was already undone.";

    /// `The connection ${name} no longer exists.`
    #[must_use]
    pub fn no_connection(name: &str) -> String {
        format!("The connection {name} no longer exists.")
    }

    /// `The connection ${name} is read-only: nothing can be undone through it.`
    #[must_use]
    pub fn read_only(name: &str) -> String {
        format!("The connection {name} is read-only: nothing can be undone through it.")
    }

    /// `Undid "${title}": ${counted(count, unit)} in ${where}.`
    #[must_use]
    pub fn undid(title: &str, count: f64, unit: &str, where_: &str) -> String {
        format!("Undid \"{title}\": {} in {where_}.", counted(count, unit))
    }

    /// `Undo of "${title}" incomplete: ${failed} of ${total} failed: ${error}`
    #[must_use]
    pub fn incomplete(title: &str, failed: f64, total: f64, unit: &str, error: &str) -> String {
        format!(
            "Undo of \"{title}\" incomplete: {} of {} failed: {error}",
            counted(failed, unit),
            group_thousands(total)
        )
    }

    /// `Undo failed: ${error}`
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Undo failed: {error}")
    }

    /// `<dump, ${size}>`
    #[must_use]
    pub fn dump(size: &str) -> String {
        format!("<dump, {size}>")
    }

    /// `mark the operation "${title}" as undone`
    #[must_use]
    pub fn mark_undone(title: &str) -> String {
        format!("mark the operation \"{title}\" as undone")
    }

    /// *Nothing to undo: the undo history is empty.*
    pub const EMPTY: &str = "Nothing to undo: the undo history is empty.";

    /// *Undo from the Undo history, one operation per collection*
    pub const SEVERAL_COLLECTIONS: &str = "Undo from the Undo history, one operation per collection";
}

/// The texts of `removeText`.
pub mod remove_text {
    use crate::undo::text::counted;

    /// *Clear the undo history?*
    pub const CLEAR_QUESTION: &str = "Clear the undo history?";

    /// `${counted(count, 'operation')} can then no longer be undone.`
    #[must_use]
    pub fn clear_text(count: f64) -> String {
        format!("{} can then no longer be undone.", counted(count, "operation"))
    }

    /// *Clear history*
    pub const CLEAR_BUTTON: &str = "Clear history";

    /// `delete the ${counted(count, 'operation')} of the undo history`
    #[must_use]
    pub fn clear_step(count: f64) -> String {
        format!("delete the {} of the undo history", counted(count, "operation"))
    }

    /// *The undo history is already empty.*
    pub const ALREADY_EMPTY: &str = "The undo history is already empty.";

    /// *The files are deleted: the operations can no longer be undone.*
    pub const CANNOT_UNDO_CLEAR: &str = "The files are deleted: the operations can no longer be undone.";

    /// `Remove "${title}" from the undo history`
    #[must_use]
    pub fn remove_title(title: &str) -> String {
        format!("Remove \"{title}\" from the undo history")
    }

    /// `delete the operation "${title}" from the undo history`
    #[must_use]
    pub fn remove_step(title: &str) -> String {
        format!("delete the operation \"{title}\" from the undo history")
    }

    /// *The file is deleted: the operation can no longer be undone.*
    pub const CANNOT_UNDO_REMOVE: &str = "The file is deleted: the operation can no longer be undone.";

    /// `Delete the operations of ${name} from the undo history`
    #[must_use]
    pub fn forget_title(name: &str) -> String {
        format!("Delete the operations of {name} from the undo history")
    }

    /// `delete the ${counted(count, 'operation')} of ${name} from the undo history`
    #[must_use]
    pub fn forget_step(count: f64, name: &str) -> String {
        format!("delete the {} of {name} from the undo history", counted(count, "operation"))
    }

    /// *Apply the limits of the undo history*
    pub const LIMITS_TITLE: &str = "Apply the limits of the undo history";

    /// `delete the ${counted(count, 'operation')} beyond the limits of the undo history`
    #[must_use]
    pub fn prune_step(count: f64) -> String {
        format!("delete the {} beyond the limits of the undo history", counted(count, "operation"))
    }

    /// `drop the ${counted(count, 'operation')} of the undo history whose file is missing`
    #[must_use]
    pub fn missing_file_step(count: f64) -> String {
        format!("drop the {} of the undo history whose file is missing", counted(count, "operation"))
    }

    /// `delete ${counted(count, 'file')} of the undo history that belong to no operation`
    #[must_use]
    pub fn orphan_step(count: f64) -> String {
        format!("delete {} of the undo history that belong to no operation", counted(count, "file"))
    }
}

/// The texts of `connectionText`.
pub mod connection_text {
    /// *Stop keeping undo history*
    pub const STOP: &str = "Stop keeping undo history";

    /// *Keep undo history*
    pub const KEEP: &str = "Keep undo history";

    /// `save the connection ${name}`
    #[must_use]
    pub fn save_connection(name: &str) -> String {
        format!("save the connection {name}")
    }

    /// *Changes aren't kept in the undo history*
    pub const NOT_KEPT: &str = "Changes aren't kept in the undo history";

    /// `The connection ${name} is read-only: nothing is recorded through it.`
    #[must_use]
    pub fn read_only(name: &str) -> String {
        format!("The connection {name} is read-only: nothing is recorded through it.")
    }

    /// *The other entry turns it back.*
    pub const CANNOT_UNDO: &str = "The other entry turns it back.";
}

/// The texts of `storeText`.
pub mod store_text {
    /// *This data was written by a newer version of Datardo. Changes to the undo history are not saved until Datardo is updated.*
    pub const NEWER: &str = "This data was written by a newer version of Datardo. Changes to the undo history are not saved until Datardo is updated.";

    /// `The undo history could not be read and was set aside as ${name}.`
    #[must_use]
    pub fn set_aside(name: &str) -> String {
        format!("The undo history could not be read and was set aside as {name}.")
    }

    /// `The undo history could not be saved: ${error}`
    #[must_use]
    pub fn not_saved(error: &str) -> String {
        format!("The undo history could not be saved: {error}")
    }

    /// *Open data folder*
    pub const OPEN_DATA_FOLDER: &str = "Open data folder";
}
