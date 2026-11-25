//! Ported from `src/features/home/text.ts`
//! The text of the interface of the Home page, word for word as its cards write it (R10.1).

/// *Home*
pub const TITLE: &str = "Home";

/// The texts of `welcome`.
pub mod welcome {
    /// *Welcome to Datardo*
    pub const TITLE: &str = "Welcome to Datardo";

    /// *A client for MongoDB and Redis. Add a connection to begin.*
    pub const LINE: &str = "A client for MongoDB and Redis. Add a connection to begin.";
}

/// *Add connection*
pub const ADD_CONNECTION: &str = "Add connection";

/// *Import connections…*
pub const IMPORT_CONNECTIONS: &str = "Import connections…";

/// *Export connections…*
pub const EXPORT_CONNECTIONS: &str = "Export connections…";

/// *More*
pub const MORE: &str = "More";

/// The texts of `filter`.
pub mod filter {
    use datardo_shared::text_units::js_number_text;

    /// *Filter connections*
    pub const PLACEHOLDER: &str = "Filter connections";

    /// *Filter connections*
    pub const LABEL: &str = "Filter connections";

    /// *Engines*
    pub const ENGINES: &str = "Engines";

    /// The texts of `engine`.
    pub mod engine {
        /// *All*
        pub const ALL: &str = "All";

        /// *MongoDB*
        pub const MONGODB: &str = "MongoDB";

        /// *Redis*
        pub const REDIS: &str = "Redis";
    }

    /// `${engine} ${String(count)}`
    #[must_use]
    pub fn count(engine: &str, count: f64) -> String {
        format!("{engine} {}", js_number_text(count))
    }

    /// `No connection matches "${typed}".`
    #[must_use]
    pub fn no_match(typed: &str) -> String {
        format!("No connection matches \"{typed}\".")
    }

    /// *Clear filter*
    pub const CLEAR: &str = "Clear filter";
}

/// The texts of `jumpBackIn`.
pub mod jump_back_in {
    /// *Jump back in*
    pub const HEADING: &str = "Jump back in";

    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// *Remove from Jump back in*
    pub const REMOVE: &str = "Remove from Jump back in";

    /// `Menu of ${title}`
    #[must_use]
    pub fn menu(title: &str) -> String {
        format!("Menu of {title}")
    }
}

/// The texts of `connections`.
pub mod connections {
    use datardo_shared::text_units::js_number_text;

    /// *Connections*
    pub const HEADING: &str = "Connections";

    /// `${name} ${String(count)}`
    #[must_use]
    pub fn folder(name: &str, count: f64) -> String {
        format!("{name} {}", js_number_text(count))
    }

    /// `Menu of the folder ${name}`
    #[must_use]
    pub fn folder_menu(name: &str) -> String {
        format!("Menu of the folder {name}")
    }
}

/// The texts of `card`.
pub mod card {
    /// The texts of `engines`.
    pub mod engines {
        /// *MongoDB*
        pub const MONGODB: &str = "MongoDB";

        /// *Redis*
        pub const REDIS: &str = "Redis";
    }

    /// `${engine} ${version}`
    #[must_use]
    pub fn version(engine: &str, version: &str) -> String {
        format!("{engine} {version}")
    }

    /// The texts of `marks`.
    pub mod marks {
        /// *Read-only*
        pub const READ_ONLY: &str = "Read-only";

        /// *SSH*
        pub const SSH: &str = "SSH";

        /// *redis-oplog*
        pub const OPLOG: &str = "redis-oplog";

        /// *Excluded from searches*
        pub const EXCLUDED: &str = "Excluded from searches";
    }

    /// The texts of `states`.
    pub mod states {
        /// *Connecting…*
        pub const CONNECTING: &str = "Connecting…";

        /// *Connected*
        pub const CONNECTED: &str = "Connected";

        /// *Reconnecting…*
        pub const RECONNECTING: &str = "Reconnecting…";

        /// *Failed*
        pub const FAILED: &str = "Failed";
    }

    /// *Connect*
    pub const CONNECT: &str = "Connect";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// *Go to*
    pub const GO_TO: &str = "Go to";

    /// `Menu of ${name}`
    #[must_use]
    pub fn menu(name: &str) -> String {
        format!("Menu of {name}")
    }
}

/// The texts of `plans`.
pub mod plans {
    /// *Home*
    pub const SHOW: &str = "Home";

    /// *Remove from Jump back in*
    pub const FORGET: &str = "Remove from Jump back in";

    /// *Clear Jump back in*
    pub const CLEAR: &str = "Clear Jump back in";

    /// *Filter connections by engine*
    pub const ENGINE: &str = "Filter connections by engine";

    /// `Collapse ${folder}`
    #[must_use]
    pub fn collapse(folder: &str) -> String {
        format!("Collapse {folder}")
    }

    /// `Expand ${folder}`
    #[must_use]
    pub fn expand(folder: &str) -> String {
        format!("Expand {folder}")
    }
}

/// The texts of `steps`.
pub mod steps {
    /// `forget ${name} as a recent place`
    #[must_use]
    pub fn forget(name: &str) -> String {
        format!("forget {name} as a recent place")
    }

    /// *forget every recent place*
    pub const FORGET_ALL: &str = "forget every recent place";

    /// `show the connections of ${engine} on Home`
    #[must_use]
    pub fn engine(engine: &str) -> String {
        format!("show the connections of {engine} on Home")
    }

    /// `collapse the folder ${folder} on Home`
    #[must_use]
    pub fn collapse(folder: &str) -> String {
        format!("collapse the folder {folder} on Home")
    }

    /// `expand the folder ${folder} on Home`
    #[must_use]
    pub fn expand(folder: &str) -> String {
        format!("expand the folder {folder} on Home")
    }
}

/// The texts of `commands`.
pub mod commands {
    /// *Home*
    pub const SHOW: &str = "Home";
}
