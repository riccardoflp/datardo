//! Ported from `src/features/manage/text.ts`
//! The text of the manage area: the questions, confirmations, refusals and notifications of the features that create,
//! rename and drop databases and collections, and of the Definition and Validation sections.

use datardo_shared::text_units::group_thousands;

/// `1 document`, `1,234 documents`.
fn counted(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// `The connection ${name} is read-only.`
#[must_use]
pub fn read_only(name: &str) -> String {
    format!("The connection {name} is read-only.")
}

/// *This cannot be undone.*
pub const CANNOT_UNDO: &str = "This cannot be undone.";

/// *Creating a collection is not a write to documents: it is not in the undo history.*
pub const NOT_A_DOCUMENT_WRITE: &str =
    "Creating a collection is not a write to documents: it is not in the undo history.";

/// *No document is written: it is not in the undo history.*
pub const NOTHING_WRITTEN: &str = "No document is written: it is not in the undo history.";

/// The texts of `pick`.
pub mod pick {
    /// *Database*
    pub const DATABASE: &str = "Database";

    /// *Collection*
    pub const COLLECTION: &str = "Collection";

    /// *Choose*
    pub const BUTTON: &str = "Choose";
}

/// The texts of `names`.
pub mod names {
    /// *Enter a name*
    pub const EMPTY: &str = "Enter a name";

    /// *A database name cannot contain spaces or / \ . " $ * < > : | ?*
    pub const DATABASE_CHARACTERS: &str = "A database name cannot contain spaces or / \\ . \" $ * < > : | ?";

    /// *A database name is at most 63 bytes*
    pub const DATABASE_LENGTH: &str = "A database name is at most 63 bytes";

    /// *A collection name cannot contain $*
    pub const COLLECTION_DOLLAR: &str = "A collection name cannot contain $";

    /// *Names starting with "system." are reserved*
    pub const COLLECTION_SYSTEM: &str = "Names starting with \"system.\" are reserved";

    /// *A collection name cannot start or end with a dot*
    pub const COLLECTION_DOT: &str = "A collection name cannot start or end with a dot";

    /// *This database already exists*
    pub const DATABASE_EXISTS: &str = "This database already exists";

    /// *This collection already exists*
    pub const COLLECTION_EXISTS: &str = "This collection already exists";

    /// *A collection with this name already exists*
    pub const RENAME_EXISTS: &str = "A collection with this name already exists";
}

/// The texts of `createDatabase`.
pub mod create_database {
    /// *Create database*
    pub const TITLE: &str = "Create database";

    /// `Database name on ${connection}`
    #[must_use]
    pub fn database_field(connection: &str) -> String {
        format!("Database name on {connection}")
    }

    /// *Name of its first collection (MongoDB creates a database together with a collection)*
    pub const COLLECTION_FIELD: &str =
        "Name of its first collection (MongoDB creates a database together with a collection)";

    /// *Create*
    pub const BUTTON: &str = "Create";

    /// `Created the database ${database} with ${collection}.`
    #[must_use]
    pub fn created(database: &str, collection: &str) -> String {
        format!("Created the database {database} with {collection}.")
    }
}

/// The texts of `createCollection`.
pub mod create_collection {
    /// *Create collection*
    pub const PICK_TITLE: &str = "Create collection";

    /// `Create collection in ${database}`
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Create collection in {database}")
    }

    /// *Collection name*
    pub const NAME_FIELD: &str = "Collection name";

    /// *Options, optional: leave empty for a regular collection*
    pub const OPTIONS_FIELD: &str = "Options, optional: leave empty for a regular collection";

    /// *{ capped: true, size: 1048576 } or { timeseries: { timeField: "ts" } }*
    pub const PLACEHOLDER: &str = "{ capped: true, size: 1048576 }  or  { timeseries: { timeField: \"ts\" } }";

    /// *Create*
    pub const BUTTON: &str = "Create";

    /// `Options: ${message}`
    #[must_use]
    pub fn invalid_options(message: &str) -> String {
        format!("Options: {message}")
    }

    /// *Options must be an object*
    pub const NOT_AN_OBJECT: &str = "Options must be an object";

    /// `Created the collection ${namespace}.`
    #[must_use]
    pub fn created(namespace: &str) -> String {
        format!("Created the collection {namespace}.")
    }
}

/// The texts of `renameCollection`.
pub mod rename_collection {
    /// *Rename collection*
    pub const PICK_TITLE: &str = "Rename collection";

    /// `Rename collection ${namespace}`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Rename collection {namespace}")
    }

    /// *New name*
    pub const FIELD: &str = "New name";

    /// *Rename*
    pub const BUTTON: &str = "Rename";

    /// *Views cannot be renamed.*
    pub const VIEW: &str = "Views cannot be renamed.";

    /// `move what Datardo keeps for ${from} to ${to}`
    #[must_use]
    pub fn move_step(from: &str, to: &str) -> String {
        format!("move what Datardo keeps for {from} to {to}")
    }

    /// `Renamed ${from} to ${to}.`
    #[must_use]
    pub fn renamed(from: &str, to: &str) -> String {
        format!("Renamed {from} to {to}.")
    }
}

/// The texts of `dropCollection`.
pub mod drop_collection {
    /// *Drop collection*
    pub const PICK_TITLE: &str = "Drop collection";

    /// `Drop collection ${namespace}`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Drop collection {namespace}")
    }

    /// `Drop view ${namespace}?`
    #[must_use]
    pub fn view_title(namespace: &str) -> String {
        format!("Drop view {namespace}?")
    }

    /// *Deletes 1,204 documents and 3 indexes. This cannot be undone.*, each count left out when it is not known.
    #[must_use]
    pub fn deletes(documents: Option<f64>, indexes: Option<f64>) -> String {
        let parts: Vec<String> = [
            documents.map(|documents| super::counted(documents, "document", "documents")),
            indexes.map(|indexes| super::counted(indexes, "index", "indexes")),
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            "This cannot be undone.".to_owned()
        } else {
            format!("Deletes {}. This cannot be undone.", parts.join(" and "))
        }
    }

    /// *The documents of its source collection are not affected. This cannot be undone.*
    pub const VIEW: &str = "The documents of its source collection are not affected.\nThis cannot be undone.";

    /// *Drop*
    pub const BUTTON: &str = "Drop";

    /// `Dropped ${namespace}.`
    #[must_use]
    pub fn dropped(namespace: &str) -> String {
        format!("Dropped {namespace}.")
    }

    /// *Nothing is kept: a collection can be larger than the undo history may hold.*
    pub const CANNOT_UNDO: &str = "Nothing is kept: a collection can be larger than the undo history may hold.";
}

/// The texts of `dropDatabase`.
pub mod drop_database {
    /// *Drop database*
    pub const PICK_TITLE: &str = "Drop database";

    /// `Drop database ${database}`
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Drop database {database}")
    }

    /// *Deletes 12 collections with all their documents. This cannot be undone.*, the count left out when not known.
    #[must_use]
    pub fn deletes(collections: Option<f64>) -> String {
        match collections {
            None => "This cannot be undone.".to_owned(),
            Some(collections) => format!(
                "Deletes {} with all their documents. This cannot be undone.",
                super::counted(collections, "collection", "collections")
            ),
        }
    }

    /// *Drop*
    pub const BUTTON: &str = "Drop";

    /// `Dropped the database ${database}.`
    #[must_use]
    pub fn dropped(database: &str) -> String {
        format!("Dropped the database {database}.")
    }

    /// *Nothing is kept.*
    pub const CANNOT_UNDO: &str = "Nothing is kept.";
}

/// The texts of `definition`.
pub mod definition {
    /// `Invalid definition: ${message}`
    #[must_use]
    pub fn invalid(message: &str) -> String {
        format!("Invalid definition: {message}")
    }

    /// *The definition must be an object*
    pub const NOT_AN_OBJECT: &str = "The definition must be an object";

    /// *viewOn: the name of the source collection or view*
    pub const VIEW_ON: &str = "viewOn: the name of the source collection or view";

    /// *pipeline: an array of stages*
    pub const PIPELINE: &str = "pipeline: an array of stages";

    /// `Unknown field ${name}: a view has viewOn and pipeline`
    #[must_use]
    pub fn unknown_view_field(name: &str) -> String {
        format!("Unknown field {name}: a view has viewOn and pipeline")
    }

    /// `Unknown field ${name}: use validator, validationLevel, validationAction`
    #[must_use]
    pub fn unknown_rules_field(name: &str) -> String {
        format!("Unknown field {name}: use validator, validationLevel, validationAction")
    }

    /// *validator must be an object ({} removes the rules)*
    pub const VALIDATOR: &str = "validator must be an object ({} removes the rules)";

    /// *Views have no validation rules.*
    pub const NO_VALIDATION: &str = "Views have no validation rules.";

    /// `Not applied: ${message}`
    #[must_use]
    pub fn not_applied(message: &str) -> String {
        format!("Not applied: {message}")
    }
}

/// The texts of `editView`.
pub mod edit_view {
    /// `Save view ${namespace}`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Save view {namespace}")
    }

    /// `Saved view ${namespace}.`
    #[must_use]
    pub fn saved(namespace: &str) -> String {
        format!("Saved view {namespace}.")
    }

    /// *The definition is not a document, and the one before is not kept.*
    pub const CANNOT_UNDO: &str = "The definition is not a document, and the one before is not kept.";
}

/// The texts of `editValidation`.
pub mod edit_validation {
    /// `Apply the validation rules of ${namespace}`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Apply the validation rules of {namespace}")
    }

    /// `Applied the validation rules of ${namespace}.`
    #[must_use]
    pub fn applied(namespace: &str) -> String {
        format!("Applied the validation rules of {namespace}.")
    }

    /// *The rules are not a document, and those before are not kept.*
    pub const CANNOT_UNDO: &str = "The rules are not a document, and those before are not kept.";
}

/// The texts of `section`.
pub mod section {
    use crate::manage::text::counted;
    use datardo_shared::text_units::group_thousands;

    /// *Save*
    pub const SAVE: &str = "Save";

    /// *Ctrl+S*
    pub const SAVE_SHORTCUT: &str = "Ctrl+S";

    /// *Discard changes*
    pub const DISCARD: &str = "Discard changes";

    /// *Reload*
    pub const RELOAD: &str = "Reload";

    /// *Read-only*
    pub const READ_ONLY: &str = "Read-only";

    /// `Discard your changes to the definition of ${namespace}?`
    #[must_use]
    pub fn discard_title(namespace: &str) -> String {
        format!("Discard your changes to the definition of {namespace}?")
    }

    /// *Discard*
    pub const DISCARD_BUTTON: &str = "Discard";

    /// `The view ${namespace} no longer exists.`
    #[must_use]
    pub fn view_gone(namespace: &str) -> String {
        format!("The view {namespace} no longer exists.")
    }

    /// `The collection ${namespace} no longer exists.`
    #[must_use]
    pub fn collection_gone(namespace: &str) -> String {
        format!("The collection {namespace} no longer exists.")
    }

    /// *Reading…*
    pub const LOADING: &str = "Reading…";

    /// `Reading ${groupThousands(size)} documents to propose rules…`
    #[must_use]
    pub fn sampling(size: f64) -> String {
        format!("Reading {} documents to propose rules…", group_thousands(size))
    }

    /// `${collection} has no validation rules: this $jsonSchema was generated from ` + `${counted(sampled, 'document', 'documents')}. Review it, then save (Ctrl+S) to apply it. ` + 'validationAction "warn" only logs invalid documents.'
    #[must_use]
    pub fn generated(collection: &str, sampled: f64) -> String {
        format!(
            "{collection} has no validation rules: this $jsonSchema was generated from {}. Review it, then save (Ctrl+S) to apply it. validationAction \"warn\" only logs invalid documents.",
            counted(sampled, "document", "documents")
        )
    }

    /// `${collection} has no validation rules.`
    #[must_use]
    pub fn no_rules(collection: &str) -> String {
        format!("{collection} has no validation rules.")
    }

    /// `Discard your changes to the validation rules of ${namespace}?`
    #[must_use]
    pub fn discard_rules_title(namespace: &str) -> String {
        format!("Discard your changes to the validation rules of {namespace}?")
    }

    /// *Edit view definition*
    pub const PICK_VIEW: &str = "Edit view definition";

    /// *Edit validation rules*
    pub const PICK_COLLECTION: &str = "Edit validation rules";

    /// `Show the definition of ${namespace}`
    #[must_use]
    pub fn definition_title(namespace: &str) -> String {
        format!("Show the definition of {namespace}")
    }

    /// `Show the validation rules of ${namespace}`
    #[must_use]
    pub fn validation_title(namespace: &str) -> String {
        format!("Show the validation rules of {namespace}")
    }
}

/// The buttons of the section bar, and the Cancel of the question of Reload.
pub mod sections {
    /// *Definition*
    pub const DEFINITION: &str = "Definition";

    /// *Validation*
    pub const VALIDATION: &str = "Validation";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";
}

/// The texts of `commands`.
pub mod commands {
    /// *Create database…*
    pub const CREATE_DATABASE: &str = "Create database…";

    /// *Create collection…*
    pub const CREATE_COLLECTION: &str = "Create collection…";

    /// *Rename collection…*
    pub const RENAME_COLLECTION: &str = "Rename collection…";

    /// *Drop collection…*
    pub const DROP_COLLECTION: &str = "Drop collection…";

    /// *Drop database…*
    pub const DROP_DATABASE: &str = "Drop database…";

    /// *Edit view definition…*
    pub const DEFINITION: &str = "Edit view definition…";

    /// *Save view definition*
    pub const EDIT_VIEW: &str = "Save view definition";

    /// *Edit validation rules…*
    pub const VALIDATION: &str = "Edit validation rules…";

    /// *Save validation rules*
    pub const EDIT_VALIDATION: &str = "Save validation rules";
}
