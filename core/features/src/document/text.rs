//! Ported from `src/features/document/text.ts`
//! The text of the interface of the document area, word for word as its cards write it (R10.1), with Datardo's numbers
//! written with a comma every three digits (`1,204`).

use datardo_shared::text_units::group_thousands;

/// `3 documents`, `1 document`.
#[must_use]
pub fn documents_text(count: f64) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { "document" } else { "documents" })
}

/// *12 documents match the filter.*, *1 document matches the filter.*, *No documents match the filter.*
fn match_text(count: f64) -> String {
    if count == 0.0 {
        return "No documents match the filter.".to_owned();
    }
    if count == 1.0 {
        "1 document matches the filter.".to_owned()
    } else {
        format!("{} documents match the filter.", group_thousands(count))
    }
}

/// *The connection Local is read-only.*
fn read_only_text(name: &str) -> String {
    format!("The connection {name} is read-only.")
}

const NOT_FOUND: &str = "Document not found: it may have been deleted.";
const NOT_FOUND_ALREADY: &str = "Document not found: it may have been deleted already.";
const NOT_A_DOCUMENT: &str = "A document must be an object { … }";
const EMPTY_FILTER_DETAIL: &str = "The filter is empty, so every document of the collection is affected.";

/// The texts of `commands`.
pub mod commands {
    /// *Inspect document*
    pub const INSPECT: &str = "Inspect document";

    /// *Open document in a tab*
    pub const OPEN: &str = "Open document in a tab";

    /// *Edit value*
    pub const INLINE_EDIT: &str = "Edit value";

    /// *Save document*
    pub const SAVE: &str = "Save document";

    /// *Insert documents…*
    pub const INSERT: &str = "Insert documents…";

    /// *Duplicate document…*
    pub const DUPLICATE: &str = "Duplicate document…";

    /// *Delete document*
    pub const DELETE: &str = "Delete document";

    /// *Update many…*
    pub const UPDATE_MANY: &str = "Update many…";

    /// *Delete many…*
    pub const DELETE_MANY: &str = "Delete many…";
}

/// The texts of `refusals`.
pub mod refusals {

    /// *The connection Local is read-only.*
    #[must_use]
    pub fn read_only(name: &str) -> String {
        super::read_only_text(name)
    }

    /// *Views are read-only.*
    pub const VIEW: &str = "Views are read-only.";

    /// *Document not found: it may have been deleted.*
    pub const NOT_FOUND: &str = super::NOT_FOUND;

    /// *Document not found: it may have been deleted already.*
    pub const NOT_FOUND_ALREADY: &str = super::NOT_FOUND_ALREADY;

    /// *A document must be an object { … }*
    pub const NOT_A_DOCUMENT: &str = super::NOT_A_DOCUMENT;

    /// `Invalid document: ${message}`
    #[must_use]
    pub fn invalid_document(message: &str) -> String {
        format!("Invalid document: {message}")
    }
}

/// The texts of `undo`.
pub mod undo {
    use crate::document::text::documents_text;

    /// *It can be undone from the Undo history.*
    pub const RECORDED: &str = "It can be undone from the Undo history.";

    /// *The undo history is off for this connection: this can't be undone.*
    pub const OFF: &str = "The undo history is off for this connection: this can't be undone.";

    /// `This can't be undone: the undo history keeps operations of up to ${documentsText(most)}.`
    #[must_use]
    pub fn over_limit(most: f64) -> String {
        format!("This can't be undone: the undo history keeps operations of up to {}.", documents_text(most))
    }

    /// *Nothing is written, so there is nothing to undo.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written, so there is nothing to undo.";
}

/// *Copied to the clipboard*
pub const COPIED: &str = "Copied to the clipboard";

/// The texts of `copy`.
pub mod copy {
    /// *Copy value*
    pub const VALUE: &str = "Copy value";

    /// *Copy field path*
    pub const PATH: &str = "Copy field path";
}

/// The texts of `inlineEdit`.
pub mod inline_edit {
    /// *Enter to save · Shift+Enter new line · Esc to cancel*
    pub const HINT: &str = "Enter to save · Shift+Enter new line · Esc to cancel";

    /// `Edit ${path} of ${id}`
    #[must_use]
    pub fn title(path: &str, id: &str) -> String {
        format!("Edit {path} of {id}")
    }

    /// *Save*
    pub const BUTTON: &str = "Save";

    /// `${path} was changed to ${value} in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn changed(path: &str, value: &str) -> String {
        format!("{path} was changed to {value} in the database after it was loaded. Overwrite it?")
    }

    /// `${path} was removed in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn removed(path: &str) -> String {
        format!("{path} was removed in the database after it was loaded. Overwrite it?")
    }

    /// *Overwrite*
    pub const OVERWRITE: &str = "Overwrite";

    /// *Not saved: the value changed in the database.*
    pub const NOT_SAVED: &str = "Not saved: the value changed in the database.";

    /// *_id cannot be changed.*
    pub const ID: &str = "_id cannot be changed.";

    /// `${path} changed again in the database: refresh and retry.`
    #[must_use]
    pub fn changed_again(path: &str) -> String {
        format!("{path} changed again in the database: refresh and retry.")
    }
}

/// The texts of `save`.
pub mod save {
    /// `Edit document ${id}`
    #[must_use]
    pub fn title(id: &str) -> String {
        format!("Edit document {id}")
    }

    /// *This document was changed in the database after you opened it.*
    pub const CHANGED: &str = "This document was changed in the database after you opened it.";

    /// *Overwrite replaces those changes with yours. Revert loads the latest version instead.*
    pub const CHANGED_DETAIL: &str =
        "Overwrite replaces those changes with yours. Revert loads the latest version instead.";

    /// *Overwrite*
    pub const OVERWRITE: &str = "Overwrite";

    /// *This document was deleted from the database after you opened it.*
    pub const DELETED: &str = "This document was deleted from the database after you opened it.";

    /// *Insert again*
    pub const INSERT_AGAIN: &str = "Insert again";

    /// *_id cannot be changed. Use Duplicate to create a copy with a new _id.*
    pub const ID: &str = "_id cannot be changed. Use Duplicate to create a copy with a new _id.";
}

/// The texts of `insert`.
pub mod insert {
    use crate::document::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Insert into ${collection}`
    #[must_use]
    pub fn title(collection: &str) -> String {
        format!("Insert into {collection}")
    }

    /// *One document { … } or several [ { … }, { … } ], in mongosh syntax or Extended JSON: paste what Copy gives. ObjectId(…), ISODate(…) and NumberLong(…) keep their types; without _id one is generated.*
    pub const HINT: &str = "One document { … } or several [ { … }, { … } ], in mongosh syntax or Extended JSON: paste what Copy gives. ObjectId(…), ISODate(…) and NumberLong(…) keep their types; without _id one is generated.";

    /// `${groupThousands(count)} document(s) to insert`
    #[must_use]
    pub fn to_insert(count: f64) -> String {
        format!("{} document(s) to insert", group_thousands(count))
    }

    /// (count > 1 ? `Insert ${groupThousands(count)} documents` : 'Insert')
    #[must_use]
    pub fn button(count: f64) -> String {
        if count > 1.0 { format!("Insert {} documents", group_thousands(count)) } else { "Insert".to_owned() }
    }

    /// *Inserting…*
    pub const INSERTING: &str = "Inserting…";

    /// *Template*
    pub const TEMPLATE: &str = "Template";

    /// *Start from the fields most documents of the collection have*
    pub const TEMPLATE_TOOLTIP: &str = "Start from the fields most documents of the collection have";

    /// *Open in a tab*
    pub const OPEN_IN_TAB: &str = "Open in a tab";

    /// *Edit in a document tab instead: saving it (Ctrl+S) inserts the document*
    pub const OPEN_IN_TAB_TOOLTIP: &str = "Edit in a document tab instead: saving it (Ctrl+S) inserts the document";

    /// *A document tab inserts one document: use Insert for several*
    pub const OPEN_IN_TAB_SEVERAL: &str = "A document tab inserts one document: use Insert for several";

    /// *Keep open*
    pub const KEEP_OPEN: &str = "Keep open";

    /// *Stay open after inserting, to insert more*
    pub const KEEP_OPEN_TOOLTIP: &str = "Stay open after inserting, to insert more";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// *Insert document*
    pub const PLAN_ONE: &str = "Insert document";

    /// `Insert ${groupThousands(count)} documents`
    #[must_use]
    pub fn plan_many(count: f64) -> String {
        format!("Insert {} documents", group_thousands(count))
    }

    /// `Inserted document ${id} into ${collection}.`
    #[must_use]
    pub fn inserted_one(id: &str, collection: &str) -> String {
        format!("Inserted document {id} into {collection}.")
    }

    /// `Inserted ${groupThousands(count)} documents into ${collection}.`
    #[must_use]
    pub fn inserted_many(count: f64, collection: &str) -> String {
        format!("Inserted {} documents into {collection}.", group_thousands(count))
    }

    /// `Inserted ${documentsText(count)} into ${collection}.`
    #[must_use]
    pub fn inserted_count(count: f64, collection: &str) -> String {
        format!("Inserted {} into {collection}.", documents_text(count))
    }

    /// `Inserted ${groupThousands(inserted)} of ${groupThousands(count)} documents into ${collection}.`
    #[must_use]
    pub fn inserted_some(inserted: f64, count: f64, collection: &str) -> String {
        format!("Inserted {} of {} documents into {collection}.", group_thousands(inserted), group_thousands(count))
    }

    /// `Inserted ${groupThousands(inserted)} of ${groupThousands(count)} documents, then: ${error}`
    #[must_use]
    pub fn inserted_then(inserted: f64, count: f64, error: &str) -> String {
        format!("Inserted {} of {} documents, then: {error}", group_thousands(inserted), group_thousands(count))
    }

    /// *. Remove _id to insert a copy with a new one.*
    pub const DUPLICATE_ID: &str = ". Remove _id to insert a copy with a new one.";
}

/// The texts of `insertFromTab`.
pub mod insert_from_tab {
    /// `Inserted document ${id}`
    #[must_use]
    pub fn inserted(id: &str) -> String {
        format!("Inserted document {id}")
    }
}

/// The texts of `parse`.
pub mod parse {
    use datardo_shared::text_units::js_number_text;

    /// *Enter a document, e.g. { name: "Ada" }*
    pub const EMPTY: &str = "Enter a document, e.g. { name: \"Ada\" }";

    /// *The array is empty: add the documents to insert*
    pub const EMPTY_ARRAY: &str = "The array is empty: add the documents to insert";

    /// *A document must be an object { … }*
    pub const NOT_A_DOCUMENT: &str = super::NOT_A_DOCUMENT;

    /// `Item ${String(index)} is not a document: each must be an object { … }`
    #[must_use]
    pub fn item(index: f64) -> String {
        format!("Item {} is not a document: each must be an object {{ … }}", js_number_text(index))
    }
}

/// The texts of `duplicate`.
pub mod duplicate {
    /// *Duplicate document*
    pub const TITLE: &str = "Duplicate document";

    /// *Insert a copy without _id*
    pub const TOOLTIP: &str = "Insert a copy without _id";

    /// *Duplicate…*
    pub const MENU: &str = "Duplicate…";
}

/// The texts of `delete`.
pub mod delete {
    /// `Delete document ${id}`
    #[must_use]
    pub fn title(id: &str) -> String {
        format!("Delete document {id}")
    }

    /// `Delete document ${id} from ${collection}?`
    #[must_use]
    pub fn question(id: &str, collection: &str) -> String {
        format!("Delete document {id} from {collection}?")
    }

    /// *Delete*
    pub const BUTTON: &str = "Delete";

    /// `Deleted document ${id} from ${collection}.`
    #[must_use]
    pub fn deleted(id: &str, collection: &str) -> String {
        format!("Deleted document {id} from {collection}.")
    }

    /// `Delete failed: ${error}`
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Delete failed: {error}")
    }
}

/// The texts of `deleteSelected`.
pub mod delete_selected {
    use crate::document::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Delete ${documentsText(count)} ${ids}`
    #[must_use]
    pub fn title(count: f64, ids: &str) -> String {
        format!("Delete {} {ids}", documents_text(count))
    }

    /// `Delete ${documentsText(count)} from ${collection}?`
    #[must_use]
    pub fn question(count: f64, collection: &str) -> String {
        format!("Delete {} from {collection}?", documents_text(count))
    }

    /// `The ${groupThousands(count)} documents selected in the table.`
    #[must_use]
    pub fn selected(count: f64) -> String {
        format!("The {} documents selected in the table.", group_thousands(count))
    }

    /// `Delete ${documentsText(count)}…`
    #[must_use]
    pub fn entry(count: f64) -> String {
        format!("Delete {}…", documents_text(count))
    }

    /// *After a confirmation (Delete)*
    pub const TOOLTIP: &str = "After a confirmation (Delete)";

    /// `Deleted ${documentsText(count)} from ${collection}.`
    #[must_use]
    pub fn deleted(count: f64, collection: &str) -> String {
        format!("Deleted {} from {collection}.", documents_text(count))
    }

    /// `Deleted ${groupThousands(deleted)} of ${groupThousands(count)} documents from ${collection}: the others were already gone.`
    #[must_use]
    pub fn deleted_some(deleted: f64, count: f64, collection: &str) -> String {
        format!(
            "Deleted {} of {} documents from {collection}: the others were already gone.",
            group_thousands(deleted),
            group_thousands(count)
        )
    }
}

/// The texts of `many`.
pub mod many {
    /// *{ } — no filter: every document of the collection*
    pub const NO_FILTER: &str = "{ }  — no filter: every document of the collection";

    /// *Counting matching documents…*
    pub const COUNTING: &str = "Counting matching documents…";

    /// *12 documents match the filter.*, *1 document matches the filter.*, *No documents match the filter.*
    #[must_use]
    pub fn match_(count: f64) -> String {
        super::match_text(count)
    }

    /// *The filter is empty, so every document of the collection is affected.*
    pub const EMPTY_FILTER_DETAIL: &str = super::EMPTY_FILTER_DETAIL;

    /// *Invalid query syntax — check the highlighted field.*
    pub const INVALID_FILTER: &str = "Invalid query syntax — check the highlighted field.";

    /// `Filter: ${message}`
    #[must_use]
    pub fn filter_problem(message: &str) -> String {
        format!("Filter: {message}")
    }
}

/// The texts of `updateMany`.
pub mod update_many {
    use crate::document::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Update many · ${collection}`
    #[must_use]
    pub fn form(collection: &str) -> String {
        format!("Update many · {collection}")
    }

    /// *Update many…*
    pub const ENTRY: &str = "Update many…";

    /// *Update every document matching the filter*
    pub const TOOLTIP: &str = "Update every document matching the filter";

    /// *Update*
    pub const FIELD: &str = "Update";

    /// *{ $set: { status: "archived" }, $inc: { version: 1 } }*
    pub const PLACEHOLDER: &str = "{ $set: { status: \"archived\" }, $inc: { version: 1 } }";

    /// *Continue*
    pub const CONTINUE: &str = "Continue";

    /// *Enter the changes, e.g. { $set: { field: "value" } }*
    pub const EMPTY: &str = "Enter the changes, e.g. { $set: { field: \"value\" } }";

    /// *Update: use update operators like { $set: { field: "value" } } (a plain document would replace whole documents)*
    pub const OPERATORS: &str = "Update: use update operators like { $set: { field: \"value\" } } (a plain document would replace whole documents)";

    /// *Update: a pipeline is a list of stages like { $set: { … } }*
    pub const PIPELINE: &str = "Update: a pipeline is a list of stages like { $set: { … } }";

    /// `Update: ${message}`
    #[must_use]
    pub fn problem(message: &str) -> String {
        format!("Update: {message}")
    }

    /// `Update many ${filter} with ${update}`
    #[must_use]
    pub fn title(filter: &str, update: &str) -> String {
        format!("Update many {filter} with {update}")
    }

    /// `Update ${documentsText(count)}`
    #[must_use]
    pub fn button(count: f64) -> String {
        format!("Update {}", documents_text(count))
    }

    /// `Update all ${groupThousands(count)} documents of ${collection}?`
    #[must_use]
    pub fn all(count: f64, collection: &str) -> String {
        format!("Update all {} documents of {collection}?", group_thousands(count))
    }

    /// *Update all*
    pub const ALL_BUTTON: &str = "Update all";

    /// `Updated ${collection}: ${groupThousands(matched)} matched, ${groupThousands(modified)} modified.`
    #[must_use]
    pub fn updated(collection: &str, matched: f64, modified: f64) -> String {
        format!("Updated {collection}: {} matched, {} modified.", group_thousands(matched), group_thousands(modified))
    }

    /// `Updated ${collection}: ${groupThousands(matched)} matched.`
    #[must_use]
    pub fn matched(collection: &str, matched: f64) -> String {
        format!("Updated {collection}: {} matched.", group_thousands(matched))
    }
}

/// The texts of `updateSelected`.
pub mod update_selected {
    use crate::document::text::documents_text;

    /// `Update ${documentsText(count)}…`
    #[must_use]
    pub fn entry(count: f64) -> String {
        format!("Update {}…", documents_text(count))
    }

    /// *Update many, with the filter on their _id*
    pub const TOOLTIP: &str = "Update many, with the filter on their _id";
}

/// The texts of `deleteMany`.
pub mod delete_many {
    use crate::document::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Delete many · ${collection}`
    #[must_use]
    pub fn form(collection: &str) -> String {
        format!("Delete many · {collection}")
    }

    /// *Delete many…*
    pub const ENTRY: &str = "Delete many…";

    /// *Delete every document matching the filter*
    pub const TOOLTIP: &str = "Delete every document matching the filter";

    /// `Delete many ${filter}`
    #[must_use]
    pub fn title(filter: &str) -> String {
        format!("Delete many {filter}")
    }

    /// `Delete ${documentsText(count)}`
    #[must_use]
    pub fn button(count: f64) -> String {
        format!("Delete {}", documents_text(count))
    }

    /// `Delete all ${groupThousands(count)} documents of ${collection}?`
    #[must_use]
    pub fn all(count: f64, collection: &str) -> String {
        format!("Delete all {} documents of {collection}?", group_thousands(count))
    }

    /// *Delete all*
    pub const ALL_BUTTON: &str = "Delete all";

    /// `Deleted ${documentsText(count)} from ${collection}.`
    #[must_use]
    pub fn deleted(count: f64, collection: &str) -> String {
        format!("Deleted {} from {collection}.", documents_text(count))
    }
}

/// The texts of `restore`.
pub mod restore {
    use datardo_shared::text_units::group_thousands;

    /// `The connection ${name} is read-only: nothing can be restored through it.`
    #[must_use]
    pub fn read_only(name: &str) -> String {
        format!("The connection {name} is read-only: nothing can be restored through it.")
    }

    /// *The connection no longer exists.*
    pub const NOT_CONNECTED: &str = "The connection no longer exists.";

    /// *Only a version whose fields are all known can be restored.*
    pub const PARTIAL: &str = "Only a version whose fields are all known can be restored.";

    /// *The document is already as it was in this version.*
    pub const SAME: &str = "The document is already as it was in this version.";

    /// `Restore ${id} as of ${at}`
    #[must_use]
    pub fn title(id: &str, at: &str) -> String {
        format!("Restore {id} as of {at}")
    }

    /// `Restore ${id} as of ${at}?`
    #[must_use]
    pub fn question(id: &str, at: &str) -> String {
        format!("Restore {id} as of {at}?")
    }

    /// `It replaces the document as it is now in ${namespace}: ${differing === 1 ? '1 field differs.' : `${groupThousands(differing)} fields differ.`}`
    #[must_use]
    pub fn replaces(namespace: &str, differing: f64) -> String {
        format!(
            "It replaces the document as it is now in {namespace}: {}",
            if differing == 1.0 {
                "1 field differs.".to_owned()
            } else {
                format!("{} fields differ.", group_thousands(differing))
            }
        )
    }

    /// *Restore*
    pub const BUTTON: &str = "Restore";

    /// `Insert ${id} as of ${at} again?`
    #[must_use]
    pub fn insert_question(id: &str, at: &str) -> String {
        format!("Insert {id} as of {at} again?")
    }

    /// `The document was deleted: it is inserted again in ${namespace}.`
    #[must_use]
    pub fn insert_detail(namespace: &str) -> String {
        format!("The document was deleted: it is inserted again in {namespace}.")
    }

    /// *Insert again*
    pub const INSERT_BUTTON: &str = "Insert again";

    /// `Restored ${id} as of ${at}.`
    #[must_use]
    pub fn restored(id: &str, at: &str) -> String {
        format!("Restored {id} as of {at}.")
    }

    /// `Inserted ${id} as of ${at} again.`
    #[must_use]
    pub fn inserted(id: &str, at: &str) -> String {
        format!("Inserted {id} as of {at} again.")
    }

    /// *Restore failed: The document was deleted meanwhile: restore again to insert it.*
    pub const DELETED_MEANWHILE: &str =
        "Restore failed: The document was deleted meanwhile: restore again to insert it.";

    /// `Restore failed: ${error}`
    #[must_use]
    pub fn failed(error: &str) -> String {
        format!("Restore failed: {error}")
    }
}

/// The texts of `inspect`.
pub mod inspect {
    use datardo_shared::text_units::group_thousands;

    /// *Select a document to inspect it.*
    pub const NOTHING: &str = "Select a document to inspect it.";

    /// *More actions*
    pub const MORE: &str = "More actions";

    /// *Document actions*
    pub const TOOLBAR: &str = "Document actions";

    /// `${groupThousands(count)} documents selected`
    #[must_use]
    pub fn several(count: f64) -> String {
        format!("{} documents selected", group_thousands(count))
    }

    /// *Previous document*
    pub const PREVIOUS: &str = "Previous document";

    /// *Next document*
    pub const NEXT: &str = "Next document";

    /// *Expand all*
    pub const EXPAND_ALL: &str = "Expand all";

    /// *Collapse all*
    pub const COLLAPSE_ALL: &str = "Collapse all";

    /// *Tree*
    pub const TREE: &str = "Tree";

    /// *Text*
    pub const TEXT: &str = "Text";

    /// *Copy as*
    pub const COPY_AS: &str = "Copy as";

    /// *Open in a tab*
    pub const OPEN_IN_TAB: &str = "Open in a tab";

    /// *Duplicate…*
    pub const DUPLICATE: &str = "Duplicate…";

    /// *Delete document*
    pub const DELETE: &str = "Delete document";

    /// *Go from here*
    pub const GO_FROM_HERE: &str = "Go from here";

    /// *History*
    pub const HISTORY: &str = "History";

    /// *Not available: the document has no _id (excluded by the projection?)*
    pub const NO_ID: &str = "Not available: the document has no _id (excluded by the projection?)";

    /// `Document ${groupThousands(position)} · ${id}`
    #[must_use]
    pub fn tooltip(position: f64, id: &str) -> String {
        format!("Document {} · {id}", group_thousands(position))
    }

    /// `${groupThousands(count)} ${count === 1 ? 'field' : 'fields'}`
    #[must_use]
    pub fn fields(count: f64) -> String {
        format!("{} {}", group_thousands(count), if count == 1.0 { "field" } else { "fields" })
    }

    /// `${groupThousands(count)} ${count === 1 ? 'item' : 'items'}`
    #[must_use]
    pub fn items(count: f64) -> String {
        format!("{} {}", group_thousands(count), if count == 1.0 { "item" } else { "items" })
    }
}

/// The texts of `open`.
pub mod open {
    use datardo_shared::text_units::js_number_text;

    /// `New document ${String(number)}`
    #[must_use]
    pub fn new_document(number: f64) -> String {
        format!("New document {}", js_number_text(number))
    }

    /// *Save*
    pub const SAVE: &str = "Save";

    /// *Insert*
    pub const INSERT: &str = "Insert";

    /// *Revert*
    pub const REVERT: &str = "Revert";

    /// `Discard your changes to ${id}?`
    #[must_use]
    pub fn discard(id: &str) -> String {
        format!("Discard your changes to {id}?")
    }

    /// *Discard*
    pub const DISCARD_BUTTON: &str = "Discard";

    /// *History*
    pub const HISTORY: &str = "History";

    /// *Copy as*
    pub const COPY_AS: &str = "Copy as";

    /// *Loading…*
    pub const LOADING: &str = "Loading…";

    /// *Read-only*
    pub const READ_ONLY_MARK: &str = "Read-only";

    /// `This document no longer exists in ${namespace}.`
    #[must_use]
    pub fn gone(namespace: &str) -> String {
        format!("This document no longer exists in {namespace}.")
    }

    /// *Retry*
    pub const RETRY: &str = "Retry";

    /// *Open a document of a collection first: a new document has no history yet.*
    pub const NO_HISTORY: &str = "Open a document of a collection first: a new document has no history yet.";
}
