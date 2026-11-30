//! Ported from `src/features/query/text.ts`
//! The text of the interface of the query area, word for word as its cards write it (R10.1).

use datardo_shared::js::{js_number_text, json_quoted, json_quoted_units};

/// The texts of `query.parse`.
pub mod parse {
    use super::{json_quoted, json_quoted_units};

    /// An empty text.
    pub const EMPTY: &str = "The text is empty.";
    /// A text that ends before its value does.
    pub const ENDS_EARLY: &str = "The text ends early.";
    /// A string that does not close on its line.
    pub const OPEN_STRING: &str = "The string is not closed on its line.";
    /// A regular expression that does not close on its line.
    pub const OPEN_REGEX: &str = "The regular expression is not closed on its line.";
    /// A comment that does not close.
    pub const OPEN_COMMENT: &str = "The comment is not closed.";
    /// An escape that is not one.
    pub const BAD_ESCAPE: &str = "Invalid escape in the string.";
    /// Arrays and objects nested too deeply.
    pub const TOO_DEEP: &str = "The value nests too deeply.";
    /// A text that is not an object where one is needed.
    pub const NOT_OBJECT: &str = "must be an object";

    /// A character that cannot be read here: `Unexpected "+".`
    #[must_use]
    pub fn unexpected(character: &str) -> String {
        format!("Unexpected {}.", json_quoted(character))
    }

    /// [`unexpected`] of a character given as UTF-16 code units, as JavaScript's `charAt` gives one (a half of a
    /// surrogate pair stays a half).
    #[must_use]
    pub fn unexpected_units(character: &[u16]) -> String {
        format!("Unexpected {}.", json_quoted_units(character))
    }

    /// A word that is not a name the reader knows.
    #[must_use]
    pub fn unknown_name(name: &str) -> String {
        format!("Unknown name: {name}.")
    }

    /// A helper given a wrong argument.
    #[must_use]
    pub fn bad_argument(helper: &str) -> String {
        format!("Wrong argument of {helper}.")
    }

    /// A date JavaScript cannot read.
    #[must_use]
    pub fn invalid_date(written: &str) -> String {
        format!("Invalid date: {}", json_quoted(written))
    }
}

/// The texts of the query bar.
pub mod bar {
    /// The name of the mode switch.
    pub const MODE: &str = "Query mode";
    /// The Find mode.
    pub const FIND: &str = "Find";
    /// The Aggregate mode.
    pub const AGGREGATE: &str = "Aggregate";
    /// The tooltip of Find.
    pub const FIND_TIP: &str = "Filter, sort and project documents";
    /// The tooltip of Aggregate.
    pub const AGGREGATE_TIP: &str = "Build an aggregation pipeline";
    /// The Filter field.
    pub const FILTER: &str = "Filter";
    /// The Sort field.
    pub const SORT: &str = "Sort";
    /// The Project field.
    pub const PROJECT: &str = "Project";
    /// The Skip field.
    pub const SKIP: &str = "Skip";
    /// The Limit field.
    pub const LIMIT: &str = "Limit";
    /// The placeholder of the filter.
    pub const FILTER_PLACEHOLDER: &str = "{ field: \"value\" }  —  or drag a cell / column here";
    /// The placeholder of the sort.
    pub const SORT_PLACEHOLDER: &str = "{ field: -1 }  —  or drag a column or a cell here";
    /// The placeholder of the projection.
    pub const PROJECT_PLACEHOLDER: &str = "{ field: 1 }  —  or drag a column or a cell here";
    /// The placeholder of the skip.
    pub const SKIP_PLACEHOLDER: &str = "0";
    /// The placeholder of the limit.
    pub const LIMIT_PLACEHOLDER: &str = "no limit";
    /// The Builder button.
    pub const BUILDER: &str = "Builder";
    /// Its tooltip.
    pub const BUILDER_TIP: &str = "Build the filter from fields, operators and values";
    /// The Queries button.
    pub const QUERIES: &str = "Queries";
    /// Its tooltip.
    pub const QUERIES_TIP: &str = "Recent and saved queries";
    /// The Explain button.
    pub const EXPLAIN: &str = "Explain";
    /// Its tooltip.
    pub const EXPLAIN_TIP: &str = "Show how MongoDB runs this query: index used, documents examined";
    /// The Code button.
    pub const CODE: &str = "Code";
    /// Its tooltip.
    pub const CODE_TIP: &str = "The query as code for mongosh, Node.js, Python, Java, C# or Go";
    /// The Update many button.
    pub const UPDATE_MANY: &str = "Update many…";
    /// Its tooltip.
    pub const UPDATE_MANY_TIP: &str = "Update every document matching the filter";
    /// The Delete many button.
    pub const DELETE_MANY: &str = "Delete many…";
    /// Its tooltip.
    pub const DELETE_MANY_TIP: &str = "Delete every document matching the filter";
    /// The Reset button.
    pub const RESET: &str = "Reset";
    /// Its tooltip.
    pub const RESET_TIP: &str = "Clear filter, sort and projection";
    /// The Find button.
    pub const RUN: &str = "Find";
    /// Its tooltip.
    pub const RUN_TIP: &str = "Run query (Ctrl+Enter)";
    /// Its accessible name.
    pub const RUN_NAME: &str = "Run query";
    /// The Cancel button.
    pub const CANCEL: &str = "Cancel";
    /// The Details button.
    pub const DETAILS: &str = "Details";
    /// The Run again button.
    pub const RUN_AGAIN: &str = "Run again";
}

/// The texts of `query.run`.
pub mod run {
    use super::js_number_text;

    /// A field that cannot be read.
    pub const SYNTAX: &str = "Invalid query syntax — check the highlighted field.";
    /// A skip that is not a whole number.
    pub const SKIP: &str = "Skip must be a whole number, 0 or more.";
    /// A limit that is not a whole number.
    pub const LIMIT: &str = "Limit must be a whole number, 1 or more, or empty.";
    /// A query the server stopped at the time limit of `datardo.query.timeLimitSeconds`, with its seconds.
    #[must_use]
    pub fn time_limit(seconds: f64) -> String {
        format!(
            "Stopped after {} seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query.",
            js_number_text(seconds)
        )
    }
    /// A query cancelled.
    pub const CANCELLED: &str = "Cancelled";
}

/// The texts of `query.find-options`.
pub mod find_options {
    /// A collation without a locale.
    pub const NEEDS_LOCALE: &str = "Collation needs a locale, e.g. { locale: \"en\", strength: 2 }";
    /// A hint in quotes that is not a name.
    pub const HINT: &str = "Hint must be the name of an index or its keys, e.g. { status: 1 }";
}

/// The texts of the count.
pub mod count {
    /// The tooltip of an estimated count.
    pub const ESTIMATED: &str = "Estimated: the count the collection keeps of itself. Click to count exactly.";
    /// A count being made.
    pub const PENDING: &str = "…";
    /// A count that failed.
    pub const FAILED: &str = "?";
}

/// The texts of the builder.
pub mod builder {
    /// The label and the tooltip of an operator of the builder.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct OperatorText {
        /// The label.
        pub label: &'static str,
        /// The tooltip.
        pub tip: &'static str,
    }

    /// `Match`.
    pub const MATCH: &str = "Match";
    /// `all`.
    pub const ALL: &str = "all";
    /// `any`.
    pub const ANY: &str = "any";
    /// `of these conditions`.
    pub const OF_THESE: &str = "of these conditions";
    /// The button that adds a condition.
    pub const ADD_CONDITION: &str = "Condition";
    /// Its tooltip.
    pub const ADD_CONDITION_TIP: &str = "Add a condition";
    /// The Clear button.
    pub const CLEAR: &str = "Clear";
    /// Its tooltip.
    pub const CLEAR_TIP: &str = "Remove every condition (and the filter)";
    /// The placeholder of a field.
    pub const FIELD_PLACEHOLDER: &str = "field";
    /// The placeholder of a value.
    pub const VALUE_PLACEHOLDER: &str = "Mario, 42, true, ISODate(\"2024-01-01\"), ObjectId(\"…\")";
    /// The placeholder of a list.
    pub const LIST_PLACEHOLDER: &str = "1, 2, 3  or  \"a\", \"b\"";
    /// The placeholder of a regular expression.
    pub const REGEX_PLACEHOLDER: &str = "/^mario/i";
    /// The placeholder of a size.
    pub const SIZE_PLACEHOLDER: &str = "3";
    /// The tooltip of the button that removes a condition.
    pub const REMOVE_TIP: &str = "Remove the condition";
    /// The note shown when the filter cannot be read.
    pub const SYNTAX_NOTE: &str = "The filter has a syntax error: fix it in the box above to edit it here.";
    /// The note shown when the rows cannot show the filter.
    pub const CANNOT_SHOW_NOTE: &str = "This filter uses operators the rows can't show ($elemMatch, $expr, nested $or…): edit it in the box above, or Clear to start over here.";

    /// A size that is not a whole number.
    #[must_use]
    pub fn size_error(field: &str) -> String {
        format!("{field}: size needs a whole number")
    }

    /// The operators of the builder.
    pub mod operators {
        use super::OperatorText;

        /// `=`.
        pub const EQ: OperatorText = OperatorText { label: "=", tip: "equals (an array field: contains the value)" };
        /// `≠`.
        pub const NE: OperatorText = OperatorText { label: "≠", tip: "not equal ($ne)" };
        /// `>`.
        pub const GT: OperatorText = OperatorText { label: ">", tip: "greater than ($gt)" };
        /// `≥`.
        pub const GTE: OperatorText = OperatorText { label: "≥", tip: "greater than or equal ($gte)" };
        /// `<`.
        pub const LT: OperatorText = OperatorText { label: "<", tip: "less than ($lt)" };
        /// `≤`.
        pub const LTE: OperatorText = OperatorText { label: "≤", tip: "less than or equal ($lte)" };
        /// `in`.
        pub const IN_: OperatorText = OperatorText { label: "in", tip: "one of the values ($in)" };
        /// `not in`.
        pub const NIN: OperatorText = OperatorText { label: "not in", tip: "none of the values ($nin)" };
        /// `matches`.
        pub const REGEX: OperatorText =
            OperatorText { label: "matches", tip: "matches the regular expression ($regex)" };
        /// `exists`.
        pub const EXISTS: OperatorText = OperatorText { label: "exists", tip: "the field is present ($exists: true)" };
        /// `missing`.
        pub const MISSING: OperatorText =
            OperatorText { label: "missing", tip: "the field is absent ($exists: false)" };
        /// `type`.
        pub const TYPE_: OperatorText = OperatorText { label: "type", tip: "the value has this BSON type ($type)" };
        /// `size`.
        pub const SIZE: OperatorText = OperatorText { label: "size", tip: "an array with this many elements ($size)" };
    }

    /// The accessible name of the field of a condition.
    #[must_use]
    pub fn field_name(row: usize) -> String {
        format!("Field of condition {row}")
    }

    /// The accessible name of the operator of a condition.
    #[must_use]
    pub fn operator_name(row: usize) -> String {
        format!("Operator of condition {row}")
    }

    /// The accessible name of the value of a condition.
    #[must_use]
    pub fn value_name(row: usize) -> String {
        format!("Value of condition {row}")
    }
}

/// The texts of dragging a cell or a column to the bar.
pub mod drag {
    /// `= equals`.
    pub const EQUALS: &str = "= equals";
    /// Its tooltip.
    pub const EQUALS_TIP: &str = "Match this exact value";
    /// `≠ not equal`.
    pub const NOT_EQUAL: &str = "≠ not equal";
    /// Its tooltip.
    pub const NOT_EQUAL_TIP: &str = "$ne";
    /// `≥ from`.
    pub const FROM: &str = "≥ from";
    /// Its tooltip.
    pub const FROM_TIP: &str = "$gte (combines with ≤ for a range)";
    /// `≤ to`.
    pub const TO: &str = "≤ to";
    /// Its tooltip.
    pub const TO_TIP: &str = "$lte (combines with ≥ for a range)";
    /// `∈ in`.
    pub const IN_: &str = "∈ in";
    /// Its tooltip.
    pub const IN_TIP: &str = "$in: any of these values";
    /// `exists`.
    pub const EXISTS: &str = "exists";
    /// Its tooltip.
    #[must_use]
    pub fn exists_tip(field: &str) -> String {
        format!("{field}: {{ $exists: true }}")
    }
    /// `missing`.
    pub const MISSING: &str = "missing";
    /// Its tooltip.
    #[must_use]
    pub fn missing_tip(field: &str) -> String {
        format!("{field}: {{ $exists: false }}")
    }
    /// `is null`.
    pub const IS_NULL: &str = "is null";
    /// Its tooltip.
    #[must_use]
    pub fn is_null_tip(field: &str) -> String {
        format!("{field}: null")
    }
    /// `▲ ascending`.
    pub const ASCENDING: &str = "▲ ascending";
    /// Its tooltip.
    #[must_use]
    pub fn ascending_tip(field: &str) -> String {
        format!("{field}: 1 (after the fields already in the sort)")
    }
    /// `▼ descending`.
    pub const DESCENDING: &str = "▼ descending";
    /// Its tooltip.
    #[must_use]
    pub fn descending_tip(field: &str) -> String {
        format!("{field}: -1 (after the fields already in the sort)")
    }
    /// `✕ remove`.
    pub const REMOVE: &str = "✕ remove";
    /// The tooltip of removing a field from the sort.
    #[must_use]
    pub fn remove_sort_tip(field: &str) -> String {
        format!("Remove {field} from the sort")
    }
    /// `include`.
    pub const INCLUDE: &str = "include";
    /// Its tooltip.
    #[must_use]
    pub fn include_tip(field: &str) -> String {
        format!("{field}: 1 (only the included fields are shown, and _id)")
    }
    /// `exclude`.
    pub const EXCLUDE: &str = "exclude";
    /// Its tooltip.
    #[must_use]
    pub fn exclude_tip(field: &str) -> String {
        format!("{field}: 0 (every field but the excluded ones is shown)")
    }
    /// The tooltip of removing a field from the projection.
    #[must_use]
    pub fn remove_projection_tip(field: &str) -> String {
        format!("Remove {field} from the projection")
    }
    /// What is added when the condition is on the same element of an array.
    #[must_use]
    pub fn same_element(array: &str) -> String {
        format!(" · same element of {array} ($elemMatch)")
    }
    /// A filter to fix first.
    pub const FIX_FILTER: &str = "Fix the filter before adding conditions by drag & drop:";
    /// A sort to fix first.
    pub const FIX_SORT: &str = "Fix the sort before adding fields by drag & drop:";
    /// A projection to fix first.
    pub const FIX_PROJECTION: &str = "Fix the projection before adding fields by drag & drop:";
}

/// The texts of the suggestions of the editor.
pub mod autocomplete {
    /// The name of the list.
    pub const LIST: &str = "Suggestions";
}

/// The texts of where the query is.
pub mod position {
    use super::js_number_text;

    /// At the right of the results.
    pub const TO_RIGHT: &str = "Query at the right of the results";
    /// Above the results.
    pub const TO_TOP: &str = "Query above the results";
    /// At the right, but the tab is too narrow.
    pub const TOO_NARROW: &str =
        "Query at the right of the results: the tab is too narrow, so it is above them for now";
    /// The tooltip of the splitter.
    pub const SPLITTER_TIP: &str = "Drag to resize the query (double-click: default width)";
    /// The accessible name of the splitter.
    pub const SPLITTER_NAME: &str = "Width of the query";
    /// The title of resizing.
    pub const RESIZE: &str = "Resize the query pane";
    /// The step that sets the position.
    #[must_use]
    pub fn set_position(position: &str) -> String {
        format!("set datardo.query.position to {position}")
    }
    /// The step that sets the width.
    #[must_use]
    pub fn set_width(width: f64) -> String {
        format!("set the width of the query pane to {} px", js_number_text(width))
    }
    /// Why nothing is recorded.
    pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";
}

/// The names of the commands of the query area.
pub mod commands {
    /// Focus the filter.
    pub const BAR: &str = "Focus filter";
    /// Switch to Find.
    pub const FIND: &str = "Switch to Find";
    /// Switch to Aggregate.
    pub const AGGREGATE: &str = "Switch to Aggregate";
    /// Run the query.
    pub const RUN: &str = "Run query";
    /// Reset the query.
    pub const RESET: &str = "Reset query";
    /// Show or hide the builder.
    pub const BUILDER: &str = "Show or hide the query builder";
    /// The query at the right.
    pub const POSITION_RIGHT: &str = "Query at the right of the results";
    /// The query above.
    pub const POSITION_TOP: &str = "Query above the results";
}
