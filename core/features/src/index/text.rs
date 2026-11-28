//! Ported from `src/features/index/text.ts`
//! The text of the interface of the index area, word for word as its cards write it (R10.1). Each object of the
//! TypeScript `text` is a module; each text that takes values is a function.
#![allow(missing_docs)]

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

    pub const PARTIAL: &str = "partial";
}

pub mod wildcards {}

pub mod search {
    pub mod type_names {}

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

    #[must_use]
    pub fn create_title(collection: &str) -> String {
        format!("Create search index · {collection}")
    }
    #[must_use]
    pub fn edit_title(name: &str) -> String {
        format!("Edit search index · {name}")
    }
    pub const NAME: &str = "Name";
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
    pub const PATH: &str = "Path";
    pub const DIMENSIONS: &str = "Dimensions";
    pub const SIMILARITY: &str = "Similarity";
    pub const QUANTIZATION: &str = "Quantization";
    pub const QUANTIZATION_HINT: &str = "scalar or binary: smaller index, faster, a little less precise";
    pub const FILTER_FIELDS: &str = "Filter fields";
    pub const FILTER_FIELDS_HINT: &str = "Fields $vectorSearch can pre-filter on (its filter option)";
    pub const DEFINITION: &str = "Definition";
    pub const COMMAND: &str = "Command";
    #[must_use]
    pub fn fix_first(message: &str) -> String {
        format!("Fix the definition before changing it with the form: {message}")
    }
    pub const COPY: &str = "Copy command";
    pub const CANCEL: &str = "Cancel";
    pub const CREATE: &str = "Create search index";
    pub const SAVE: &str = "Save changes";
}

pub mod show {

    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the indexes of {collection}")
    }
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("Show the Indexes section of {collection}")
    }
    pub mod columns {
        pub const KEYS: &str = "Keys";
    }

    pub const NEVER_USED_MARK: &str = "never used";
    pub mod menu {}

    #[must_use]
    pub fn actions(name: &str) -> String {
        format!("Actions of {name}")
    }
    pub const ACTIONS_COLUMN: &str = "Actions";
    pub const SEARCH_TABLE: &str = "Search indexes of the collection";
    pub mod search_columns {
        pub const NAME: &str = "Name";
        pub const TYPE: &str = "Type";
        pub const STATUS: &str = "Status";
        pub const QUERYABLE: &str = "Queryable";
        pub const DEFINITION: &str = "Definition";
    }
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

    pub const NO_FIELD: &str = "no field mapped";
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

    pub const WEIGHT_PLACEHOLDER: &str = "weight";
    pub const UP: &str = "Move up: the order of the fields is part of the index";
    pub const DOWN: &str = "Move down";
    pub const REMOVE: &str = "Remove the field";
    pub const ADD_FIELD: &str = "+ Field";
    pub const ADD_FIELD_HINT: &str = "Add a field: a compound index follows the order of its fields";
    pub const OPTIONS: &str = "Options";
    pub const NAME: &str = "Name";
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
