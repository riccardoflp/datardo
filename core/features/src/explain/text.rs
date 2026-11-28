//! Ported from `src/features/explain/text.ts`
//! The text of the interface of the explain area, word for word as its cards write it (R10.1).

/// *Explain*
pub const SECTION: &str = "Explain";

/// The menu of the section bar that holds **Explain** (product.md, the section bar).
pub const MORE: &str = "More";

/// *The query failed while it was explained.*
pub const FAILED: &str = "The query failed while it was explained.";

/// *SHARD*
pub const SHARD: &str = "SHARD";

/// The texts of `refusals`.
pub mod refusals {
    /// *Invalid query syntax — check the highlighted field.*
    pub const INVALID_QUERY: &str = "Invalid query syntax — check the highlighted field.";

    /// *must be an object*
    pub const MUST_BE_OBJECT: &str = "must be an object";

    /// `A pipeline ending with ${stage} can't be explained here: select an earlier stage.`
    #[must_use]
    pub fn writes(stage: &str) -> String {
        format!("A pipeline ending with {stage} can't be explained here: select an earlier stage.")
    }
}

/// The texts of `show`.
pub mod show {
    /// `Show the Explain section of ${collection}`
    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the Explain section of {collection}")
    }

    /// `show the Explain section of ${collection}`
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("show the Explain section of {collection}")
    }
}

/// *Nothing is written to a deployment, so nothing is recorded.*
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// The texts of `commands`.
pub mod commands {
    /// *Explain*
    pub const SHOW: &str = "Explain";

    /// *Run explain*
    pub const RUN: &str = "Run explain";
}
