//! Ported from `src/features/transfer/text.ts`
//! The text of the interface of the transfer area, word for word as the cards write it (R10.1). Each object of texts
//! of the TypeScript is a module here, its nested objects flattened: `copyText.done` is [`copy_text::done`],
//! `copyText.modes.append.label` is [`copy_text::MODES_APPEND_LABEL`].

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

/// `1 document`, `3 documents`, with the thousands grouped; the plural is the singular with `s` unless given.
#[must_use]
pub fn counted(count: f64, singular: &str, plural: Option<&str>) -> String {
    let plural = plural.map_or_else(|| format!("{singular}s"), str::to_owned);
    format!("{} {}", group_thousands(count), if count == 1.0 { singular } else { &plural })
}

/// What a copy or a generation did, for its message.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct InsertTotals {
    /// The documents inserted.
    pub inserted: f64,
    /// The documents to insert.
    pub total: f64,
    /// The documents skipped.
    pub skipped: f64,
    /// The documents that failed.
    pub failed: f64,
    /// The first error.
    pub first_error: Option<String>,
    /// The indexes created.
    pub indexes: f64,
    /// The indexes not created, with why.
    pub index_errors: Vec<String>,
    /// Why it could not be recorded in the undo history, when it could not: `12,000 documents`, `more than 20 MB`.
    pub overflow: Option<String>,
}

/// The lines of `undo.note` a confirmation shows when the write will not be recorded.
pub mod undo_text {
    use super::counted;

    /// The undo history is off.
    pub const OFF: &str = "The undo history is off for this connection: this can't be undone.";

    /// The write is larger than the undo history keeps.
    #[must_use]
    pub fn over_limit(most: f64) -> String {
        format!("This can't be undone: the undo history keeps operations of up to {}.", counted(most, "document", None))
    }
}

/// The questions of a destination: a connection, a database (or a new one), a collection.
#[allow(missing_docs)]
pub mod destination_text {
    #[must_use]
    pub fn not_connected(connection: &str, error: &str) -> String {
        format!("Could not connect to {connection}: {error}")
    }
    pub const NOT_CONNECTED_ERROR: &str = "not connected";
    pub const SAME_CONNECTION: &str = "same connection";
    pub const READ_ONLY: &str = "read-only";
    pub const NEW_DATABASE: &str = "New database…";
    pub const NEW_DATABASE_STEP: &str = "new database";
    #[must_use]
    pub fn new_database_prompt(connection: &str) -> String {
        format!("Database name on {connection}")
    }
    pub const DATABASE_EXISTS: &str = "This database already exists";
    pub const DATABASE_NEEDED: &str = "Enter a database name";
    pub const COLLECTION_NEEDED: &str = "Enter a collection name";
    #[must_use]
    pub fn database_step(connection: &str) -> String {
        format!("database on {connection}")
    }
    pub const CONNECTION_STEP: &str = "destination connection";
    pub const COLLECTION_STEP: &str = "destination collection";
    pub const CHOOSE: &str = "Choose";
    pub const NEXT: &str = "Next";
}

/// The text of **Copy collection to…** (`transfer.copy-collection`).
#[allow(missing_docs)]
pub mod copy_text {
    use super::{InsertTotals, counted};
    use datardo_shared::text_units::group_thousands;

    pub const COMMAND: &str = "Copy collection to…";
    #[must_use]
    pub fn title(namespace: &str, step: &str) -> String {
        format!("Copy {namespace}: {step}")
    }
    pub const WHERE: &str = "Where the copy goes";
    #[must_use]
    pub fn collection_prompt(connection: &str, database: &str) -> String {
        format!("Collection in {connection} › {database} (an existing one can be appended to or replaced)")
    }
    pub const BEING_COPIED: &str = "That is the collection being copied";
    pub const VIEW_NAME: &str = "A view has this name";
    #[must_use]
    pub fn exists_step(collection: &str, connection: &str, database: &str) -> String {
        format!("{collection} exists in {connection} › {database}")
    }
    pub const MODES_APPEND_LABEL: &str = "Append";
    pub const MODES_APPEND_DESCRIPTION: &str = "insert the documents; those whose _id already exists are skipped";
    pub const MODES_REPLACE_LABEL: &str = "Replace matching";
    pub const MODES_REPLACE_DESCRIPTION: &str = "documents with the same _id are replaced, the others inserted";
    pub const MODES_DROP_LABEL: &str = "Drop and recreate";
    #[must_use]
    pub fn modes_drop_description(count: &str, collection: &str) -> String {
        format!("the {count} documents and indexes of {collection} are deleted first")
    }
    pub const FILTER_STEP: &str = "filter (optional)";
    pub const FILTER_PROMPT: &str = "Only the documents matching this filter are copied; leave empty for all";
    pub const FILTER_EXAMPLE: &str = "{ status: \"active\", createdAt: { $gte: ISODate(\"2024-01-01\") } }";
    pub const ALSO_STEP: &str = "also copy";
    pub const INDEXES: &str = "Indexes";
    #[must_use]
    pub fn indexes_besides(count: f64) -> String {
        format!("{} besides _id", group_thousands(count))
    }
    pub const OPTIONS: &str = "Collection options";
    pub const OPTIONS_DESCRIPTION: &str = "validation rules, capped size, collation, time series…";
    #[must_use]
    pub fn confirm(count: f64, source: &str, destination: &str) -> String {
        format!("Copy {} of {source} to {destination}?", counted(count, "document", None))
    }
    pub const VERBS_NEW: &str = "into the new collection";
    pub const VERBS_APPEND: &str = "appending to";
    pub const VERBS_REPLACE: &str = "replacing matching documents in";
    pub const VERBS_DROP: &str = "dropping and recreating";
    #[must_use]
    pub fn destination_line(verb: &str, destination: &str) -> String {
        format!("Destination: {verb} {destination}.")
    }
    #[must_use]
    pub fn filter_line(filter: &str) -> String {
        format!("Filter: {filter}")
    }
    pub const ALL_DOCUMENTS: &str = "All documents.";
    pub const INDEXES_AFTER: &str = "Indexes are created after the documents.";
    pub const WITH_OPTIONS: &str = "The collection is created with the options of the source.";
    pub const CANNOT_UNDO: &str = "Dropping the destination can't be undone.";
    pub const BUTTON: &str = "Copy";
    #[must_use]
    pub fn undo_title(source: &str) -> String {
        format!("Copy {source}")
    }
    #[must_use]
    pub fn undo_title_filtered(source: &str) -> String {
        format!("Copy filtered {source}")
    }
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: it can't receive a copy.")
    }
    #[must_use]
    pub fn progress_title(namespace: &str, destination: &str) -> String {
        format!("Copying {namespace} → {destination}")
    }
    #[must_use]
    pub fn progress(done: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(done), counted(total, "document", None))
    }
    #[must_use]
    pub fn done(totals: &InsertTotals, destination: &str, seconds: &str) -> String {
        let indexes = if totals.indexes > 0.0 {
            format!(" and {}", counted(totals.indexes, "index", Some("indexes")))
        } else {
            String::new()
        };
        format!("Copied {}{indexes} to {destination} in {seconds} s.", counted(totals.inserted, "document", None))
    }
    #[must_use]
    pub fn skipped(count: f64) -> String {
        format!("{} skipped (their _id already existed)", group_thousands(count))
    }
    #[must_use]
    pub fn failed_some(count: f64, error: &str) -> String {
        format!("{} failed: {error}", group_thousands(count))
    }
    #[must_use]
    pub fn index_not_created(index: &str) -> String {
        format!("Index not created — {index}")
    }
    #[must_use]
    pub fn overflow(why: &str) -> String {
        format!("It can't be undone: {why}, too many for the undo history")
    }
    #[must_use]
    pub fn cancelled(done: f64, total: f64, destination: &str) -> String {
        format!(
            "Copy cancelled after {} of {}; those stay in {destination}.",
            group_thousands(done),
            counted(total, "document", None)
        )
    }
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Copy failed: {error}")
    }
    pub const OPEN: &str = "Open";
}

/// The text of **Export** (`transfer.export`).
#[allow(missing_docs)]
pub mod export_text {
    use super::counted;
    use datardo_shared::text_units::group_thousands;

    pub const COMMAND: &str = "Export collection…";
    #[must_use]
    pub fn title(collection: &str) -> String {
        format!("Export {collection}")
    }
    #[must_use]
    pub fn scope_title(collection: &str, format: &str) -> String {
        format!("Export {collection} as {format}")
    }
    pub const FORMATS_JSON_LABEL: &str = "JSON";
    pub const FORMATS_JSON_DESCRIPTION: &str = "Array of documents, readable (relaxed Extended JSON)";
    pub const FORMATS_JSONL_LABEL: &str = "JSON Lines";
    pub const FORMATS_JSONL_DESCRIPTION: &str =
        "One document per line, canonical Extended JSON: keeps every type, re-importable";
    pub const FORMATS_CSV_LABEL: &str = "CSV";
    pub const FORMATS_CSV_DESCRIPTION: &str =
        "The columns shown in the table; expanded arrays give one row per element";
    #[must_use]
    pub fn all_results(count: Option<f64>) -> String {
        count.map_or_else(
            || "All results".to_owned(),
            |count| format!("All results ({})", counted(count, "document", None)),
        )
    }
    #[must_use]
    pub fn current_page(first: f64, last: f64) -> String {
        format!("Current page ({}–{})", group_thousands(first), group_thousands(last))
    }
    pub const SAVE: &str = "Export";
    pub const CHOOSE: &str = "Choose";
    #[must_use]
    pub fn plan_title(collection: &str) -> String {
        format!("Export {collection}")
    }
    pub const CANNOT_UNDO: &str = "An export writes a file, not a deployment: there is nothing to undo.";
    #[must_use]
    pub fn writes(stage: &str) -> String {
        format!(
            "Export failed: A pipeline ending with {stage} writes to the database and can't be exported. Select an \
             earlier stage to export its output."
        )
    }
    #[must_use]
    pub fn invalid(error: &str) -> String {
        format!("Export failed: {error}")
    }
    #[must_use]
    pub fn progress_title(collection: &str) -> String {
        format!("Exporting {collection}")
    }
    #[must_use]
    pub fn progress(documents: f64) -> String {
        counted(documents, "document", None)
    }
    #[must_use]
    pub fn done(documents: f64, file: &str) -> String {
        format!("Exported {} to {file}.", counted(documents, "document", None))
    }
    pub const OPEN: &str = "Open";
    pub const REVEAL: &str = "Reveal";
    /// What **Open** says of a path no export of this session wrote (R14.10).
    #[must_use]
    pub fn not_written(path: &str) -> String {
        format!("Datardo opens only a file it has just written: {path}")
    }
    pub const CANCELLED: &str = "Export cancelled.";
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Export failed: {error}")
    }
}

/// The text of **Import documents…** (`transfer.import`) and of reading its file (`transfer.import-files`).
#[allow(missing_docs)]
pub mod import_text {
    use super::{counted, js_number_text};
    use datardo_shared::text_units::group_thousands;

    pub const COMMAND: &str = "Import documents…";
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Import into {namespace}")
    }
    pub const FILTER: &str = "JSON, JSON Lines, CSV";
    pub const ALL_FILES: &str = "All files";
    pub const OPEN: &str = "Import";
    #[must_use]
    pub fn confirm(count: f64, file: &str, namespace: &str) -> String {
        format!("Import {} from {file} into {namespace}?", counted(count, "document", None))
    }
    #[must_use]
    pub fn with_ids(count: f64) -> String {
        format!("{} of them have an _id: documents whose _id already exists are skipped.", group_thousands(count))
    }
    pub const NEW_IDS: &str = "New _id values will be generated.";
    pub const BUTTON: &str = "Import";
    #[must_use]
    pub fn undo_title(file: &str) -> String {
        format!("Import {file}")
    }
    #[must_use]
    pub fn read_only(namespace: &str) -> String {
        format!("{namespace} is read-only.")
    }
    #[must_use]
    pub fn unreadable(file: &str, error: &str) -> String {
        format!("Can't import {file}: {error}")
    }
    #[must_use]
    pub fn empty(file: &str) -> String {
        format!("{file} contains no documents.")
    }
    #[must_use]
    pub fn progress_title(file: &str) -> String {
        format!("Importing {file}")
    }
    #[must_use]
    pub fn progress(done: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(done), group_thousands(total))
    }
    #[must_use]
    pub fn done(inserted: f64, total: f64, collection: &str) -> String {
        format!("Imported {} of {} into {collection}.", group_thousands(inserted), counted(total, "document", None))
    }
    #[must_use]
    pub fn failed_some(count: f64, error: &str) -> String {
        format!("{} failed: {error}", group_thousands(count))
    }
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Import failed: {error}")
    }
    #[must_use]
    pub fn not_read(path: &str) -> String {
        format!("{path} could not be read")
    }
    pub const EXPECTED_ARRAY: &str = "Expected an array of documents";
    #[must_use]
    pub fn not_an_object(index: f64) -> String {
        format!("Document {} is not an object", group_thousands(index))
    }
    #[must_use]
    pub fn line(line: f64, error: &str) -> String {
        format!("Line {}: {error}", group_thousands(line))
    }
    #[must_use]
    pub fn too_large(most: &str) -> String {
        format!("The file is larger than {most}")
    }
    #[must_use]
    pub fn too_deep(most: f64) -> String {
        format!("A document is nested deeper than {} levels", js_number_text(most))
    }
}

/// What reading CSV says when it cannot (`transfer.csv-read`).
#[allow(missing_docs)]
pub mod csv_text {
    use datardo_shared::text_units::group_thousands;

    pub const UNTERMINATED: &str = "Unterminated quoted field";
    #[must_use]
    pub fn row_fields(row: f64, fields: f64, header: f64) -> String {
        format!(
            "Row {} has {} fields, the header has {}",
            group_thousands(row),
            group_thousands(fields),
            group_thousands(header)
        )
    }
}

/// The text of **Generate test documents…** (`transfer.generate`).
#[allow(missing_docs)]
pub mod generate_text {
    use super::counted;
    use datardo_shared::text_units::group_thousands;

    pub const COMMAND: &str = "Generate test documents…";
    #[must_use]
    pub fn title(namespace: &str, step: &str) -> String {
        format!("Generate documents like {namespace}: {step}")
    }
    #[must_use]
    pub fn analyzing(namespace: &str) -> String {
        format!("Analyzing a sample of {namespace}")
    }
    pub const HOW_MANY_STEP: &str = "how many";
    #[must_use]
    pub fn how_many_prompt(analyzed: f64) -> String {
        format!("Number of documents to generate (up to 1,000,000), like the {} analyzed", group_thousands(analyzed))
    }
    pub const WHOLE_NUMBER: &str = "A whole number from 1 to 1,000,000";
    pub const DESTINATION_STEP: &str = "destination";
    pub const THIS_COLLECTION: &str = "This collection";
    pub const ANOTHER_COLLECTION: &str = "Another collection…";
    pub const ANOTHER_DESCRIPTION: &str = "new or existing, on any connection";
    pub const WHERE: &str = "Where the generated documents go";
    #[must_use]
    pub fn collection_prompt(connection: &str, database: &str) -> String {
        format!("Collection in {connection} › {database}: a new one, or an existing one to add the documents to")
    }
    pub const VIEW_NAME: &str = "A view has this name: views are read-only";
    pub const SEED_STEP: &str = "seed (optional)";
    pub const SEED_PROMPT: &str = "The same seed and analysis give the same documents (new ObjectId _ids still differ); leave empty for random ones";
    pub const SEED_EXAMPLE: &str = "e.g. 42";
    #[must_use]
    pub fn confirm(count: f64, destination: &str) -> String {
        format!("Insert {} into {destination}?", counted(count, "generated document", None))
    }
    #[must_use]
    pub fn look_like(analyzed: &str) -> String {
        format!("They look like the {analyzed}. For example:")
    }
    #[must_use]
    pub fn analyzed(count: f64, source: &str, filter: &str, seed: &str) -> String {
        let matching = if filter.is_empty() { String::new() } else { format!(" matching {filter}") };
        let seeded = if seed.is_empty() { String::new() } else { format!(", seed {seed}") };
        format!("{} analyzed in {source}{matching}{seeded}", counted(count, "document", None))
    }
    pub const NOT_PUBLISHED: &str = "Like Import, the inserts are not published to Redis for redis-oplog.";
    pub const BUTTON: &str = "Insert";
    #[must_use]
    pub fn undo_title(count: f64, namespace: &str) -> String {
        format!("Generate {} like {namespace}", counted(count, "document", None))
    }
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }
    #[must_use]
    pub fn nothing_in_collection(namespace: &str) -> String {
        format!("{namespace} has no documents to imitate.")
    }
    pub const NOTHING_MATCHES: &str = "No documents match the filter: there is nothing to imitate.";
    #[must_use]
    pub fn could_not_analyze(namespace: &str, error: &str) -> String {
        format!("Could not analyze {namespace}: {error}")
    }
    #[must_use]
    pub fn progress_title(destination: &str) -> String {
        format!("Generating documents into {destination}")
    }
    #[must_use]
    pub fn progress(done: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(done), counted(total, "document", None))
    }
    #[must_use]
    pub fn done(inserted: f64, destination: &str, seconds: &str) -> String {
        format!("Inserted {} into {destination} in {seconds} s.", counted(inserted, "generated document", None))
    }
    #[must_use]
    pub fn failed_some(count: f64, error: &str) -> String {
        format!("{} failed: {error}", group_thousands(count))
    }
    #[must_use]
    pub fn cancelled(done: f64, total: f64, destination: &str) -> String {
        format!(
            "Generation cancelled after {} of {}; those stay in {destination}.",
            group_thousands(done),
            counted(total, "document", None)
        )
    }
    #[must_use]
    pub fn failed(inserted: f64, error: &str) -> String {
        format!("Generating documents failed after {} inserted: {error}", group_thousands(inserted))
    }
    pub const OPEN: &str = "Open";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_with_the_thousands_grouped() {
        assert_eq!(counted(1.0, "document", None), "1 document");
        assert_eq!(counted(12_000.0, "document", None), "12,000 documents");
        assert_eq!(counted(2.0, "index", Some("indexes")), "2 indexes");
        let totals = InsertTotals { inserted: 1200.0, indexes: 2.0, ..InsertTotals::default() };
        assert_eq!(
            copy_text::done(&totals, "Local › shop.orders", "1.2"),
            "Copied 1,200 documents and 2 indexes to Local › shop.orders in 1.2 s."
        );
        assert_eq!(
            generate_text::analyzed(3.0, "shop.orders", "", "42"),
            "3 documents analyzed in shop.orders, seed 42"
        );
        assert_eq!(
            export_text::writes("$out"),
            "Export failed: A pipeline ending with $out writes to the database and can't be exported. Select an earlier stage to export its output."
        );
    }
}
