//! Ported from `src/features/tree/text.ts`
//! The text of the interface of the tree area, word for word as its cards write it (R10.1). Each object of the
//! TypeScript `text` is a module here; a text with parts is a function.

/// The island.
pub mod island {
    /// The name of the island.
    pub const LABEL: &str = "Tree";
}

/// The three parts of the island.
pub mod parts {
    /// The heading of the pinned items.
    pub const PINNED: &str = "Pinned";
    /// The heading of the databases.
    pub const DATABASES: &str = "Databases";

    /// The heading of the pages of a connection: `Pages of Local`.
    #[must_use]
    pub fn pages_of(name: &str) -> String {
        format!("Pages of {name}")
    }
}

/// The buttons of the island's header.
pub mod header {
    /// **Filter**.
    pub const FILTER: &str = "Filter";
    /// **Refresh**.
    pub const REFRESH: &str = "Refresh";
    /// **Collapse all**.
    pub const COLLAPSE_ALL: &str = "Collapse all";
    /// **Create database…**.
    pub const CREATE_DATABASE: &str = "Create database…";
}

/// What the island says of the connection.
pub mod connection {
    /// With no saved connection.
    pub const NO_CONNECTIONS_YET: &str = "No connections yet";
    /// **Add connection**.
    pub const ADD_CONNECTION: &str = "Add connection";
    /// **Connect**.
    pub const CONNECT: &str = "Connect";
    /// While it connects.
    pub const CONNECTING: &str = "Connecting…";
    /// **Retry**.
    pub const RETRY: &str = "Retry";

    /// `Local is not connected`.
    #[must_use]
    pub fn not_connected(name: &str) -> String {
        format!("{name} is not connected")
    }
}

/// The lines that only say something.
pub mod states {
    /// While a read takes more than 200 ms.
    pub const LOADING: &str = "Loading…";
    /// **Retry**.
    pub const RETRY: &str = "Retry";
    /// A deployment with no database.
    pub const NO_DATABASES: &str = "No databases";
    /// A database with no collection.
    pub const NO_COLLECTIONS: &str = "No collections";
    /// A Redis database with no key.
    pub const NO_KEYS: &str = "No keys";
    /// A Redis database whose keys make no namespace.
    pub const NO_NAMESPACES: &str = "No namespaces";
    /// **Load more**.
    pub const LOAD_MORE: &str = "Load more";

    /// `Scanned 10,000 of 52,310 keys`.
    #[must_use]
    pub fn scanned(seen: &str, total: &str) -> String {
        format!("Scanned {seen} of {total} keys")
    }

    /// `Nothing matches "orders"`.
    #[must_use]
    pub fn nothing_matches(typed: &str) -> String {
        format!("Nothing matches \"{typed}\"")
    }

    /// `No collections match "orders"`.
    #[must_use]
    pub fn no_collections_match(typed: &str) -> String {
        format!("No collections match \"{typed}\"")
    }
}

/// The nodes of a MongoDB tree.
pub mod mongodb {
    /// What follows the name of a bucket.
    pub const GRIDFS: &str = "GridFS";
    /// **Create collection…**.
    pub const CREATE_COLLECTION: &str = "Create collection…";
    /// **Refresh**.
    pub const REFRESH: &str = "Refresh";
    /// **Insert document**.
    pub const INSERT_DOCUMENT: &str = "Insert document";
    /// **Upload files to GridFS…**.
    pub const UPLOAD_FILES: &str = "Upload files to GridFS…";

    /// The hover of a collection: `shop.orders`.
    #[must_use]
    pub fn collection_hover(database: &str, name: &str) -> String {
        format!("{database}.{name}")
    }

    /// The hover of a view: `shop.active (view)`.
    #[must_use]
    pub fn view_hover(database: &str, name: &str) -> String {
        format!("{database}.{name} (view)")
    }

    /// The hover of a time series collection: `shop.weather (time series)`.
    #[must_use]
    pub fn timeseries_hover(database: &str, name: &str) -> String {
        format!("{database}.{name} (time series)")
    }

    /// The hover of a bucket: `GridFS bucket media.fs (fs.files and fs.chunks)`.
    #[must_use]
    pub fn bucket_hover(database: &str, name: &str) -> String {
        format!("GridFS bucket {database}.{name} ({name}.files and {name}.chunks)")
    }
}

/// The nodes of a Redis tree.
pub mod redis {
    /// The name of a namespace whose prefix is empty.
    pub const EMPTY_NAME: &str = "(empty)";

    /// The name of a database: `db3`.
    #[must_use]
    pub fn database_name(number: u32) -> String {
        format!("db{number}")
    }

    /// The hover of a database: `db0: 1,204 keys, 310 with an expiry`.
    #[must_use]
    pub fn database_hover(name: &str, keys: &str, expires: &str) -> String {
        format!("{name}: {keys} keys, {expires} with an expiry")
    }

    /// The node of the databases with no key: `13 empty databases`.
    #[must_use]
    pub fn empty_databases(count: usize) -> String {
        format!("{count} empty databases")
    }

    /// `12 more namespaces`.
    #[must_use]
    pub fn more_namespaces(count: &str) -> String {
        format!("{count} more namespaces")
    }
}

/// The filter of the tree.
pub mod filter {
    /// The name of its field.
    pub const LABEL: &str = "Filter the tree";
    /// **Clear filter**.
    pub const CLEAR: &str = "Clear filter";

    /// What the field shows while empty.
    pub mod placeholder {
        /// On a MongoDB connection.
        pub const MONGODB: &str = "e.g. orders, shop, shop.ord";
        /// On a Redis connection.
        pub const REDIS: &str = "e.g. orders, db1, orders:2024";
    }

    /// What the field says it takes.
    pub mod hint {
        /// On a MongoDB connection.
        pub const MONGODB: &str =
            "Part of a database or collection name, or database.collection; empty shows everything";
        /// On a Redis connection.
        pub const REDIS: &str = "Part of a database or namespace name; empty shows everything";
    }
}

/// The kinds of the nodes, as a screen reader says them.
pub mod kinds {
    /// A MongoDB database.
    pub const DATABASE: &str = "database";
    /// A collection.
    pub const COLLECTION: &str = "collection";
    /// A view.
    pub const VIEW: &str = "view";
    /// A time series collection.
    pub const TIMESERIES: &str = "time series collection";
    /// A GridFS bucket.
    pub const BUCKET: &str = "GridFS bucket";
    /// A Redis database.
    pub const REDIS_DATABASE: &str = "database";
    /// A namespace.
    pub const NAMESPACE: &str = "namespace";
    /// The node of the empty databases.
    pub const EMPTY_DATABASES: &str = "empty databases";
    /// A pinned item.
    pub const PIN: &str = "pinned item";
    /// A page.
    pub const PAGE: &str = "page";
    /// A heading.
    pub const HEADING: &str = "heading";
}

/// The words of the accessible name of a node.
pub mod label {
    /// An expanded node.
    pub const EXPANDED: &str = "expanded";
    /// A collapsed node.
    pub const COLLAPSED: &str = "collapsed";

    /// `1,204 documents`.
    #[must_use]
    pub fn documents(count: &str) -> String {
        format!("{count} documents")
    }

    /// `1,204 keys`.
    #[must_use]
    pub fn keys(count: &str) -> String {
        format!("{count} keys")
    }
}

/// The entries of the menus of the tree.
pub mod menu {
    /// The button of the menu.
    pub const MORE_ACTIONS: &str = "More actions";
    /// **Move**.
    pub const MOVE: &str = "Move";
    /// **Open**.
    pub const OPEN: &str = "Open";
    /// **Pin**.
    pub const PIN: &str = "Pin";
    /// **Unpin**.
    pub const UNPIN: &str = "Unpin";
    /// **Create database…**.
    pub const CREATE_DATABASE: &str = "Create database…";
    /// **Create collection…**.
    pub const CREATE_COLLECTION: &str = "Create collection…";
    /// **New playground**.
    pub const NEW_PLAYGROUND: &str = "New playground";
    /// **Back up…**.
    pub const BACK_UP: &str = "Back up…";
    /// **Restore from backup…**.
    pub const RESTORE: &str = "Restore from backup…";
    /// **Schedule…**.
    pub const SCHEDULE: &str = "Schedule…";
    /// **Refresh**.
    pub const REFRESH: &str = "Refresh";
    /// **Collapse all**.
    pub const COLLAPSE_ALL: &str = "Collapse all";
    /// **Search documents…**.
    pub const SEARCH_DOCUMENTS: &str = "Search documents…";
    /// **Relationship diagram**.
    pub const RELATIONSHIP_DIAGRAM: &str = "Relationship diagram";
    /// **Manage users and roles**.
    pub const USERS_AND_ROLES: &str = "Manage users and roles";
    /// **Watch changes**.
    pub const WATCH_CHANGES: &str = "Watch changes";
    /// **Index advisor**.
    pub const INDEX_ADVISOR: &str = "Index advisor";
    /// **Compare structure with…**.
    pub const COMPARE_STRUCTURE: &str = "Compare structure with…";
    /// **Upload files to GridFS…**.
    pub const UPLOAD_FILES: &str = "Upload files to GridFS…";
    /// **Drop database…**.
    pub const DROP_DATABASE: &str = "Drop database…";
    /// **Insert document**.
    pub const INSERT_DOCUMENT: &str = "Insert document";
    /// **Indexes**.
    pub const INDEXES: &str = "Indexes";
    /// **Import documents…**.
    pub const IMPORT_DOCUMENTS: &str = "Import documents…";
    /// **Generate test documents…**.
    pub const GENERATE_DOCUMENTS: &str = "Generate test documents…";
    /// **Export collection…**.
    pub const EXPORT_COLLECTION: &str = "Export collection…";
    /// **Copy collection to…**.
    pub const COPY_COLLECTION: &str = "Copy collection to…";
    /// **Compare with…**.
    pub const COMPARE_WITH: &str = "Compare with…";
    /// **Rename collection…**.
    pub const RENAME_COLLECTION: &str = "Rename collection…";
    /// **Edit validation rules…**.
    pub const EDIT_VALIDATION: &str = "Edit validation rules…";
    /// **Drop…**.
    pub const DROP: &str = "Drop…";
    /// **Edit view definition…**.
    pub const EDIT_VIEW: &str = "Edit view definition…";
    /// **Open GridFS bucket**.
    pub const OPEN_BUCKET: &str = "Open GridFS bucket";
    /// **Delete GridFS bucket…**.
    pub const DELETE_BUCKET: &str = "Delete GridFS bucket…";
    /// **Open console**.
    pub const OPEN_CONSOLE: &str = "Open console";
    /// **Open keys**.
    pub const OPEN_KEYS: &str = "Open keys";
    /// **Open console here**.
    pub const OPEN_CONSOLE_HERE: &str = "Open console here";
    /// **New key…**.
    pub const NEW_KEY: &str = "New key…";
    /// **Import keys…**.
    pub const IMPORT_KEYS: &str = "Import keys…";
    /// **Export keys…**.
    pub const EXPORT_KEYS: &str = "Export keys…";
    /// **Delete keys by pattern…**.
    pub const DELETE_BY_PATTERN: &str = "Delete keys by pattern…";
    /// **Set color…**.
    pub const SET_COLOR: &str = "Set color…";
    /// **Exclude from searches**.
    pub const EXCLUDE_FROM_SEARCHES: &str = "Exclude from searches";
    /// **Include in searches**.
    pub const INCLUDE_IN_SEARCHES: &str = "Include in searches";
}

/// The commands of the area, as **Go to** lists them.
pub mod commands {
    /// `tree.refresh`.
    pub const REFRESH: &str = "Refresh the tree";
    /// `tree.filter`.
    pub const FILTER: &str = "Filter the tree";
    /// `tree.set-collection-color`.
    pub const SET_COLLECTION_COLOR: &str = "Set collection color…";
    /// `tree.set-database-color`.
    pub const SET_DATABASE_COLOR: &str = "Set database color…";
    /// `tree.exclude-from-searches`, to exclude.
    pub const EXCLUDE_FROM_SEARCHES: &str = "Exclude from searches";
    /// `tree.exclude-from-searches`, to include.
    pub const INCLUDE_IN_SEARCHES: &str = "Include in searches";
}

/// The lists of `tree.set-collection-color` and `tree.set-database-color`, and their steps.
pub mod colors {
    /// The placeholder of the list of a collection.
    pub const COLLECTION_PLACEHOLDER: &str = "Shown on its icon in the tree and on its tabs";
    /// The placeholder of the list of a MongoDB database.
    pub const DATABASE_PLACEHOLDER: &str =
        "Shown on its icon in the tree, and on its collections without a color of their own and their tabs";
    /// The placeholder of the list of a Redis database.
    pub const REDIS_DATABASE_PLACEHOLDER: &str = "Shown on its icon in the tree, and on its namespaces and its tabs";
    /// Why the plan cannot be undone.
    pub const CANNOT_UNDO: &str = "Choose the previous color again.";
    /// What a drop forgets: one color.
    pub const THE_COLOR: &str = "the color";
    /// What a drop forgets: several colors.
    pub const THE_COLORS: &str = "the colors";
    /// What a drop forgets: one exclusion.
    pub const THE_EXCLUSION: &str = "the exclusion from searches";
    /// What a drop forgets: several exclusions.
    pub const THE_EXCLUSIONS: &str = "the exclusions from searches";
    /// What a drop forgets: the formatting rules.
    pub const THE_FORMATTING_RULES: &str = "the formatting rules";

    /// The title of the list: `Color of orders`.
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Color of {name}")
    }

    /// The placeholder of the list of a collection of a database that has a color of its own.
    #[must_use]
    pub fn collection_instead_of(database: &str) -> String {
        format!("Shown on its icon in the tree and on its tabs, instead of the color of the database {database}")
    }

    /// `the GridFS bucket media.fs`.
    #[must_use]
    pub fn bucket(database: &str, bucket: &str) -> String {
        format!("the GridFS bucket {database}.{bucket}")
    }

    /// `the database shop`.
    #[must_use]
    pub fn database(database: &str) -> String {
        format!("the database {database}")
    }

    /// `set the color of shop.orders on Local to teal`.
    #[must_use]
    pub fn set(what: &str, connection: &str, color: &str) -> String {
        format!("set the color of {what} on {connection} to {color}")
    }

    /// `remove the color of shop.orders on Local`.
    #[must_use]
    pub fn remove(what: &str, connection: &str) -> String {
        format!("remove the color of {what} on {connection}")
    }

    /// What a drop forgets of what Datardo keeps: `forget the color of shop.orders`, `forget the colors and the
    /// exclusions from searches of shop and its collections`.
    #[must_use]
    pub fn forget(kept: &[&str], what: &str) -> String {
        let listed = match kept.split_last() {
            Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
            _ => kept.concat(),
        };
        format!("forget {listed} of {what}")
    }

    /// `shop and its collections`.
    #[must_use]
    pub fn database_and_collections(database: &str) -> String {
        format!("{database} and its collections")
    }
}

/// What a node excluded from searches shows (`tree.mongodb`), and the steps of `tree.exclude-from-searches`.
pub mod exclusions {
    /// After the name of a node with an entry of its own.
    pub const OWN: &str = "excluded";
    /// After the name of a node excluded through its database.
    pub const WITH_DATABASE: &str = "excluded with its database";
    /// Between what follows a name.
    pub const SEPARATOR: &str = " · ";
    /// The hover of a node with an entry of its own.
    pub const HOVER: &str = "Excluded from searches";

    /// The hover of a node excluded through its database.
    #[must_use]
    pub fn hover_with_database(database: &str) -> String {
        format!("Excluded from searches with the database {database}")
    }

    /// `the database archive`.
    #[must_use]
    pub fn database(database: &str) -> String {
        format!("the database {database}")
    }

    /// `the collection shop.logs`.
    #[must_use]
    pub fn collection(namespace: &str) -> String {
        format!("the collection {namespace}")
    }

    /// `the view shop.active`.
    #[must_use]
    pub fn view(namespace: &str) -> String {
        format!("the view {namespace}")
    }

    /// `the GridFS bucket media.fs`.
    #[must_use]
    pub fn bucket(database: &str, bucket: &str) -> String {
        format!("the GridFS bucket {database}.{bucket}")
    }

    /// `exclude from searches on Local: the database archive, the collection shop.logs`.
    #[must_use]
    pub fn exclude<T: AsRef<str>>(connection: &str, what: &[T]) -> String {
        format!("exclude from searches on {connection}: {}", joined(what))
    }

    /// `include in searches on Local: the database archive`.
    #[must_use]
    pub fn include<T: AsRef<str>>(connection: &str, what: &[T]) -> String {
        format!("include in searches on {connection}: {}", joined(what))
    }

    /// `exclude the connection Cache local from searches`.
    #[must_use]
    pub fn exclude_connection(connection: &str) -> String {
        format!("exclude the connection {connection} from searches")
    }

    /// `include the connection Cache local in searches`.
    #[must_use]
    pub fn include_connection(connection: &str) -> String {
        format!("include the connection {connection} in searches")
    }

    /// Why the plan cannot be undone, by what it does.
    pub mod cannot_undo {
        /// After **Exclude from searches**.
        pub const EXCLUDE: &str = "Include in searches puts it back.";
        /// After **Include in searches**.
        pub const INCLUDE: &str = "Exclude from searches puts it back.";
    }

    fn joined<T: AsRef<str>>(what: &[T]) -> String {
        what.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forget_lists_what_is_kept_as_english_does() {
        assert_eq!(colors::forget(&["the color"], "shop.orders"), "forget the color of shop.orders");
        assert_eq!(colors::forget(&[], "x"), "forget  of x");
        assert_eq!(
            colors::forget(&["the colors", "the exclusions from searches", "the formatting rules"], "shop"),
            "forget the colors, the exclusions from searches and the formatting rules of shop"
        );
    }
}
