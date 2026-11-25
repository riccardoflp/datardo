//! Ported from `src/features/table/text.ts`
//! The text of the interface of the table area, word for word as its cards write it (R10.1).

/// The texts of `rows`.
pub mod rows {
    use datardo_shared::text_units::js_number_text;

    /// *Inspect document*
    pub const INSPECT: &str = "Inspect document";

    /// `${key} is not a sub-document here`
    #[must_use]
    pub fn not_subdocument(key: &str) -> String {
        format!("{key} is not a sub-document here")
    }

    /// `${key} is not an array of sub-documents here`
    #[must_use]
    pub fn not_array(key: &str) -> String {
        format!("{key} is not an array of sub-documents here")
    }

    /// `This element of ${key} is not a sub-document`
    #[must_use]
    pub fn not_subdocument_element(key: &str) -> String {
        format!("This element of {key} is not a sub-document")
    }

    /// `… ${String(count)} more elements — open the document to see all`
    #[must_use]
    pub fn more(count: f64) -> String {
        format!("… {} more elements — open the document to see all", js_number_text(count))
    }
}

/// Why a condition of a formatting rule cannot be used (`table.match`, `table.format-table`).
pub mod match_ {
    /// *The condition must be a document: { field: value }.*
    pub const NOT_DOCUMENT: &str = "The condition must be a document: { field: value }.";

    /// `${operator} is not supported in a formatting rule.`
    #[must_use]
    pub fn unsupported(operator: &str) -> String {
        format!("{operator} is not supported in a formatting rule.")
    }

    /// `Unknown operator ${operator}.`
    #[must_use]
    pub fn unknown(operator: &str) -> String {
        format!("Unknown operator {operator}.")
    }

    /// `${operator} needs an array.`
    #[must_use]
    pub fn needs_array(operator: &str) -> String {
        format!("{operator} needs an array.")
    }

    /// `${operator} can't contain an operator.`
    #[must_use]
    pub fn no_operator_in(operator: &str) -> String {
        format!("{operator} can't contain an operator.")
    }

    /// *$size needs a whole number.*
    pub const SIZE: &str = "$size needs a whole number.";

    /// *$mod needs an array of two numbers: [ divisor, remainder ].*
    pub const MOD: &str = "$mod needs an array of two numbers: [ divisor, remainder ].";

    /// *$mod: the divisor can not be 0.*
    pub const MOD_ZERO: &str = "$mod: the divisor can not be 0.";

    /// `$type: unknown type ${written}.`
    #[must_use]
    pub fn unknown_type(written: &str) -> String {
        format!("$type: unknown type {written}.")
    }

    /// *$type needs at least one type.*
    pub const NO_TYPE: &str = "$type needs at least one type.";

    /// *$options needs $regex.*
    pub const OPTIONS_WITHOUT_REGEX: &str = "$options needs $regex.";

    /// *$options must be a string.*
    pub const OPTIONS_TEXT: &str = "$options must be a string.";

    /// *$regex needs a string or a regular expression.*
    pub const REGEX_OPERAND: &str = "$regex needs a string or a regular expression.";

    /// *$elemMatch needs a document.*
    pub const ELEM_MATCH: &str = "$elemMatch needs a document.";

    /// *$not needs an operator such as { $gt: 1 } or a regular expression.*
    pub const NOT: &str = "$not needs an operator such as { $gt: 1 } or a regular expression.";

    /// `${operator} needs a non-empty array of conditions.`
    #[must_use]
    pub fn logic(operator: &str) -> String {
        format!("{operator} needs a non-empty array of conditions.")
    }

    /// `The conditions of ${operator} must be documents.`
    #[must_use]
    pub fn logic_documents(operator: &str) -> String {
        format!("The conditions of {operator} must be documents.")
    }

    /// `${operator} goes at the top of the condition or inside $elemMatch, not on a field.`
    #[must_use]
    pub fn logic_on_field(operator: &str) -> String {
        format!("{operator} goes at the top of the condition or inside $elemMatch, not on a field.")
    }

    /// `${operator} can't compare with a regular expression.`
    #[must_use]
    pub fn compare_regex(operator: &str) -> String {
        format!("{operator} can't compare with a regular expression.")
    }

    /// `Invalid regular expression /${pattern}/: ${reason}`
    #[must_use]
    pub fn bad_regex(pattern: &str, reason: &str) -> String {
        format!("Invalid regular expression /{pattern}/: {reason}")
    }

    /// *Type a condition, such as { status: "failed" }.*
    pub const EMPTY: &str = "Type a condition, such as { status: \"failed\" }.";

    /// `Invalid syntax: ${message}`
    #[must_use]
    pub fn syntax(message: &str) -> String {
        format!("Invalid syntax: {message}")
    }
}
pub use super::parts::formatting_text::{
    export_file, field_rule, formatting, formatting_file, import_file, legend, moves, sections,
};

/// *Copied to the clipboard*
pub const COPIED: &str = "Copied to the clipboard";

/// The texts of `formats`.
pub mod formats {
    /// *Copy as*
    pub const TITLE: &str = "Copy as";

    /// *Copy*
    pub const COPY: &str = "Copy";

    /// The texts of `one`.
    pub mod one {
        /// The texts of `mongosh`.
        pub mod mongosh {
            /// *mongosh*
            pub const LABEL: &str = "mongosh";

            /// *ObjectId(…), ISODate(…): pastes into a query, the playground or Insert*
            pub const DESCRIPTION: &str = "ObjectId(…), ISODate(…): pastes into a query, the playground or Insert";
        }

        /// The texts of `extended-json`.
        pub mod extended_json {
            /// *Extended JSON*
            pub const LABEL: &str = "Extended JSON";

            /// *Keeps every type ({ "$oid": … }), like mongoexport: pastes into Insert*
            pub const DESCRIPTION: &str = "Keeps every type ({ \"$oid\": … }), like mongoexport: pastes into Insert";
        }

        /// The texts of `json`.
        pub mod json {
            /// *JSON*
            pub const LABEL: &str = "JSON";

            /// *Plain JSON: ids and dates as strings, for other tools*
            pub const DESCRIPTION: &str = "Plain JSON: ids and dates as strings, for other tools";
        }

        /// The texts of `yaml`.
        pub mod yaml {
            /// *YAML*
            pub const LABEL: &str = "YAML";

            /// *Ids as strings, dates as YAML timestamps*
            pub const DESCRIPTION: &str = "Ids as strings, dates as YAML timestamps";
        }

        /// The texts of `insert-command`.
        pub mod insert_command {
            /// *insertOne command*
            pub const LABEL: &str = "insertOne command";

            /// *db.getCollection(…).insertOne(…) for mongosh*
            pub const DESCRIPTION: &str = "db.getCollection(…).insertOne(…) for mongosh";
        }
    }

    /// The texts of `several`.
    pub mod several {
        /// The texts of `mongosh`.
        pub mod mongosh {
            /// *mongosh*
            pub const LABEL: &str = "mongosh";

            /// *An array with ObjectId(…), ISODate(…): pastes into Insert, a query or the playground*
            pub const DESCRIPTION: &str =
                "An array with ObjectId(…), ISODate(…): pastes into Insert, a query or the playground";
        }

        /// The texts of `extended-json`.
        pub mod extended_json {
            /// *Extended JSON*
            pub const LABEL: &str = "Extended JSON";

            /// *An array keeping every type ({ "$oid": … }): pastes into Insert*
            pub const DESCRIPTION: &str = "An array keeping every type ({ \"$oid\": … }): pastes into Insert";
        }

        /// The texts of `json-lines`.
        pub mod json_lines {
            /// *JSON Lines*
            pub const LABEL: &str = "JSON Lines";

            /// *One document per line in Extended JSON, as mongoexport writes them: pastes into Insert*
            pub const DESCRIPTION: &str =
                "One document per line in Extended JSON, as mongoexport writes them: pastes into Insert";
        }

        /// The texts of `json`.
        pub mod json {
            /// *JSON*
            pub const LABEL: &str = "JSON";

            /// *A plain JSON array: ids and dates as strings, for other tools*
            pub const DESCRIPTION: &str = "A plain JSON array: ids and dates as strings, for other tools";
        }

        /// The texts of `yaml`.
        pub mod yaml {
            /// *YAML*
            pub const LABEL: &str = "YAML";

            /// *A YAML list: ids as strings, dates as YAML timestamps*
            pub const DESCRIPTION: &str = "A YAML list: ids as strings, dates as YAML timestamps";
        }

        /// The texts of `insert-command`.
        pub mod insert_command {
            /// *insertMany command*
            pub const LABEL: &str = "insertMany command";

            /// *db.getCollection(…).insertMany([…]) for mongosh*
            pub const DESCRIPTION: &str = "db.getCollection(…).insertMany([…]) for mongosh";
        }

        /// The texts of `csv`.
        pub mod csv {
            /// *CSV*
            pub const LABEL: &str = "CSV";

            /// *The visible columns, as Export writes them*
            pub const DESCRIPTION: &str = "The visible columns, as Export writes them";
        }
    }
}

/// The texts of `plans`.
pub mod plans {
    /// *Copy documents*
    pub const COPY_AS: &str = "Copy documents";

    /// *Copy value*
    pub const COPY_VALUE: &str = "Copy value";

    /// *Copy field path*
    pub const COPY_PATH: &str = "Copy field path";

    /// *Expand a column*
    pub const EXPAND: &str = "Expand a column";

    /// *Collapse a column*
    pub const COLLAPSE: &str = "Collapse a column";

    /// *Arrange the columns*
    pub const ARRANGE: &str = "Arrange the columns";

    /// `expand the column ${key} of ${where}`
    #[must_use]
    pub fn expand_step(key: &str, where_: &str) -> String {
        format!("expand the column {key} of {where_}")
    }

    /// `expand the column ${key} and all its levels of ${where}`
    #[must_use]
    pub fn expand_all_step(key: &str, where_: &str) -> String {
        format!("expand the column {key} and all its levels of {where_}")
    }

    /// `collapse the column ${key} of ${where}`
    #[must_use]
    pub fn collapse_step(key: &str, where_: &str) -> String {
        format!("collapse the column {key} of {where_}")
    }

    /// `save the columns' layout of ${where}`
    #[must_use]
    pub fn save_layout_step(where_: &str) -> String {
        format!("save the columns' layout of {where_}")
    }

    /// `${source} can only be moved among the columns at its level.`
    #[must_use]
    pub fn level(source: &str) -> String {
        format!("{source} can only be moved among the columns at its level.")
    }
}

/// The texts of `expand`.
pub mod expand {
    /// `Expand ${key} into columns (Alt+click: expand all levels)`
    #[must_use]
    pub fn tip(key: &str) -> String {
        format!("Expand {key} into columns (Alt+click: expand all levels)")
    }

    /// `Expand the elements of ${key} into columns, one sub-row per element (Alt+click: expand all levels)`
    #[must_use]
    pub fn array_tip(key: &str) -> String {
        format!("Expand the elements of {key} into columns, one sub-row per element (Alt+click: expand all levels)")
    }

    /// `Expand ${key}`
    #[must_use]
    pub fn entry(key: &str) -> String {
        format!("Expand {key}")
    }

    /// `Expand all levels of ${key}`
    #[must_use]
    pub fn all_levels(key: &str) -> String {
        format!("Expand all levels of {key}")
    }

    /// `Collapse ${key}`
    #[must_use]
    pub fn collapse(key: &str) -> String {
        format!("Collapse {key}")
    }
}

/// The texts of `columns`.
pub mod columns {
    use datardo_shared::text_units::js_number_text;

    /// *Columns*
    pub const BUTTON: &str = "Columns";

    /// `Columns (${String(count)} hidden)`
    #[must_use]
    pub fn hidden(count: f64) -> String {
        format!("Columns ({} hidden)", js_number_text(count))
    }

    /// *Columns…*
    pub const MENU_ENTRY: &str = "Columns…";

    /// *Search columns*
    pub const SEARCH: &str = "Search columns";

    /// *Show all*
    pub const SHOW_ALL: &str = "Show all";

    /// *Show the hidden columns*
    pub const SHOW_ALL_TIP: &str = "Show the hidden columns";

    /// *Reset*
    pub const RESET: &str = "Reset";

    /// *Natural order, no hidden or pinned columns, automatic widths*
    pub const RESET_TIP: &str = "Natural order, no hidden or pinned columns, automatic widths";

    /// *Pin to the left (stays visible while scrolling sideways)*
    pub const PIN_TIP: &str = "Pin to the left (stays visible while scrolling sideways)";

    /// *Unpin*
    pub const UNPIN_TIP: &str = "Unpin";

    /// *No columns*
    pub const NONE: &str = "No columns";
}

/// The texts of `arrange`.
pub mod arrange {
    /// `Hide ${key}`
    #[must_use]
    pub fn hide(key: &str) -> String {
        format!("Hide {key}")
    }

    /// `Pin ${top} to the left`
    #[must_use]
    pub fn pin(top: &str) -> String {
        format!("Pin {top} to the left")
    }

    /// `Unpin ${top}`
    #[must_use]
    pub fn unpin(top: &str) -> String {
        format!("Unpin {top}")
    }

    /// *Reset width*
    pub const RESET_WIDTH: &str = "Reset width";

    /// *Reset all columns*
    pub const RESET_ALL: &str = "Reset all columns";

    /// *Drag to resize · double-click for automatic width*
    pub const RESIZE_TIP: &str = "Drag to resize · double-click for automatic width";
}

/// The texts of `sort`.
pub mod sort {
    /// `${key}\nClick to sort · drag to the filter, sort or projection, or onto another column · right-click for options`
    #[must_use]
    pub fn header_tip(key: &str) -> String {
        format!(
            "{key}\nClick to sort · drag to the filter, sort or projection, or onto another column · right-click for options"
        )
    }

    /// *sorted ascending*
    pub const ASCENDING: &str = "sorted ascending";

    /// *sorted descending*
    pub const DESCENDING: &str = "sorted descending";
}

/// The texts of `paging`.
pub mod paging {
    /// *Paging*
    pub const LABEL: &str = "Paging";

    /// `${first}–${last} of ${total}`
    #[must_use]
    pub fn range(first: &str, last: &str, total: &str) -> String {
        format!("{first}–{last} of {total}")
    }

    /// *Previous page*
    pub const PREVIOUS: &str = "Previous page";

    /// *Next page*
    pub const NEXT: &str = "Next page";

    /// *Page size*
    pub const PAGE_SIZE: &str = "Page size";
}

/// The texts of `selection`.
pub mod selection {
    use datardo_shared::text_units::js_number_text;

    /// `${String(count)} selected`
    #[must_use]
    pub fn count(count: f64) -> String {
        format!("{} selected", js_number_text(count))
    }

    /// *Copy as*
    pub const COPY_AS: &str = "Copy as";

    /// `Export ${String(count)} documents…`
    #[must_use]
    pub fn export(count: f64) -> String {
        format!("Export {} documents…", js_number_text(count))
    }

    /// *JSON, JSON Lines or CSV, like Export*
    pub const EXPORT_TIP: &str = "JSON, JSON Lines or CSV, like Export";

    /// `Update ${String(count)} documents…`
    #[must_use]
    pub fn update(count: f64) -> String {
        format!("Update {} documents…", js_number_text(count))
    }

    /// `Delete ${String(count)} documents…`
    #[must_use]
    pub fn delete(count: f64) -> String {
        format!("Delete {} documents…", js_number_text(count))
    }

    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// *Clear the selection (Esc)*
    pub const CLEAR_TIP: &str = "Clear the selection (Esc)";
}

/// The texts of `rowMenu`.
pub mod row_menu {
    use datardo_shared::text_units::js_number_text;

    /// *Inspect document*
    pub const INSPECT: &str = "Inspect document";

    /// *Open in a tab*
    pub const OPEN: &str = "Open in a tab";

    /// *History…*
    pub const HISTORY: &str = "History…";

    /// *Copy as*
    pub const COPY_AS: &str = "Copy as";

    /// *Duplicate…*
    pub const DUPLICATE: &str = "Duplicate…";

    /// *Delete document*
    pub const DELETE: &str = "Delete document";

    /// `Copy ${String(count)} documents as`
    #[must_use]
    pub fn copy_several(count: f64) -> String {
        format!("Copy {} documents as", js_number_text(count))
    }

    /// *Clear selection*
    pub const CLEAR: &str = "Clear selection";

    /// *Not available: the document has no _id (excluded by the projection?)*
    pub const NO_ID: &str = "Not available: the document has no _id (excluded by the projection?)";
}

/// The texts of `cellMenu`.
pub mod cell_menu {
    /// *Edit value*
    pub const EDIT: &str = "Edit value";

    /// *Copy value*
    pub const COPY_VALUE: &str = "Copy value";

    /// *mongosh syntax (Ctrl+C)*
    pub const COPY_VALUE_TIP: &str = "mongosh syntax (Ctrl+C)";

    /// *Copy field path*
    pub const COPY_PATH: &str = "Copy field path";

    /// *Open referenced document*
    pub const OPEN_REFERENCED: &str = "Open referenced document";

    /// *Open referenced documents*
    pub const OPEN_REFERENCED_MANY: &str = "Open referenced documents";

    /// *Find referencing documents*
    pub const FIND_REFERENCING: &str = "Find referencing documents";

    /// *Add to filter*
    pub const ADD_TO_FILTER: &str = "Add to filter";
}

/// The texts of `columnMenu`.
pub mod column_menu {
    /// *Sort*
    pub const SORT: &str = "Sort";

    /// *Add to filter*
    pub const ADD_TO_FILTER: &str = "Add to filter";

    /// *Project*
    pub const PROJECT: &str = "Project";

    /// *Rename field…*
    pub const RENAME: &str = "Rename field…";

    /// *Remove field…*
    pub const REMOVE: &str = "Remove field…";

    /// *Convert type…*
    pub const CONVERT: &str = "Convert type…";
}

/// The texts of `show`.
pub mod show {
    use datardo_shared::text_units::js_number_text;

    /// *Refresh*
    pub const REFRESH: &str = "Refresh";

    /// *Insert*
    pub const INSERT: &str = "Insert";

    /// *Insert documents: type them or paste a copied one*
    pub const INSERT_TIP: &str = "Insert documents: type them or paste a copied one";

    /// *Export*
    pub const EXPORT: &str = "Export";

    /// *Export the results to JSON, JSON Lines or CSV*
    pub const EXPORT_TIP: &str = "Export the results to JSON, JSON Lines or CSV";

    /// *Watch*
    pub const WATCH: &str = "Watch";

    /// *Show the changes of the collection as they happen (change stream)*
    pub const WATCH_TIP: &str = "Show the changes of the collection as they happen (change stream)";

    /// *view*
    pub const VIEW: &str = "view";

    /// *Views are read-only*
    pub const VIEW_TIP: &str = "Views are read-only";

    /// *time series*
    pub const TIME_SERIES: &str = "time series";

    /// *Time series collection: each document is one measurement*
    pub const TIME_SERIES_TIP: &str = "Time series collection: each document is one measurement";

    /// *read-only*
    pub const READ_ONLY: &str = "read-only";

    /// *The connection is read-only: no changes are made through it*
    pub const READ_ONLY_TIP: &str = "The connection is read-only: no changes are made through it";

    /// *Loading documents…*
    pub const LOADING: &str = "Loading documents…";

    /// *This collection is empty.*
    pub const EMPTY: &str = "This collection is empty.";

    /// *No documents match this query.*
    pub const NO_MATCH: &str = "No documents match this query.";

    /// *The pipeline returned no documents.*
    pub const EMPTY_OUTPUT: &str = "The pipeline returned no documents.";

    /// *The documents could not be read.*
    pub const FAILED: &str = "The documents could not be read.";

    /// *Run again*
    pub const RUN_AGAIN: &str = "Run again";

    /// *Reconnect*
    pub const RECONNECT: &str = "Reconnect";

    /// *Reset*
    pub const RESET: &str = "Reset";

    /// `${shown} of ${total} documents · ${String(milliseconds)} ms`
    #[must_use]
    pub fn status(shown: &str, total: &str, milliseconds: f64) -> String {
        format!("{shown} of {total} documents · {} ms", js_number_text(milliseconds))
    }
}

/// The texts of `commands`.
pub mod commands {
    /// *Documents*
    pub const SHOW: &str = "Documents";

    /// *Columns…*
    pub const COLUMNS: &str = "Columns…";

    /// *Expand column*
    pub const EXPAND: &str = "Expand column";

    /// *Expand all levels of column*
    pub const EXPAND_ALL: &str = "Expand all levels of column";

    /// *Collapse column*
    pub const COLLAPSE: &str = "Collapse column";

    /// *Hide column*
    pub const HIDE: &str = "Hide column";

    /// *Show all columns*
    pub const SHOW_ALL: &str = "Show all columns";

    /// *Pin column to the left*
    pub const PIN: &str = "Pin column to the left";

    /// *Unpin column*
    pub const UNPIN: &str = "Unpin column";

    /// *Move column left*
    pub const MOVE_LEFT: &str = "Move column left";

    /// *Move column right*
    pub const MOVE_RIGHT: &str = "Move column right";

    /// *Reset column width*
    pub const RESET_WIDTH: &str = "Reset column width";

    /// *Reset all columns*
    pub const RESET: &str = "Reset all columns";

    /// *Sort by column*
    pub const SORT: &str = "Sort by column";

    /// *Next page*
    pub const NEXT: &str = "Next page";

    /// *Previous page*
    pub const PREVIOUS: &str = "Previous page";

    /// *First page*
    pub const FIRST: &str = "First page";

    /// *Select all documents of the page*
    pub const SELECT_ALL: &str = "Select all documents of the page";

    /// *Clear selection*
    pub const CLEAR_SELECTION: &str = "Clear selection";

    /// *Copy document as…*
    pub const COPY_AS: &str = "Copy document as…";

    /// *Copy document as mongosh*
    pub const COPY_AS_MONGOSH: &str = "Copy document as mongosh";

    /// *Copy document as Extended JSON*
    pub const COPY_AS_EXTENDED_JSON: &str = "Copy document as Extended JSON";

    /// *Copy documents as JSON Lines*
    pub const COPY_AS_JSON_LINES: &str = "Copy documents as JSON Lines";

    /// *Copy document as JSON*
    pub const COPY_AS_JSON: &str = "Copy document as JSON";

    /// *Copy document as YAML*
    pub const COPY_AS_YAML: &str = "Copy document as YAML";

    /// *Copy document as an insert command*
    pub const COPY_AS_INSERT: &str = "Copy document as an insert command";

    /// *Copy documents as CSV*
    pub const COPY_AS_CSV: &str = "Copy documents as CSV";

    /// *Copy value*
    pub const COPY_VALUE: &str = "Copy value";

    /// *Copy field path*
    pub const COPY_PATH: &str = "Copy field path";

    /// *Refresh documents*
    pub const REFRESH: &str = "Refresh documents";
}

/// The names a screen reader says for the menus, the panel and the bars around the table.
pub mod names {
    use datardo_shared::text_units::js_number_text;

    /// `Menu of document ${String(row)}`
    #[must_use]
    pub fn row_menu(row: f64) -> String {
        format!("Menu of document {}", js_number_text(row))
    }

    /// `Menu of ${key} in document ${String(row)}`
    #[must_use]
    pub fn cell_menu(key: &str, row: f64) -> String {
        format!("Menu of {key} in document {}", js_number_text(row))
    }

    /// `Menu of the column ${key}`
    #[must_use]
    pub fn column_menu(key: &str) -> String {
        format!("Menu of the column {key}")
    }

    /// *Columns*
    pub const COLUMNS_PANEL: &str = "Columns";

    /// *Columns of the table*
    pub const COLUMNS_LIST: &str = "Columns of the table";

    /// `Pin ${name}`
    #[must_use]
    pub fn pinned(name: &str) -> String {
        format!("Pin {name}")
    }

    /// *Documents toolbar*
    pub const TOOLBAR: &str = "Documents toolbar";

    /// *Selection*
    pub const SELECTION_BAR: &str = "Selection";

    /// *Copy as*
    pub const COPY_AS_MENU: &str = "Copy as";

    /// *Sections*
    pub const SECTIONS: &str = "Sections";
}
