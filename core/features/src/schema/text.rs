//! Ported from `src/features/schema/text.ts`
//! The text of the interface of the schema area, word for word as its cards write it (R10.1).

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

fn plural(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// The name of the section.
pub const SECTION: &str = "Schema";
/// The button that analyzes.
pub const ANALYZE: &str = "Analyze";
/// What the button says while it analyzes.
pub const ANALYZING: &str = "Analyzing…";

/// The line of the section.
pub mod line {
    use super::{group_thousands, plural};

    /// `Random sample of 1,000 out of 52,310 documents`.
    #[must_use]
    pub fn sample(analyzed: f64, out_of: f64) -> String {
        format!("Random sample of {} out of {}", group_thousands(analyzed), plural(out_of, "document", "documents"))
    }

    /// `All 4 documents`.
    #[must_use]
    pub fn all(analyzed: f64) -> String {
        format!("All {}", plural(analyzed, "document", "documents"))
    }

    /// `31 ms`.
    #[must_use]
    pub fn time(milliseconds: f64) -> String {
        format!("{} ms", group_thousands(milliseconds))
    }
}

/// The field of the size of the sample.
pub mod sample {
    /// Its label.
    pub const LABEL: &str = "Sample";
    /// Its hint.
    pub const HINT: &str = "Documents analyzed: a random sample when more match the filter";
}

/// The button of the validation rules.
pub const VALIDATION_RULES: &str = "Validation rules…";
/// The button that generates documents.
pub const GENERATE: &str = "Generate…";
/// The button that expands every field.
pub const EXPAND_ALL: &str = "Expand all";
/// The button that collapses every field.
pub const COLLAPSE_ALL: &str = "Collapse all";

/// The headers of the columns.
pub mod columns {
    /// The field.
    pub const FIELD: &str = "Field";
    /// Its presence.
    pub const PRESENT: &str = "Present";
    /// Its types.
    pub const TYPES: &str = "Types";
    /// Its values.
    pub const VALUES: &str = "Values";
}

/// What a field with more than 500 names shows.
pub const MORE_FIELDS: &str = "(500+ fields)";
/// What the section says when the documents had more than 500 names.
pub const TOO_MANY_FIELDS: &str = "Too many different fields: only the first 500 were analyzed.";

/// The hint of a presence.
pub mod present {
    use super::group_thousands;

    /// `In 995 of 1,000, missing in 5`.
    #[must_use]
    pub fn some(count: f64, of: f64) -> String {
        format!("In {} of {}, missing in {}", group_thousands(count), group_thousands(of), group_thousands(of - count))
    }

    /// `In all 1,000`.
    #[must_use]
    pub fn all(of: f64) -> String {
        format!("In all {}", group_thousands(of))
    }
}

/// The hint of a type chip.
#[must_use]
pub fn type_hint(path: &str, type_: &str) -> String {
    format!("Filter on {path} of type {type_}")
}

/// The hint of a range.
#[must_use]
pub fn range_hint(from: &str, to: &str, count: f64) -> String {
    format!("{from} – {to}: {}. Click to filter on this range.", group_thousands(count))
}

/// The hint of a value.
#[must_use]
pub fn value_hint(value: &str, count: f64, of: f64) -> String {
    format!("{value}: {} of {}. Click to filter on it.", group_thousands(count), group_thousands(of))
}

/// `+12 more`, `+990+ more` when some were not counted.
#[must_use]
pub fn more(count: f64, uncounted: bool) -> String {
    format!("+{}{} more", group_thousands(count), if uncounted { "+" } else { "" })
}

/// What precedes the example values of a type whose values are all distinct.
pub const ALL_DISTINCT: &str = "all distinct, e.g.";

/// The lengths of arrays: `2 elements`, `0–3 elements, avg 1.5`.
#[must_use]
pub fn lengths(smallest: f64, largest: f64, average: f64) -> String {
    if smallest == largest {
        plural(smallest, "element", "elements")
    } else {
        format!("{}–{} elements, avg {}", group_thousands(smallest), group_thousands(largest), js_number_text(average))
    }
}

/// `{ 3 fields }`.
#[must_use]
pub fn object_fields(count: f64) -> String {
    format!("{{ {} }}", plural(count, "field", "fields"))
}

/// The states of the section.
pub mod states {
    /// No documents.
    pub const NO_DOCUMENTS: &str = "No documents match the filter.";
    /// Cancelled.
    pub const CANCELLED: &str = "Cancelled";
    /// The button that runs it again.
    pub const RUN_AGAIN: &str = "Run again";
}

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
