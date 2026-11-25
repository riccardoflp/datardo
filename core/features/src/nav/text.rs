//! Ported from `src/features/nav/text.ts`
//! The text of the interface of the nav area, word for word as its cards write it (R10.1).

/// The names of the pages of the app, as the scope bar and the rail write them.
pub const PAGE_TITLES: [(&str, &str); 5] = [
    ("home", "Home"),
    ("settings", "Settings"),
    ("log", "Log"),
    ("undo", "Undo history"),
    ("tasks", "Scheduled tasks"),
];

/// The name of a page of the app: its title, or its name with its first letter in upper case when it has none yet.
#[must_use]
pub fn page_title(page: &str) -> String {
    if let Some((_, title)) = PAGE_TITLES.iter().find(|(name, _)| *name == page) {
        return (*title).to_owned();
    }
    // `charAt(0)` of a character beyond the first plane is half of it, which `toUpperCase` leaves as it is.
    let mut characters = page.chars();
    match characters.next() {
        Some(first) if first.len_utf16() == 1 => {
            format!("{}{}", first.to_uppercase().collect::<String>(), characters.as_str())
        }
        _ => page.to_owned(),
    }
}

/// The texts of `rail`.
pub mod rail {
    /// *Rail*
    pub const LABEL: &str = "Rail";

    /// *Home*
    pub const HOME: &str = "Home";

    /// *Explorer*
    pub const EXPLORER: &str = "Explorer";

    /// *Search*
    pub const SEARCH: &str = "Search";

    /// *Undo history*
    pub const UNDO: &str = "Undo history";

    /// *Scheduled tasks*
    pub const TASKS: &str = "Scheduled tasks";

    /// *Settings*
    pub const SETTINGS: &str = "Settings";

    /// *Choose a connection first.*
    pub const SEARCH_NEEDS_CONNECTION: &str = "Choose a connection first.";
}

/// The texts of `islands`.
pub mod islands {
    /// *Explorer*
    pub const EXPLORER: &str = "Explorer";

    /// *Connection*
    pub const CONNECTION_ISLAND: &str = "Connection";

    /// *Tree*
    pub const TREE_ISLAND: &str = "Tree";

    /// *Main*
    pub const MAIN_ISLAND: &str = "Main";

    /// *Inspector*
    pub const INSPECTOR: &str = "Inspector";

    /// *Status line*
    pub const STATUS_LINE: &str = "Status line";

    /// *Resize explorer*
    pub const RESIZE_EXPLORER: &str = "Resize explorer";

    /// *Resize inspector*
    pub const RESIZE_INSPECTOR: &str = "Resize inspector";
}

/// The texts of `connection`.
pub mod connection {
    /// *No connections yet*
    pub const NO_CONNECTIONS_YET: &str = "No connections yet";

    /// *Add connection*
    pub const ADD_CONNECTION: &str = "Add connection";

    /// *Choose a connection*
    pub const CHOOSE_CONNECTION: &str = "Choose a connection";

    /// *Not connected*
    pub const NOT_CONNECTED: &str = "Not connected";

    /// *Connecting…*
    pub const CONNECTING: &str = "Connecting…";

    /// *Reconnecting…*
    pub const RECONNECTING: &str = "Reconnecting…";

    /// *Failed*
    pub const FAILED: &str = "Failed";

    /// *Connect*
    pub const CONNECT: &str = "Connect";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// *Retry*
    pub const RETRY: &str = "Retry";

    /// *Reconnect*
    pub const RECONNECT: &str = "Reconnect";

    /// *Edit*
    pub const EDIT: &str = "Edit";

    /// *Read-only*
    pub const READ_ONLY: &str = "Read-only";

    /// *Connection menu*
    pub const MENU: &str = "Connection menu";

    /// *Switch connection*
    pub const SWITCHER: &str = "Switch connection";
}

/// The texts of `engines`.
pub mod engines {
    /// *MongoDB*
    pub const MONGODB: &str = "MongoDB";

    /// *Redis*
    pub const REDIS: &str = "Redis";
}

/// The texts of `states`.
pub mod states {
    /// *not connected*
    pub const NOT_CONNECTED: &str = "not connected";

    /// *connecting…*
    pub const CONNECTING: &str = "connecting…";

    /// *connected*
    pub const CONNECTED: &str = "connected";

    /// *reconnecting…*
    pub const RECONNECTING: &str = "reconnecting…";

    /// *failed*
    pub const FAILED: &str = "failed";
}

/// The texts of `linked`.
pub mod linked {
    use datardo_shared::text_units::js_number_text;

    /// `Receives the writes of ${mongo} for redis-oplog.`
    #[must_use]
    pub fn receives(mongo: &str) -> String {
        format!("Receives the writes of {mongo} for redis-oplog.")
    }

    /// `Publishes its writes to ${redis}.`
    #[must_use]
    pub fn publishes(redis: &str) -> String {
        format!("Publishes its writes to {redis}.")
    }

    /// `and ${String(count)} more`
    #[must_use]
    pub fn more(count: f64) -> String {
        format!("and {} more", js_number_text(count))
    }
}

/// The texts of `switcher`.
pub mod switcher {
    /// *Filter connections*
    pub const FILTER: &str = "Filter connections";

    /// *No connections yet.*
    pub const NONE: &str = "No connections yet.";

    /// `No connection matches "${typed}".`
    #[must_use]
    pub fn no_match(typed: &str) -> String {
        format!("No connection matches \"{typed}\".")
    }

    /// *Switch connection*
    pub const QUESTION: &str = "Switch connection";

    /// *Switch*
    pub const BUTTON: &str = "Switch";

    /// *Connection*
    pub const WHICH: &str = "Connection";
}

/// The texts of `tree`.
pub mod tree {
    /// *Pinned*
    pub const PINNED: &str = "Pinned";

    /// *Your databases and keys will be listed here.*
    pub const NO_CONNECTION_SAVED: &str = "Your databases and keys will be listed here.";

    /// *Choose a connection to see what it holds.*
    pub const NO_CONNECTION_CURRENT: &str = "Choose a connection to see what it holds.";

    /// *No longer exists.*
    pub const GONE: &str = "No longer exists.";
}

/// The texts of `scopeBar`.
pub mod scope_bar {
    /// *Scope bar*
    pub const LABEL: &str = "Scope bar";

    /// *Back*
    pub const BACK: &str = "Back";

    /// *Forward*
    pub const FORWARD: &str = "Forward";

    /// *Copy path*
    pub const COPY_PATH: &str = "Copy path";

    /// *Pin*
    pub const PIN: &str = "Pin";

    /// *Unpin*
    pub const UNPIN: &str = "Unpin";

    /// *Open on another connection*
    pub const OPEN_ON_ANOTHER: &str = "Open on another connection";

    /// *Path*
    pub const PATH: &str = "Path";

    /// *Hidden segments*
    pub const HIDDEN: &str = "Hidden segments";
}

/// The texts of `pin`.
pub mod pin {
    use datardo_shared::text_units::js_number_text;

    /// `${connection} already has ${String(limit)} pinned items. Unpin one first.`
    #[must_use]
    pub fn too_many(connection: &str, limit: f64) -> String {
        format!("{connection} already has {} pinned items. Unpin one first.", js_number_text(limit))
    }

    /// *Move up*
    pub const MOVE_UP: &str = "Move up";

    /// *Move down*
    pub const MOVE_DOWN: &str = "Move down";
}

/// The texts of `copyPath`.
pub mod copy_path {
    /// `Copied ${text}`
    #[must_use]
    pub fn copied(text: &str) -> String {
        format!("Copied {text}")
    }
}

/// The texts of `another`.
pub mod another {
    /// *Open on which connection?*
    pub const QUESTION: &str = "Open on which connection?";

    /// *Open*
    pub const BUTTON: &str = "Open";

    /// `No other ${engine} connection.`
    #[must_use]
    pub fn no_other(engine: &str) -> String {
        format!("No other {engine} connection.")
    }

    /// `${connection} has no database ${database}.`
    #[must_use]
    pub fn no_database(connection: &str, database: &str) -> String {
        format!("{connection} has no database {database}.")
    }

    /// `${connection} has no collection ${collection} in ${database}.`
    #[must_use]
    pub fn no_collection(connection: &str, collection: &str, database: &str) -> String {
        format!("{connection} has no collection {collection} in {database}.")
    }

    /// `${connection} has no key ${key} in ${database}.`
    #[must_use]
    pub fn no_key(connection: &str, key: &str, database: &str) -> String {
        format!("{connection} has no key {key} in {database}.")
    }
}

/// The texts of `inspector`.
pub mod inspector {
    use datardo_shared::text_units::js_number_text;

    /// *Hide inspector*
    pub const HIDE: &str = "Hide inspector";

    /// *Selection*
    pub const SELECTION: &str = "Selection";

    /// *Formatting*
    pub const FORMATTING: &str = "Formatting";

    /// *Views of the inspector*
    pub const VIEWS: &str = "Views of the inspector";

    /// *Nothing selected*
    pub const NOTHING_SELECTED: &str = "Nothing selected";

    /// `${String(count)} selected`
    #[must_use]
    pub fn selected(count: f64) -> String {
        format!("{} selected", js_number_text(count))
    }

    /// *Retry*
    pub const RETRY: &str = "Retry";

    /// *Loading*
    pub const LOADING: &str = "Loading";
}

/// The texts of `statusLine`.
pub mod status_line {
    use datardo_shared::text_units::js_number_text;

    /// *No connection*
    pub const NO_CONNECTION: &str = "No connection";

    /// `${String(count)} running`
    #[must_use]
    pub fn running(count: f64) -> String {
        format!("{} running", js_number_text(count))
    }

    /// `${String(count)} ${count === 1 ? 'task' : 'tasks'} running`
    #[must_use]
    pub fn tasks_running(count: f64) -> String {
        format!("{} {} running", js_number_text(count), if count == 1.0 { "task" } else { "tasks" })
    }

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// `Datardo sends no writes through ${connection}.`
    #[must_use]
    pub fn read_only_tip(connection: &str) -> String {
        format!("Datardo sends no writes through {connection}.")
    }

    /// *Reset zoom*
    pub const ZOOM_RESET: &str = "Reset zoom";
}

/// The texts of `ping`.
pub mod ping {
    /// *no answer*
    pub const NO_ANSWER: &str = "no answer";
}

/// The texts of `commands`.
pub mod commands {
    /// *Show or hide the explorer*
    pub const TOGGLE_EXPLORER: &str = "Show or hide the explorer";

    /// *Show explorer*
    pub const SHOW_EXPLORER: &str = "Show explorer";

    /// *Hide explorer*
    pub const HIDE_EXPLORER: &str = "Hide explorer";

    /// *Show or hide the inspector island*
    pub const TOGGLE_INSPECTOR: &str = "Show or hide the inspector island";

    /// *Show inspector*
    pub const SHOW_INSPECTOR: &str = "Show inspector";

    /// *Hide inspector*
    pub const HIDE_INSPECTOR: &str = "Hide inspector";

    /// *Formatting rules*
    pub const FORMATTING_RULES: &str = "Formatting rules";

    /// *Inspect the selection*
    pub const INSPECT_SELECTION: &str = "Inspect the selection";

    /// *Reset island widths*
    pub const RESET_WIDTHS: &str = "Reset island widths";

    /// *Focus next island*
    pub const FOCUS_NEXT: &str = "Focus next island";

    /// *Focus previous island*
    pub const FOCUS_PREVIOUS: &str = "Focus previous island";

    /// *Back*
    pub const BACK: &str = "Back";

    /// *Forward*
    pub const FORWARD: &str = "Forward";

    /// *Switch connection…*
    pub const SWITCH_CONNECTION: &str = "Switch connection…";

    /// *Pin*
    pub const PIN: &str = "Pin";

    /// *Copy path*
    pub const COPY_PATH: &str = "Copy path";

    /// *Open on another connection…*
    pub const OPEN_ON_ANOTHER: &str = "Open on another connection…";
}
