//! Ported from `src/features/schema/text.ts`
//! The text of the interface of the schema area, word for word as its cards write it (R10.1).

/// The name of the section.
pub const SECTION: &str = "Schema";

/// The refusals of the area.
pub mod refusals {
    /// The filter does not parse.
    pub const INVALID_FILTER: &str = "Invalid query syntax — check the highlighted field.";
    /// The filter is not an object.
    pub const MUST_BE_OBJECT: &str = "must be an object";

    /// A condition cannot be added to a filter that is wrong.
    #[must_use]
    pub fn fix_filter(reason: &str) -> String {
        format!("Fix the filter before adding conditions by drag & drop: {reason}")
    }
}

/// Adding a condition to the filter.
pub mod filter {
    /// The plan's title.
    pub const TITLE: &str = "Add a condition to the filter";

    /// The step.
    #[must_use]
    pub fn step(condition: &str, collection: &str) -> String {
        format!("add {condition} to the filter of {collection}")
    }

    /// Why nothing is recorded.
    pub const TAB_ONLY: &str = "It changes the filter of the tab, not a deployment, so nothing is recorded.";
}

/// Showing the section.
pub mod show {
    /// The plan's title.
    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the Schema section of {collection}")
    }

    /// The step.
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("show the Schema section of {collection}")
    }
}

/// Why nothing is recorded.
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// The commands of the palette.
pub mod commands {
    /// Shows the section.
    pub const SHOW: &str = "Schema";
    /// Analyzes a sample.
    pub const SAMPLE: &str = "Analyze schema";
}
