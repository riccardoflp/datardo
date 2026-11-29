//! The texts of `transfer.paste` and `transfer.move`, word for word from their cards.

use crate::transfer::text::counted;

/// The command, which Go to does not list.
pub const PASTE_COMMAND: &str = "Paste a database, collections or views";
/// The command of a move.
pub const MOVE_COMMAND: &str = "Move a database, collections or views";
/// The button of the confirmation.
pub const PASTE_BUTTON: &str = "Paste";
/// The button of a move.
pub const MOVE_BUTTON: &str = "Move";
/// Nothing on the tree clipboard.
pub const EMPTY: &str = "Nothing to paste: copy a database or collections in the tree first.";
/// The connection of what was copied removed.
pub const SOURCE_REMOVED: &str = "The connection of what was copied has been removed.";
/// The focus on a pinned item or a page.
pub const NO_DESTINATION: &str = "Select the database to paste on.";
/// The label of the name of a copied database.
pub const DATABASE_NAME_LABEL: &str = "Name of the copy (an existing database receives the collections)";
/// The name of the database being copied, on its own connection.
pub const BEING_COPIED: &str = "That is the database being copied";
/// The label of the mode.
pub const MODE_LABEL: &str = "What to do with what exists";
/// **Skip**.
pub const SKIP_LABEL: &str = "Skip";
/// What **Skip** does.
pub const SKIP_DESCRIPTION: &str = "what exists is left as it is";
/// What **Drop and recreate** does.
pub const DROP_DESCRIPTION: &str = "what exists is dropped first, with its documents and indexes";
/// The line of **Append**.
pub const APPEND_LINE: &str = "Existing collections receive the documents whose _id they lack.";
/// The line of **Replace matching**.
pub const REPLACE_LINE: &str = "In existing collections, documents with the same _id are replaced.";
/// What cannot be undone.
pub const CANNOT_UNDO: &str = "A paste that drops or replaces can't be undone.";
/// What a move cannot undo.
pub const CANNOT_UNDO_MOVE: &str = "Move it back.";
/// Several operations recorded.
pub const EACH_UNDONE: &str = "Each collection can be undone from the undo history";
/// The first word of the message that ends a paste.
pub const PASTED: &str = "Pasted";
/// The first word of the message that ends a move.
pub const MOVED: &str = "Moved";
/// The word of the message that ends the rename of a database.
pub const RENAMED: &str = "Renamed";
/// **Open**.
pub const OPEN: &str = "Open";

/// `/read-only` of a destination.
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only: nothing can be pasted on it.")
}

/// `/empty-database`.
#[must_use]
pub fn empty_database(database: &str) -> String {
    format!("The database {database} has no collections to copy.")
}

/// `/nothing-left`, at `<connection> › <database>`.
#[must_use]
pub fn nothing_left_at(place: &str) -> String {
    format!("Nothing to paste: everything exists in {place}.")
}

/// The question of a copied database.
#[must_use]
pub fn paste_database(verb: &str, database: &str, connection: &str) -> String {
    format!("{verb} the database {database} on {connection}")
}

/// The question of the database collections are pasted in.
#[must_use]
pub fn database_step(verb: &str, connection: &str) -> String {
    format!("{verb} on {connection}: database")
}

/// The name of a new database.
#[must_use]
pub fn new_database(connection: &str) -> String {
    format!("Database name on {connection}")
}

/// The title of the mode: one name, or how many of all.
#[must_use]
pub fn exist(names: &[String], all: usize, place: &str) -> String {
    match names {
        [one] => format!("{one} exists in {place}"),
        _ => format!("{} of the {all} collections exist in {place}", names.len()),
    }
}

/// What is pasted, in the question of the confirmation.
#[must_use]
pub fn what(database: &str, names: &[String], whole: bool) -> String {
    match names {
        _ if whole => format!("the database {database}"),
        [one] => format!("{database}.{one}"),
        _ => format!("{} of {database}", counted(names.len() as f64, "collection", None)),
    }
}

/// The question of the confirmation.
#[must_use]
pub fn confirm(verb: &str, what: &str, source: &str, place: &str) -> String {
    format!("{verb} {what} from {source} into {place}?")
}

/// The names pasted: `<source> → <target>` when renamed, the first 8 and *and \<k\> more*.
#[must_use]
pub fn names_line(pairs: &[(String, String)]) -> String {
    let shown: Vec<String> = pairs
        .iter()
        .take(8)
        .map(|(source, target)| if source == target { source.clone() } else { format!("{source} → {target}") })
        .collect();
    let more = pairs.len().saturating_sub(8);
    if more == 0 { shown.join(", ") } else { format!("{} and {more} more", shown.join(", ")) }
}

/// The collections pasted.
#[must_use]
pub fn collections_line(collections: usize, documents: f64) -> String {
    format!(
        "{} with {}, the indexes and the collection options.",
        counted(collections as f64, "collection", None),
        counted(documents, "document", None)
    )
}

/// The views pasted.
#[must_use]
pub fn views_line(views: usize) -> String {
    let definitions = if views == 1 { "its definition" } else { "their definitions" };
    format!("{}, created with {definitions}.", counted(views as f64, "view", None))
}

/// What exists and is left.
#[must_use]
pub fn skipped_line(skipped: usize) -> String {
    format!("{} skipped.", counted(skipped as f64, "existing one", Some("existing ones")))
}

/// What is dropped first.
#[must_use]
pub fn dropped_line(names: &[String]) -> String {
    format!("Dropped first: {}. That can't be undone.", names.join(", "))
}

/// The title of a paste, and of the operation of the undo history of each collection.
#[must_use]
pub fn undo_title(connection: &str, database: &str, collection: &str) -> String {
    format!("Paste {connection} › {database}.{collection}")
}

/// The work in progress of a collection.
#[must_use]
pub fn progress_title(from: &str, to: &str) -> String {
    format!("Pasting {from} → {to}")
}

/// The message that ends a paste.
#[must_use]
pub fn pasted(verb: &str, collections: f64, documents: f64, views: f64, place: &str, seconds: &str) -> String {
    let views = if views > 0.0 { format!(" and {}", counted(views, "view", None)) } else { String::new() };
    format!(
        "{verb} {} ({}){views} into {place} in {seconds} s.",
        counted(collections, "collection", None),
        counted(documents, "document", None)
    )
}

/// The message that ends the rename of a database: its collections, documents and views moved.
#[must_use]
pub fn renamed(from: &str, to: &str, counts: (f64, f64, f64), seconds: &str) -> String {
    let (collections, documents, views) = counts;
    let views = if views > 0.0 { format!(" and {}", counted(views, "view", None)) } else { String::new() };
    format!(
        "Renamed the database {from} to {to}: moved {} ({}){views} in {seconds} s.",
        counted(collections, "collection", None),
        counted(documents, "document", None)
    )
}

/// A collection whose paste failed.
#[must_use]
pub fn failed_group(name: &str, error: &str) -> String {
    format!("{name} failed: {error}")
}

/// A paste stopped by **Cancel**.
#[must_use]
pub fn cancelled(documents: f64, place: &str) -> String {
    format!("Paste cancelled after {}; those stay in {place}.", counted(documents, "document", None))
}

/// An error outside a collection's copy.
#[must_use]
pub fn failed(error: &str) -> String {
    format!("Paste failed: {error}")
}

/// The texts of `transfer.move` beside those of the paste.
pub mod move_text {
    /// The line of a move on the same connection.
    pub const SAME_CONNECTION: &str =
        "The server moves each collection whole; one it cannot move is copied, then dropped.";
    /// The line of the tabs and of the undo history.
    pub const TABS_CLOSED: &str =
        "Open tabs of what is moved are closed. A move can't be undone from the undo history.";

    /// The line of a move to another connection.
    #[must_use]
    pub fn other_connection(place: &str) -> String {
        format!("Each one is copied, then dropped from {place}.")
    }

    /// `/read-only` of the destination.
    #[must_use]
    pub fn read_only_to(connection: &str) -> String {
        format!("The connection {connection} is read-only: nothing can be moved to it.")
    }

    /// `/read-only` of the source.
    #[must_use]
    pub fn read_only_from(connection: &str) -> String {
        format!("The connection {connection} is read-only: nothing can be moved from it.")
    }

    /// `/same-place`.
    #[must_use]
    pub fn same_place(names: &str, connection: &str, database: &str) -> String {
        format!("{names} is already in {connection} › {database}.")
    }

    /// `/server-database`.
    #[must_use]
    pub fn server_database(database: &str) -> String {
        format!("The database {database} is the server's own: it can't be moved.")
    }

    /// The app step that moves what Datardo keeps.
    #[must_use]
    pub fn kept(from: &str, to: &str) -> String {
        format!("move what Datardo keeps for {from} to {to}")
    }

    /// The app step that drops a database a move left empty.
    #[must_use]
    pub fn drop_database(database: &str) -> String {
        format!("db.getSiblingDB(\"{database}\").dropDatabase()")
    }

    /// A source kept where it was, in the message that ends a move.
    #[must_use]
    pub fn stays(name: &str, place: &str, why: &str) -> String {
        format!("{name} stays in {place}: {why}")
    }
}
