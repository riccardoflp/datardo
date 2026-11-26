//! Ported from `src/features/index/text.ts`
//! The text of the interface of the index area, word for word as its cards write it (R10.1). Each object of the
//! TypeScript `text` is a module; each text that takes values is a function.
#![allow(missing_docs)]

use crate::index::types::counted;
use datardo_shared::js::js_number_text;

pub const SECTION: &str = "Indexes";
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}
pub const VIEW_NO_INDEXES: &str = "Views have no indexes of their own.";
pub const VIEW_READ_ONLY: &str = "Views are read-only.";
pub const VIEW_NO_SEARCH_INDEXES: &str =
    "Views have no indexes of their own: manage the search indexes from the Indexes section of the source collection.";
pub const ID_INDEX: &str = "The _id index can't be changed.";
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";
pub const CANNOT_UNDO: &str = "An index is not a document: this can't be undone from the undo history.";
pub mod commands {
    pub const SHOW: &str = "Indexes";
    pub const CREATE: &str = "Create index…";
    pub const EDIT: &str = "Edit index…";
    pub const HIDE: &str = "Hide or unhide index";
    pub const DROP: &str = "Drop index…";
    pub const CREATE_SEARCH: &str = "Create search index…";
    pub const EDIT_SEARCH: &str = "Edit search index…";
    pub const DROP_SEARCH: &str = "Drop search index…";
}

pub mod badges {
    use super::*;
    pub const INDEX_TYPE: &str = "Index type";
    pub const WILDCARD: &str = "wildcard";
    pub const WILDCARD_HINT: &str = "Indexes every field, or every field below the path";
    pub const NOT_WILDCARD: &str = "not a wildcard";
    #[must_use]
    pub fn not_wildcard_hint(keys: &str) -> String {
        format!(
            "{keys}: the index is on a field with that very name, not on every field. A wildcard is written $** or path.$**"
        )
    }
    pub const UNIQUE: &str = "unique";
    pub const UNIQUE_HINT: &str = "No two documents can have the same value";
    pub const SPARSE: &str = "sparse";
    pub const SPARSE_HINT: &str = "Only documents that have the indexed fields";
    #[must_use]
    pub fn ttl(time: &str) -> String {
        format!("TTL {time}")
    }
    pub const TTL_HINT: &str = "Documents are deleted this long after the indexed date";
    pub const PARTIAL: &str = "partial";
    #[must_use]
    pub fn partial_hint(filter: &str) -> String {
        format!("Only documents matching {filter}")
    }
    #[must_use]
    pub fn collation(locale: &str) -> String {
        format!("collation {locale}")
    }
    pub const CLUSTERED: &str = "clustered";
    pub const CLUSTERED_HINT: &str = "The documents are stored in the order of this index";
    pub const HIDDEN: &str = "hidden";
    pub const HIDDEN_HINT: &str = "Not used by queries, but kept up to date";
    pub const BUILDING: &str = "building";
    #[must_use]
    pub fn building_at(percent: f64) -> String {
        format!("building {}%", js_number_text(percent))
    }
    pub const BUILDING_HINT: &str = "The index build is in progress";
    pub const BUILDING_PHASE: &str = "Building";
}

pub mod wildcards {
    #[must_use]
    pub fn misspelled(field: &str) -> String {
        format!(
            "{field} isn't a wildcard: MongoDB would index a field with that very name. Write $** for every field, or path.$** for every field below a path."
        )
    }
    #[must_use]
    pub fn misplaced(field: &str) -> String {
        format!(
            "{field} isn't a wildcard: write $** for every field or path.$** for every field below a path, with nothing after it."
        )
    }
    pub const ONLY_ONE: &str = "An index can have only one wildcard field.";
    #[must_use]
    pub fn direction(field: &str) -> String {
        format!("{field}: a wildcard field is ascending or descending (1 or -1).")
    }
    #[must_use]
    pub fn refused(options: &[&str]) -> String {
        format!("A wildcard index can't be {}.", options.join(" or "))
    }
    #[must_use]
    pub fn projection_with_path(field: &str) -> String {
        format!("wildcardProjection only goes with $**: {field} already says which fields are indexed.")
    }
    pub const PROJECTION_ALONE: &str = "wildcardProjection is only for wildcard indexes.";
    #[must_use]
    pub fn compound(field: &str) -> String {
        format!(
            "A compound index with $** needs a wildcardProjection that leaves out its other fields, e.g. wildcardProjection: {{ {field}: 0 }}."
        )
    }
}

pub mod search {
    pub mod type_names {
        pub const SEARCH: &str = "search";
        pub const VECTOR_SEARCH: &str = "vector search";
    }

    pub const SEARCH_MISMATCH: &str = "A search index is defined by its mappings, e.g. { mappings: { dynamic: true } }; this definition has a fields list, as a vector search index has.";
    pub const VECTOR_MISMATCH: &str = "A vector search index is defined by a fields list, e.g. { fields: [{ type: \"vector\", path: \"embedding\", numDimensions: 1536, similarity: \"cosine\" }] }; this definition has mappings, as a search index has.";
    pub const UNSUPPORTED_HELP: &str = "Search indexes need MongoDB Atlas, an Atlas local deployment (atlas deployments setup --type local) or MongoDB Community 8.3 or later with mongot: this server has no search.";
    pub const UNREACHABLE_HELP: &str = "The server is set up for search but cannot reach mongot, the process that builds and queries the search indexes: check that it is running and that mongotHost and searchIndexManagementHostAndPort point to it.";
    #[must_use]
    pub fn unknown_type(type_: &str) -> String {
        format!("Unknown search index type {type_}: it is search or vectorSearch.")
    }
    pub const DEFINITION_EMPTY: &str = "Enter the definition of the index.";
    #[must_use]
    pub fn definition_invalid(message: &str) -> String {
        format!("Definition: {message}")
    }
    pub const NOT_AN_OBJECT: &str = "The definition must be an object, e.g. { mappings: { dynamic: true } }";
    #[must_use]
    pub fn name_taken(name: &str) -> String {
        format!(
            "A search index named {name} already exists: open it in the list to change its definition, or choose another name."
        )
    }
    #[must_use]
    pub fn created(name: &str) -> String {
        format!("Created search index {name}: it is being built, and can be queried once its status is READY.")
    }
    #[must_use]
    pub fn edited(name: &str) -> String {
        format!(
            "Search index {name}: the new definition is being built. Queries keep using the previous one until it is ready."
        )
    }
    #[must_use]
    pub fn create_plan(name: &str) -> String {
        format!("Create search index {name}")
    }
    #[must_use]
    pub fn edit_plan(name: &str) -> String {
        format!("Change the definition of the search index {name}")
    }
    #[must_use]
    pub fn drop_title(name: &str, collection: &str) -> String {
        format!("Drop search index {name} on {collection}?")
    }
    pub const DROP_TEXT: &str = "The $search, $searchMeta and $vectorSearch stages that use it will return no results. The server removes it in the background.";
    pub const DROP: &str = "Drop";
}

pub mod search_dialog {
    use super::*;
    #[must_use]
    pub fn create_title(collection: &str) -> String {
        format!("Create search index · {collection}")
    }
    #[must_use]
    pub fn edit_title(name: &str) -> String {
        format!("Edit search index · {name}")
    }
    pub const NAME: &str = "Name";
    pub const NAME_LOCKED: &str = "A search index keeps its name: to rename it, create another one and drop this one";
    pub const TYPE: &str = "Type";
    pub mod type_labels {
        pub const SEARCH: &str = "Search";
        pub const VECTOR_SEARCH: &str = "Vector Search";
    }

    pub const DYNAMIC: &str = "Dynamic mapping";
    pub const DYNAMIC_HINT: &str = "Index every field of a supported type";
    pub const STATIC: &str = "Static mappings";
    pub const STATIC_HINT: &str = "Index the fields of the documents one by one, with the types seen in them";
    pub const FIELDS: &str = "Fields";
    pub const FIELDS_HINT: &str = "Fields indexed one by one (static mapping), with the types seen in the documents";
    pub const NOT_SAMPLED: &str = "Not in the documents sampled";
    #[must_use]
    pub fn sampled(types: &[&str], percent: f64) -> String {
        format!("{} · in {}% of the documents sampled", types.join(" | "), js_number_text(percent))
    }
    pub const NO_FIELD_TO_LIST: &str = "No field of a type that can be indexed here.";
    pub const SAMPLING: &str = "The fields of the documents are being read…";
    pub const PATH: &str = "Path";
    #[must_use]
    pub fn numbers(min: f64, max: f64) -> String {
        if min == max {
            format!("{} numbers", js_number_text(max))
        } else {
            format!("{}–{} numbers", js_number_text(min), js_number_text(max))
        }
    }
    pub const DIMENSIONS: &str = "Dimensions";
    pub const SIMILARITY: &str = "Similarity";
    pub const QUANTIZATION: &str = "Quantization";
    pub const QUANTIZATION_HINT: &str = "scalar or binary: smaller index, faster, a little less precise";
    pub const FILTER_FIELDS: &str = "Filter fields";
    pub const FILTER_FIELDS_HINT: &str = "Fields $vectorSearch can pre-filter on (its filter option)";
    pub const DEFINITION: &str = "Definition";
    pub const COMMAND: &str = "Command";
    #[must_use]
    pub fn name_taken(name: &str) -> String {
        format!("The collection already has a search index named {name}.")
    }
    #[must_use]
    pub fn other_length(path: &str, seen: &str, typed: f64) -> String {
        format!(
            "The vectors of {path} in the documents sampled have {seen} numbers, not {}: documents whose vector has another length aren't indexed.",
            js_number_text(typed)
        )
    }
    #[must_use]
    pub fn seen_lengths(min: f64, max: f64) -> String {
        if min == max { js_number_text(max) } else { format!("{} to {}", js_number_text(min), js_number_text(max)) }
    }
    #[must_use]
    pub fn not_vector(path: &str) -> String {
        format!("{path} isn't an array of numbers in the documents sampled.")
    }
    pub const NO_FIELD_MAPPED: &str =
        "No field is mapped: the index would find nothing. Turn on the dynamic mapping or tick some fields.";
    pub const NO_CHANGES: &str = "No changes yet.";
    pub const REBUILT: &str = "The index is built again with the new definition, in the background: queries keep using the current one until it is ready.";
    #[must_use]
    pub fn fix_first(message: &str) -> String {
        format!("Fix the definition before changing it with the form: {message}")
    }
    pub const COPY: &str = "Copy command";
    pub const CANCEL: &str = "Cancel";
    pub const CREATE: &str = "Create search index";
    pub const SAVE: &str = "Save changes";
    pub const CREATING: &str = "Creating…";
    pub const SAVING: &str = "Saving…";
}

pub mod show {
    use super::*;
    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the indexes of {collection}")
    }
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("Show the Indexes section of {collection}")
    }
    pub const REFRESH: &str = "Refresh";
    pub const REFRESH_HINT: &str = "Read the indexes, their sizes and their usage again";
    #[must_use]
    pub fn indexes(count: f64) -> String {
        counted(count, "index", "indexes")
    }
    #[must_use]
    pub fn on_disk(size: &str) -> String {
        format!("{size} on disk")
    }
    #[must_use]
    pub fn documents(count: f64) -> String {
        counted(count, "document", "documents")
    }
    #[must_use]
    pub fn never_used(count: f64) -> String {
        format!("{} never used", js_number_text(count))
    }
    #[must_use]
    pub fn counted_since(ago: &str) -> String {
        format!("usage counted since {ago} ago")
    }
    pub mod columns {
        pub const NAME: &str = "Name";
        pub const KEYS: &str = "Keys";
        pub const PROPERTIES: &str = "Properties";
        pub const SIZE: &str = "Size";
        pub const USAGE: &str = "Usage";
    }

    #[must_use]
    pub fn size_share(percent: f64) -> String {
        format!("{}% of the size of the indexes", js_number_text(percent))
    }
    #[must_use]
    pub fn uses(count: f64) -> String {
        counted(count, "use", "uses")
    }
    #[must_use]
    pub fn per_day(rate: &str) -> String {
        format!("≈ {rate}/day")
    }
    pub const UNDER_ONE_PER_DAY: &str = "< 1/day";
    #[must_use]
    pub fn counted_since_hint(date: &str, ago: &str) -> String {
        format!("Counted since {date} ({ago} ago)")
    }
    pub const NEVER_USED_MARK: &str = "never used";
    pub mod menu {
        pub const EDIT: &str = "Edit…";
        pub const DUPLICATE: &str = "Duplicate…";
        pub const HIDE: &str = "Hide";
        pub const UNHIDE: &str = "Unhide";
        pub const DROP: &str = "Drop";
    }

    pub const HIDE_HINT: &str = "Stop queries from using this index without dropping it";
    pub const UNHIDE_HINT: &str = "Let queries use this index again";
    #[must_use]
    pub fn actions(name: &str) -> String {
        format!("Actions of {name}")
    }
    pub const ACTIONS_COLUMN: &str = "Actions";
    pub const SEARCH_TABLE: &str = "Search indexes of the collection";
    pub const EDIT_HINT: &str = "Change the definition of the index";
    pub const DUPLICATE_HINT: &str = "Create another index starting from this one";
    pub const SEARCH_HEADING: &str = "Search indexes";
    pub const CREATE_SEARCH: &str = "Create search index…";
    pub const REFRESH_SEARCH_HINT: &str = "Read the search indexes and their status again";
    #[must_use]
    pub fn search_indexes(count: f64) -> String {
        counted(count, "search index", "search indexes")
    }
    #[must_use]
    pub fn being_built(count: f64) -> String {
        format!("{} being built", js_number_text(count))
    }
    #[must_use]
    pub fn not_working(count: f64) -> String {
        format!("{} not working", js_number_text(count))
    }
    pub const NO_SEARCH_INDEXES: &str = "none yet: they are what $search and $vectorSearch query";
    pub mod search_columns {
        pub const NAME: &str = "Name";
        pub const TYPE: &str = "Type";
        pub const STATUS: &str = "Status";
        pub const QUERYABLE: &str = "Queryable";
        pub const DEFINITION: &str = "Definition";
    }

    /// The hint of a status of a search index, when it has one.
    #[must_use]
    pub fn status_hint(status: &str) -> Option<&'static str> {
        match status {
            "READY" => Some("Built: queries use it"),
            "PENDING" => Some("Waiting to be built"),
            "BUILDING" => Some("Being built: until it is ready, queries use the previous definition, if any"),
            "FAILED" => Some("The build failed: see the message in the details"),
            "STALE" => Some(
                "Queryable, but no longer kept up to date (e.g. the oplog moved past it): it returns stale results",
            ),
            "DELETING" => Some("Being dropped"),
            "DOES_NOT_EXIST" => Some("The index can no longer be found"),
            _ => None,
        }
    }

    #[must_use]
    pub fn staged(status: &str) -> String {
        format!("new definition {status}")
    }
    pub const STAGED_HINT: &str = "A new definition is being built: queries use the previous one until it is ready";
    pub const QUERYABLE: &str = "✓";
    pub const QUERYABLE_HINT: &str = "Queries can use this index";
    pub const NOT_QUERYABLE: &str = "✕";
    pub const NOT_QUERYABLE_HINT: &str = "Queries on this index return no results yet";
    pub const EDIT_SEARCH_HINT: &str = "Change the definition of the index: it is built again in the background";
    pub const READ_ONLY: &str = "Read-only";
}

pub mod inspect {
    pub const EMPTY: &str = "Select an index to see its definition.";
    pub const DEFINITION: &str = "Definition";
    pub const COMMAND: &str = "Command";
    pub const COPY: &str = "Copy";
    pub const COPY_HINT: &str = "Copy the mongosh command that creates this index";
    pub const USAGE_BY_MEMBER: &str = "Usage by member";
    #[must_use]
    pub fn member_uses(member: &str, uses: &str, since: &str) -> String {
        format!("{member}: {uses} since {since}")
    }
    pub const MESSAGE: &str = "Message";
    pub const STATUS_BY_HOST: &str = "Status by host";
    pub const QUERYABLE: &str = "queryable";
    pub const UNKNOWN_STATUS: &str = "unknown status";
}

pub mod summary {
    use super::*;
    pub const DYNAMIC: &str = "dynamic mapping: every field";
    #[must_use]
    pub fn dynamic_plus(fields: &str) -> String {
        format!("dynamic mapping, plus {fields}")
    }
    #[must_use]
    pub fn fields(count: f64, fields: &str) -> String {
        format!("{}: {fields}", counted(count, "field", "fields"))
    }
    pub const NO_FIELD: &str = "no field mapped";
    #[must_use]
    pub fn analyzer(name: &str) -> String {
        format!("analyzer {name}")
    }
    #[must_use]
    pub fn search_analyzer(name: &str) -> String {
        format!("search analyzer {name}")
    }
    #[must_use]
    pub fn custom_analyzers(count: f64) -> String {
        format!("{} custom {}", js_number_text(count), if count == 1.0 { "analyzer" } else { "analyzers" })
    }
    pub const SYNONYMS: &str = "synonyms";
    pub const STORED_SOURCE: &str = "stored source";
    #[must_use]
    pub fn dimensions(count: &str) -> String {
        format!("{count} dims")
    }
    #[must_use]
    pub fn quantization(name: &str) -> String {
        format!("{name} quantization")
    }
    pub const NO_VECTOR: &str = "no vector field";
    #[must_use]
    pub fn filter(paths: &str) -> String {
        format!("filter: {paths}")
    }
}

pub mod create {
    #[must_use]
    pub fn title(collection: &str) -> String {
        format!("Create index · {collection}")
    }
    pub const BUTTON: &str = "Create index";
    #[must_use]
    pub fn plan(name: &str) -> String {
        format!("Create index {name}")
    }
    #[must_use]
    pub fn created(name: &str) -> String {
        format!("Created index {name}.")
    }
    pub const IDENTICAL: &str = "An identical index already exists: nothing was created.";
    pub const NO_KEYS: &str = "Keys: enter the fields to index, e.g. { status: 1, age: -1 }";
    pub const KEYS_NOT_OBJECT: &str = "Keys must be an object";
    pub const OPTIONS_NOT_OBJECT: &str = "Options must be an object";
}

pub mod edit {
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Edit index · {name}")
    }
    pub const BUTTON: &str = "Save changes";
    #[must_use]
    pub fn gone(name: &str) -> String {
        format!("The index {name} no longer exists.")
    }
    #[must_use]
    pub fn unchanged(name: &str) -> String {
        format!("No changes to the index {name}.")
    }
    pub const HIDDEN: &str = "hidden";
    pub const UNHIDDEN: &str = "no longer hidden";
    #[must_use]
    pub fn expires(amount: &str) -> String {
        format!("documents expire after {amount}")
    }
    #[must_use]
    pub fn modified(name: &str, parts: &[&str]) -> String {
        format!("Index {name}: {}.", parts.join(", "))
    }
    #[must_use]
    pub fn recreate_title(name: &str, collection: &str) -> String {
        format!("Drop and recreate the index {name} of {collection}?")
    }
    #[must_use]
    pub fn recreate_text(changed: &str, unique: bool) -> String {
        format!(
            "MongoDB can't change the {changed} of an existing index: it is dropped and built again with the new definition. Building reads the whole collection, and until it ends queries can't use the index{}.",
            if unique { " and duplicate values aren't rejected" } else { "" }
        )
    }
    pub const RECREATE_BUTTON: &str = "Drop and recreate";
    #[must_use]
    pub fn created_and_dropped(name: &str, old: &str) -> String {
        format!("Created index {name} and dropped {old}.")
    }
    #[must_use]
    pub fn recreated(name: &str) -> String {
        format!("Recreated index {name}.")
    }
    #[must_use]
    pub fn restored(name: &str) -> String {
        format!("The index {name} was created again as it was.")
    }
    #[must_use]
    pub fn not_restored(name: &str, error: &str) -> String {
        format!("The index {name} was dropped and could not be created again as it was ({error}). Its definition:")
    }
    #[must_use]
    pub fn plan(name: &str) -> String {
        format!("Change index {name}")
    }
}

pub mod dialog {
    use super::*;
    pub const FORM: &str = "Form";
    pub const FORM_HINT: &str = "Fields, types and the common options";
    pub const TEXT: &str = "Text";
    pub const TEXT_HINT: &str = "The keys and options as createIndex takes them";
    pub const MODES: &str = "Form or Text";
    pub const FIELDS: &str = "Fields";
    #[must_use]
    pub fn field_label(row: f64) -> String {
        format!("Field {}", js_number_text(row))
    }
    #[must_use]
    pub fn type_label(row: f64) -> String {
        format!("Direction or type of field {}", js_number_text(row))
    }
    #[must_use]
    pub fn weight_label(row: f64) -> String {
        format!("Weight of field {}", js_number_text(row))
    }
    pub const TTL_VALUE: &str = "TTL: after how long";
    pub const TTL_UNIT: &str = "TTL: unit";
    pub const FIELD_PLACEHOLDER: &str = "field, nested.field or $** for every field";
    /// The label of a direction of a field, when it has one: `1 (ascending)`, `-1 (descending)`.
    #[must_use]
    pub fn type_label_of(value: &str) -> Option<&'static str> {
        match value {
            "1" => Some("1 (ascending)"),
            "-1" => Some("-1 (descending)"),
            _ => None,
        }
    }

    pub const WEIGHT_PLACEHOLDER: &str = "weight";
    pub const UP: &str = "Move up: the order of the fields is part of the index";
    pub const DOWN: &str = "Move down";
    pub const REMOVE: &str = "Remove the field";
    pub const ADD_FIELD: &str = "+ Field";
    pub const ADD_FIELD_HINT: &str = "Add a field: a compound index follows the order of its fields";
    pub const OPTIONS: &str = "Options";
    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "generated from the fields";
    pub const UNIQUE: &str = "Unique";
    pub const UNIQUE_HINT: &str = "No two documents can have the same value in the indexed fields.";
    pub const SPARSE: &str = "Sparse";
    pub const SPARSE_HINT: &str = "Only documents that have the indexed fields are in the index.";
    pub const HIDDEN: &str = "Hidden";
    pub const HIDDEN_HINT: &str = "Kept up to date, but not used by queries.";
    pub const TTL: &str = "TTL";
    pub const TTL_BEFORE: &str = "Documents are deleted";
    pub const TTL_AFTER: &str = "after the date in the field.";
    pub const PARTIAL: &str = "Partial";
    pub const PARTIAL_PLACEHOLDER: &str = "{ status: \"active\" }";
    pub const COLLATION: &str = "Collation";
    pub const COLLATION_PLACEHOLDER: &str = "{ locale: \"en\", strength: 2 }";
    pub const LANGUAGE: &str = "Language";
    pub const LANGUAGE_PLACEHOLDER: &str = "english";
    pub const MORE: &str = "More options";
    pub const MORE_PLACEHOLDER: &str = "{ wildcardProjection: { … }, language_override: \"…\", bits: 26, … }";
    pub const KEYS: &str = "Keys";
    pub const KEYS_PLACEHOLDER: &str = "{ status: 1, createdAt: -1 }";
    pub const OPTIONS_PLACEHOLDER: &str =
        "{ unique: true, name: \"…\", expireAfterSeconds: 3600, partialFilterExpression: { … } }";
    pub const COMMAND: &str = "Command";
    pub const COPY: &str = "Copy command";
    pub const CANCEL: &str = "Cancel";
    pub const CLOSE: &str = "Close";
    pub const CLOSE_HINT: &str = "The index keeps being built: the Indexes section shows when it is done";
    pub const CREATING: &str = "Creating…";
    pub const SAVING: &str = "Saving…";
    #[must_use]
    pub fn named(name: &str) -> String {
        format!("The collection already has an index named {name}.")
    }
    #[must_use]
    pub fn same_keys(name: &str) -> String {
        format!(
            "The index {name} already has these keys: MongoDB takes a second one only with a different collation, partial filter, sparse or unique."
        )
    }
    #[must_use]
    pub fn large(documents: &str) -> String {
        format!(
            "The build reads the {documents} documents of the collection: it can take a while and loads the server."
        )
    }
    pub const NO_CHANGES: &str = "No changes yet.";
    pub const IN_PLACE: &str = "Applied to the existing index: nothing is built again.";
    #[must_use]
    pub fn rebuild(changed: &str) -> String {
        format!(
            "MongoDB can't change the {changed} of an existing index: it will be dropped and built again, after a confirmation."
        )
    }
    pub const NO_FIELD: &str = "Add at least one field to index.";
    #[must_use]
    pub fn twice(field: &str) -> String {
        format!("The field {field} is listed twice.")
    }
    #[must_use]
    pub fn weight(field: &str) -> String {
        format!("The weight of {field} must be a whole number from 1.")
    }
    pub const TTL_WRONG: &str = "TTL: enter after how long the documents expire.";
    pub const PARTIAL_EMPTY: &str = "Partial: enter the filter of the documents to index, e.g. { status: \"active\" }";
    pub const COLLATION_EMPTY: &str = "Collation: enter at least the locale, e.g. { locale: \"en\", strength: 2 }";
    #[must_use]
    pub fn parse_error(input: &str, message: &str) -> String {
        format!("{input}: {message}")
    }
    #[must_use]
    pub fn not_object(input: &str) -> String {
        format!("{input} must be an object, e.g. {{ … }}")
    }
    pub const NO_KEYS: &str = "Keys: enter the fields to index, e.g. { status: 1, createdAt: -1 }";
    pub const TEXT_ONLY: &str =
        "These keys can only be edited as text: the form takes a direction (1, -1) or an index type for each field.";
    pub mod inputs {
        pub const MORE: &str = "More options";
        pub const PARTIAL: &str = "Partial filter";
        pub const COLLATION: &str = "Collation";
        pub const KEYS: &str = "Keys";
        pub const OPTIONS: &str = "Options";
    }
}

pub mod hide {
    #[must_use]
    pub fn plan(name: &str, hidden: bool) -> String {
        format!("{} index {name}", if hidden { "Hide" } else { "Unhide" })
    }
    #[must_use]
    pub fn hidden_from_advice(name: &str, namespace: &str) -> String {
        format!(
            "The index {name} of {namespace} is hidden: queries no longer use it, but it is still kept up to date. Unhide it if something gets slower."
        )
    }
    #[must_use]
    pub fn used_again(name: &str, namespace: &str) -> String {
        format!("The index {name} of {namespace} is used again.")
    }
}

pub mod drop {
    #[must_use]
    pub fn title(name: &str, collection: &str) -> String {
        format!("Drop index {name} on {collection}?")
    }
    pub const TEXT: &str = "Queries that use it will fall back to other indexes or a collection scan. Hiding the index first lets you check the impact without losing it.";
    pub const BUTTON: &str = "Drop";
    #[must_use]
    pub fn dropped(name: &str, namespace: &str) -> String {
        format!("Dropped the index {name} of {namespace}.")
    }
}
