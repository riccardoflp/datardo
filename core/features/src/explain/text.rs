//! Ported from `src/features/explain/text.ts`
//! The text of the interface of the explain area, word for word as its cards write it (R10.1).

use super::types::ExplainKind;
use datardo_shared::text_units::group_thousands;

/// `3 rejected plans`, `1 field`: the count with its thousands grouped, and the word for one or for many.
fn plural(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// *Explain*
pub const SECTION: &str = "Explain";

/// The menu of the section bar that holds **Explain** (product.md, the section bar).
pub const MORE: &str = "More";

/// `Explain · find`, `Explain · pipeline`.
#[must_use]
pub fn title(kind: ExplainKind) -> String {
    format!("Explain · {}", kind.as_str())
}

/// *Raw*
pub const RAW: &str = "Raw";

/// *Summary*
pub const SUMMARY: &str = "Summary";

/// *Running explain…*
pub const RUNNING: &str = "Running explain…";

/// *The query failed while it was explained.*
pub const FAILED: &str = "The query failed while it was explained.";

/// *Cancelled*
pub const CANCELLED: &str = "Cancelled";

/// *Run again*
pub const RUN_AGAIN: &str = "Run again";

/// The texts of `verdict`.
pub mod verdict {
    use crate::explain::text::plural;

    /// *COLLSCAN*
    pub const COLLSCAN: &str = "COLLSCAN";

    /// *Every document of the collection is read: no index is used for the filter*
    pub const COLLSCAN_HINT: &str = "Every document of the collection is read: no index is used for the filter";

    /// `index ${name}`
    #[must_use]
    pub fn index(name: &str) -> String {
        format!("index {name}")
    }

    /// *in-memory sort*
    pub const IN_MEMORY_SORT: &str = "in-memory sort";

    /// *No index provides the sort order: results are sorted in memory (limited to 100 MB unless spilling to disk)*
    pub const IN_MEMORY_SORT_HINT: &str =
        "No index provides the sort order: results are sorted in memory (limited to 100 MB unless spilling to disk)";

    /// plural(count, 'rejected plan', 'rejected plans')
    #[must_use]
    pub fn rejected_plans(count: f64) -> String {
        plural(count, "rejected plan", "rejected plans")
    }
}

/// The texts of `numbers`.
pub mod numbers {
    use datardo_shared::text_units::group_thousands;

    /// *returned*
    pub const RETURNED: &str = "returned";

    /// *keys examined*
    pub const KEYS_EXAMINED: &str = "keys examined";

    /// *documents examined*
    pub const DOCS_EXAMINED: &str = "documents examined";

    /// *time*
    pub const TIME: &str = "time";

    /// `${groupThousands(value)} ms`
    #[must_use]
    pub fn milliseconds(value: f64) -> String {
        format!("{} ms", group_thousands(value))
    }
}

/// The texts of `note`.
pub mod note {
    use datardo_shared::text_units::group_thousands;

    /// `${groupThousands(ratio)} documents examined for each one returned.`
    #[must_use]
    pub fn per_returned(ratio: f64) -> String {
        format!("{} documents examined for each one returned.", group_thousands(ratio))
    }

    /// `${groupThousands(examined)} documents examined, none returned.`
    #[must_use]
    pub fn none_returned(examined: f64) -> String {
        format!("{} documents examined, none returned.", group_thousands(examined))
    }
}

/// The texts of `suggestion`.
pub mod suggestion {
    /// *Suggested index:*
    pub const LABEL: &str = "Suggested index:";

    /// *Equality fields first, then the sort, then range fields (ESR rule)*
    pub const HINT: &str = "Equality fields first, then the sort, then range fields (ESR rule)";

    /// *Create…*
    pub const CREATE: &str = "Create…";

    /// *Open the index dialog with this index ready to create*
    pub const CREATE_HINT: &str = "Open the index dialog with this index ready to create";
}

/// *Winning plan*
pub const WINNING_PLAN: &str = "Winning plan";

/// *Pipeline stages after the query*
pub const STAGES_AFTER_QUERY: &str = "Pipeline stages after the query";

/// The texts of `counts`.
pub mod counts {
    use datardo_shared::text_units::group_thousands;

    /// `${groupThousands(value)} out`
    #[must_use]
    pub fn out(value: f64) -> String {
        format!("{} out", group_thousands(value))
    }

    /// `${groupThousands(value)} keys`
    #[must_use]
    pub fn keys(value: f64) -> String {
        format!("{} keys", group_thousands(value))
    }

    /// `${groupThousands(value)} docs`
    #[must_use]
    pub fn docs(value: f64) -> String {
        format!("{} docs", group_thousands(value))
    }

    /// `~${groupThousands(value)} ms`
    #[must_use]
    pub fn about(value: f64) -> String {
        format!("~{} ms", group_thousands(value))
    }
}

/// *SHARD*
pub const SHARD: &str = "SHARD";

/// The texts of `rawSize`.
pub mod raw_size {
    use crate::explain::text::plural;

    /// plural(count, 'field', 'fields')
    #[must_use]
    pub fn fields(count: f64) -> String {
        plural(count, "field", "fields")
    }

    /// plural(count, 'item', 'items')
    #[must_use]
    pub fn items(count: f64) -> String {
        plural(count, "item", "items")
    }
}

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
