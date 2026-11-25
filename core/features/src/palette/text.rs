//! Ported from `src/features/palette/text.ts`
//! The text of the interface of Go to, word for word as its cards write it (R10.1).

use datardo_shared::text_units::js_number_text;

/// The texts of `field`.
pub mod field {
    /// *Go to*
    pub const LABEL: &str = "Go to";

    /// *Go to*
    pub const PLACEHOLDER: &str = "Go to";

    /// *Results*
    pub const LIST: &str = "Results";
}

/// The texts of `headings`.
pub mod headings {
    /// *Recent*
    pub const RECENT: &str = "Recent";

    /// `Keys of ${connection} · ${database}`
    #[must_use]
    pub fn keys_of(connection: &str, database: &str) -> String {
        format!("Keys of {connection} · {database}")
    }
}

/// The line that names the prefixes, each with its source: `(prefix, source)`.
pub const PREFIXES: [(&str, &str); 7] = [
    (">", "commands"),
    ("@", "connections"),
    ("#", "collections"),
    (":", "keys"),
    ("/", "pages"),
    ("?", "saved queries"),
    ("=", "open tabs"),
];

/// *Type to find a collection, a key, a page, a connection, a saved query or a command.*
pub const FIRST_USE: &str = "Type to find a collection, a key, a page, a connection, a saved query or a command.";

/// `Nothing matches "${typed}".`
#[must_use]
pub fn nothing_matches(typed: &str) -> String {
    format!("Nothing matches \"{typed}\".")
}

/// *Type part of a key's name.*
pub const TYPE_KEY_NAME: &str = "Type part of a key's name.";

/// `${connection} has more than 10,000 collections. Use the tree to reach the others.`
#[must_use]
pub fn too_many_collections(connection: &str) -> String {
    format!("{connection} has more than 10,000 collections. Use the tree to reach the others.")
}

/// The texts of `keys`.
pub mod keys {
    /// *Looking for keys…*
    pub const LOOKING: &str = "Looking for keys…";

    /// `No key of ${database} holds "${typed}".`
    #[must_use]
    pub fn none(database: &str, typed: &str) -> String {
        format!("No key of {database} holds \"{typed}\".")
    }

    /// `Looked at about ${count} keys of ${database}.`
    #[must_use]
    pub fn stopped(count: &str, database: &str) -> String {
        format!("Looked at about {count} keys of {database}.")
    }

    /// *Scan all in Keys*
    pub const SCAN_ALL: &str = "Scan all in Keys";

    /// `Keys could not be read: ${error}`
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Keys could not be read: {error}")
    }
}

/// The texts of `kinds`.
pub mod kinds {
    /// *tab*
    pub const TAB: &str = "tab";

    /// *collection*
    pub const COLLECTION: &str = "collection";

    /// *view*
    pub const VIEW: &str = "view";

    /// *GridFS bucket*
    pub const BUCKET: &str = "GridFS bucket";

    /// *key*
    pub const KEY: &str = "key";

    /// *page*
    pub const PAGE: &str = "page";

    /// *connection*
    pub const CONNECTION: &str = "connection";

    /// *saved query*
    pub const SAVED_QUERY: &str = "saved query";

    /// *command*
    pub const COMMAND: &str = "command";
}

/// *opened*
pub const OPENED: &str = "opened";

/// What a screen reader is told of the list.
#[must_use]
pub fn results(count: f64) -> String {
    format!("{} {}", js_number_text(count), if count == 1.0 { "result" } else { "results" })
}

/// *Datardo*
pub const APP_CONTEXT: &str = "Datardo";

/// The texts of `commands`.
pub mod commands {
    /// *Go to…*
    pub const OPEN: &str = "Go to…";

    /// *Show all commands*
    pub const OPEN_COMMANDS: &str = "Show all commands";

    /// *Show open tabs*
    pub const OPEN_TABS: &str = "Show open tabs";
}

/// The texts of `plans`.
pub mod plans {
    /// *Go to*
    pub const OPEN: &str = "Go to";

    /// title
    #[must_use]
    pub fn run_command(title: &str) -> String {
        title.to_owned()
    }

    /// *Open*
    pub const OPEN_RESULT: &str = "Open";

    /// *Remember a recent place*
    pub const REMEMBER_PLACE: &str = "Remember a recent place";
}

/// The texts of `steps`.
pub mod steps {
    /// *open Go to*
    pub const OPEN_GO_TO: &str = "open Go to";

    /// `run the command ${title}`
    #[must_use]
    pub fn run_command(title: &str) -> String {
        format!("run the command {title}")
    }
}

/// The pages of the app Go to finds, and the pages of a connection, as **Pages of** lists them (`tree.pages`).
pub mod pages {
    /// *Home*
    pub const HOME: &str = "Home";

    /// *Settings*
    pub const SETTINGS: &str = "Settings";

    /// *Undo history*
    pub const UNDO: &str = "Undo history";

    /// *Scheduled tasks*
    pub const TASKS: &str = "Scheduled tasks";

    /// *Log*
    pub const LOG: &str = "Log";

    /// *Overview*
    pub const OVERVIEW: &str = "Overview";

    /// *Monitor*
    pub const MONITOR: &str = "Monitor";

    /// *Users and roles*
    pub const USERS: &str = "Users and roles";

    /// *Index advisor*
    pub const ADVISOR: &str = "Index advisor";

    /// *Search documents*
    pub const SEARCH: &str = "Search documents";

    /// *Watch changes*
    pub const WATCH: &str = "Watch changes";

    /// *Playground*
    pub const PLAYGROUND: &str = "Playground";

    /// *Server*
    pub const SERVER: &str = "Server";

    /// *Console*
    pub const CONSOLE: &str = "Console";

    /// *Pub/Sub*
    pub const PUBSUB: &str = "Pub/Sub";
}

/// The texts of `engines`.
pub mod engines {
    /// *MongoDB*
    pub const MONGODB: &str = "MongoDB";

    /// *Redis*
    pub const REDIS: &str = "Redis";
}
