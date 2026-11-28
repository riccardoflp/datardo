//! Ported from `src/features/home/text.ts`
//! The text of the interface of the Home page, word for word as its cards write it (R10.1).

/// *Home*
pub const TITLE: &str = "Home";

/// The texts of `filter`.
pub mod filter {
    use datardo_shared::js::js_number_text;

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
}

/// The texts of `card`.
pub mod card {

    /// `${engine} ${version}`
    #[must_use]
    pub fn version(engine: &str, version: &str) -> String {
        format!("{engine} {version}")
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
