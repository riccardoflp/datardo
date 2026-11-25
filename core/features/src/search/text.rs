//! Ported from `src/features/search/text.ts`
//! Feature: search.text What the typed text looks for: the text of the search row, with the mode and **Match case**,
//! turned into a pattern, the same pattern without regard to case, and, in **Contains** mode, the whole text compared
//! with numbers and booleans as whole values. Ported from Mongoster's `src/search.ts › needleOf`, `unwrap`, `escapeRe`.
//! The module also holds the words of the Search documents page (R10.1): the area's text module and the card share the
//! name `text`.

use datardo_shared::text_units::group_thousands;

/// `1 collection`, `14 collections`, `12,400 documents`.
fn count_of(count: f64, noun: &str) -> String {
    if count == 1.0 {
        format!("{} {noun}", group_thousands(count))
    } else {
        format!("{} {noun}s", group_thousands(count))
    }
}

/// *Type something to search.*
pub const BLANK: &str = "Type something to search.";

/// *Search documents*
pub const TITLE: &str = "Search documents";

/// The texts of `placeholder`.
pub mod placeholder {
    /// *Text, _id, number or date to find in any field — Enter searches*
    pub const CONTAINS: &str = "Text, _id, number or date to find in any field  —  Enter searches";

    /// *^mario|rossi$ or /^ma/i — Enter searches*
    pub const REGEX: &str = "^mario|rossi$  or  /^ma/i  —  Enter searches";
}

/// The texts of `mode`.
pub mod mode {
    /// *Mode*
    pub const LABEL: &str = "Mode";

    /// *Contains*
    pub const CONTAINS: &str = "Contains";

    /// *Regex*
    pub const REGEX: &str = "Regex";

    /// *Contains: the text anywhere in a value (an _id, a number or a date as a whole); Regex: a regular expression*
    pub const TOOLTIP: &str =
        "Contains: the text anywhere in a value (an _id, a number or a date as a whole); Regex: a regular expression";
}

/// *Search*
pub const SEARCH: &str = "Search";

/// *Stop*
pub const STOP: &str = "Stop";

/// The texts of `scope`.
pub mod scope {
    /// *In*
    pub const IN: &str = "In";

    /// *Every database*
    pub const EVERY_DATABASE: &str = "Every database";

    /// *Collections*
    pub const COLLECTIONS: &str = "Collections";

    /// *All collections*
    pub const ALL_COLLECTIONS: &str = "All collections";

    /// *view*
    pub const VIEW: &str = "view";
}

/// The texts of `options`.
pub mod options {
    /// *Match case*
    pub const MATCH_CASE: &str = "Match case";

    /// *Field names*
    pub const FIELD_NAMES: &str = "Field names";

    /// *Also find the text in field names*
    pub const FIELD_NAMES_TOOLTIP: &str = "Also find the text in field names";

    /// *Views*
    pub const VIEWS: &str = "Views";

    /// *Views usually show documents of a collection already searched*
    pub const VIEWS_TOOLTIP: &str = "Views usually show documents of a collection already searched";

    /// *Read*
    pub const READ: &str = "Read";

    /// *per collection*
    pub const PER_COLLECTION: &str = "per collection";

    /// The texts of `limits`.
    pub mod limits {
        /// *every document*
        pub const EVERY: &str = "every document";

        /// *the first 1,000*
        pub const FIRST_1000: &str = "the first 1,000";

        /// *the first 10,000*
        pub const FIRST_10000: &str = "the first 10,000";

        /// *the first 100,000*
        pub const FIRST_100000: &str = "the first 100,000";

        /// The words of a choice of **Read**: 0 is every document.
        #[must_use]
        pub fn of(limit: u32) -> &'static str {
            match limit {
                1000 => FIRST_1000,
                10_000 => FIRST_10000,
                100_000 => FIRST_100000,
                _ => EVERY,
            }
        }
    }
}

/// The texts of `summary`.
pub mod summary {
    use crate::search::text::count_of;
    use datardo_shared::text_units::group_thousands;

    /// *Listing the collections…*
    pub const LISTING: &str = "Listing the collections…";

    /// `${groupThousands(read)} of ${countOf(total, 'collection')} read`
    #[must_use]
    pub fn reading(read: f64, total: f64) -> String {
        format!("{} of {} read", group_thousands(read), count_of(total, "collection"))
    }

    /// countOf(total, 'collection')
    #[must_use]
    pub fn collections(total: f64) -> String {
        count_of(total, "collection")
    }

    /// `${countOf(total, 'collection')} (${groupThousands(read)} read)`
    #[must_use]
    pub fn stopped(total: f64, read: f64) -> String {
        format!("{} ({} read)", count_of(total, "collection"), group_thousands(read))
    }

    /// `${countOf(read, 'document')} read`
    #[must_use]
    pub fn documents_read(read: f64) -> String {
        format!("{} read", count_of(read, "document"))
    }

    /// `${countOf(documents, 'document')} found in ${countOf(collections, 'collection')}`
    #[must_use]
    pub fn found(documents: f64, collections: f64) -> String {
        format!("{} found in {}", count_of(documents, "document"), count_of(collections, "collection"))
    }

    /// `${groupThousands(count)} not readable`
    #[must_use]
    pub fn not_readable(count: f64) -> String {
        format!("{} not readable", group_thousands(count))
    }

    /// Databases and collections left out because they are excluded from searches (`search.collections`).
    #[must_use]
    pub fn excluded(count: f64) -> String {
        format!("{} excluded", group_thousands(count))
    }

    /// `2.4 s`: milliseconds as seconds, to a tenth.
    #[must_use]
    pub fn seconds(milliseconds: f64) -> String {
        format!("{} s", crate::js_like::to_fixed(milliseconds / 1000.0, 1))
    }

    /// * · *
    pub const SEPARATOR: &str = " · ";

    /// The texts of `states`.
    pub mod states {
        /// *searching…*
        pub const LISTING: &str = "searching…";

        /// *searching…*
        pub const SEARCHING: &str = "searching…";

        /// *stopped*
        pub const STOPPED: &str = "stopped";

        /// *done*
        pub const DONE: &str = "done";

        /// *error*
        pub const ERROR: &str = "error";
    }
}

/// The texts of `group`.
pub mod group {
    use crate::search::text::count_of;
    use datardo_shared::text_units::group_thousands;

    /// countOf(count, 'document')
    #[must_use]
    pub fn documents(count: f64) -> String {
        count_of(count, "document")
    }

    /// `reading… 1,200 / 52,000`, without the estimate when there is none.
    #[must_use]
    pub fn reading(read: f64, estimate: Option<f64>) -> String {
        match estimate {
            None => format!("reading… {}", group_thousands(read)),
            Some(estimate) => format!("reading… {} / {}", group_thousands(read), group_thousands(estimate)),
        }
    }

    /// `first ${groupThousands(limit)} read`
    #[must_use]
    pub fn first_read(limit: f64) -> String {
        format!("first {} read", group_thousands(limit))
    }

    /// *Open in collection*
    pub const OPEN_IN_COLLECTION: &str = "Open in collection";

    /// `Open ${namespace} filtered on the matching documents (up to ${groupThousands(1000)})`
    #[must_use]
    pub fn open_tooltip(namespace: &str) -> String {
        format!("Open {namespace} filtered on the matching documents (up to {})", group_thousands(1000.0))
    }

    /// `+${groupThousands(count)} more ${count === 1 ? 'document' : 'documents'} — `
    #[must_use]
    pub fn more_documents(count: f64) -> String {
        format!("+{} more {} — ", group_thousands(count), if count == 1.0 { "document" } else { "documents" })
    }

    /// *Copy _id*
    pub const COPY_ID: &str = "Copy _id";

    /// *Open document*
    pub const OPEN_DOCUMENT: &str = "Open document";

    /// `+${groupThousands(count)} more ${count === 1 ? 'match' : 'matches'} in this document`
    #[must_use]
    pub fn more_matches(count: f64) -> String {
        format!("+{} more {} in this document", group_thousands(count), if count == 1.0 { "match" } else { "matches" })
    }
}

/// The texts of `kinds`.
pub mod kinds {
    /// **
    pub const STRING: &str = "";

    /// *number*
    pub const NUMBER: &str = "number";

    /// *boolean*
    pub const BOOLEAN: &str = "boolean";

    /// *date*
    pub const DATE: &str = "date";

    /// *ObjectId*
    pub const OBJECT_ID: &str = "ObjectId";

    /// *UUID*
    pub const UUID: &str = "UUID";

    /// *regex*
    pub const REGEX: &str = "regex";

    /// *code*
    pub const CODE: &str = "code";

    /// *field name*
    pub const FIELD_NAME: &str = "field name";
}

/// The texts of `empty`.
pub mod empty {
    /// `No document contains “${typed}”.`
    #[must_use]
    pub fn done(typed: &str) -> String {
        format!("No document contains “{typed}”.")
    }

    /// `No document contains “${typed}” in the collections read.`
    #[must_use]
    pub fn stopped(typed: &str) -> String {
        format!("No document contains “{typed}” in the collections read.")
    }
}

/// `Searching “${typed}” in ${connection}`
#[must_use]
pub fn progress(typed: &str, connection: &str) -> String {
    format!("Searching “{typed}” in {connection}")
}

/// The texts of `open`.
pub mod open {
    use datardo_shared::text_units::group_thousands;

    /// `Open ${namespace} with the documents found`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Open {namespace} with the documents found")
    }

    /// `open ${namespace} with the filter ${filter}`
    #[must_use]
    pub fn step(namespace: &str, filter: &str) -> String {
        format!("open {namespace} with the filter {filter}")
    }

    /// `${collection}: the filter has the first ${groupThousands(kept)} of ${groupThousands(found)} matching documents.`
    #[must_use]
    pub fn more(collection: &str, kept: f64, found: f64) -> String {
        format!(
            "{collection}: the filter has the first {} of {} matching documents.",
            group_thousands(kept),
            group_thousands(found)
        )
    }

    /// *Nothing is written; closing the tab is enough.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written; closing the tab is enough.";
}

/// The texts of `copy`.
pub mod copy {
    /// *Copy _id*
    pub const TITLE: &str = "Copy _id";

    /// `copy ${id} to the clipboard`
    #[must_use]
    pub fn step(id: &str) -> String {
        format!("copy {id} to the clipboard")
    }

    /// *Copied to the clipboard*
    pub const COPIED: &str = "Copied to the clipboard";

    /// *Nothing is written to a deployment.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written to a deployment.";
}

/// The texts of `show`.
pub mod show {
    /// *open the Search documents page*
    pub const OPEN_STEP: &str = "open the Search documents page";

    /// `set the scope of the search to ${scope}`
    #[must_use]
    pub fn scope_step(scope: &str) -> String {
        format!("set the scope of the search to {scope}")
    }

    /// `search “${typed}”`
    #[must_use]
    pub fn start_step(typed: &str) -> String {
        format!("search “{typed}”")
    }

    /// *stop the search*
    pub const STOP_STEP: &str = "stop the search";

    /// *Nothing is written; closing the tab is enough.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written; closing the tab is enough.";
}

/// The texts of `commands`.
pub mod commands {
    /// *Search documents*
    pub const SHOW: &str = "Search documents";
}

/// The words of the page the cards do not write: the names of its parts for the accessibility tree.
pub mod window {
    /// *Text to find*
    pub const TEXT: &str = "Text to find";

    /// *Search*
    pub const SEARCH_ROW: &str = "Search";

    /// *Where to search*
    pub const SCOPE_ROW: &str = "Where to search";

    /// *Options*
    pub const OPTIONS_ROW: &str = "Options";

    /// *Documents found*
    pub const RESULTS: &str = "Documents found";

    /// *Document found*
    pub const ITEM_MENU: &str = "Document found";

    /// *Reading the document…*
    pub const READING: &str = "Reading the document…";

    /// *This document is no longer in its collection.*
    pub const GONE: &str = "This document is no longer in its collection.";

    /// *Select a document found to see it whole.*
    pub const NOTHING: &str = "Select a document found to see it whole.";
}
