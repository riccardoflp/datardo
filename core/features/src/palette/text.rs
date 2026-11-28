//! Ported from `src/features/palette/text.ts`
//! The text of the interface of Go to, word for word as its cards write it (R10.1).

/// *opened*
pub const OPENED: &str = "opened";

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
