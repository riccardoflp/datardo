//! Ported from `src/features/relation/text.ts`
//! The text of the interface of the relation area, word for word from its cards (R10.1). The TypeScript's object
//! `text` is a module per part: `text.diagram.title` is [`diagram::title`], `text.copied` is [`COPIED`].

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

fn plural(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// `text.commands`.
#[allow(missing_docs)]
pub mod commands {
    pub const DIAGRAM: &str = "Relationship diagram";
    pub const OPEN_REFERENCED: &str = "Open referenced document";
}

/// `text.relation`.
#[allow(missing_docs)]
pub mod relation {
    use super::js_number_text;

    #[must_use]
    pub fn view(view: &str, collection: &str) -> String {
        format!("{view} is a view of {collection}")
    }
    pub const MANY_TO_ONE: &str = "many-to-one";
    pub const MANY_TO_MANY: &str = "many-to-many (an array of references)";
    pub const DBREF: &str = "DBRef";
    #[must_use]
    pub fn found(found: f64, looked_up: f64) -> String {
        format!("{} of {} sampled values found", js_number_text(found), js_number_text(looked_up))
    }
}

/// `text.progress`.
#[allow(missing_docs)]
pub mod progress {
    use super::{group_thousands, plural};

    #[must_use]
    pub fn sampling(collections: f64) -> String {
        format!("Sampling {}…", plural(collections, "collection", "collections"))
    }
    #[must_use]
    pub fn sampled(done: f64, collections: f64) -> String {
        format!("Sampled {} of {} collections…", group_thousands(done), group_thousands(collections))
    }
    #[must_use]
    pub fn checking(candidates: f64, collections: f64) -> String {
        format!(
            "Checking {} in {}…",
            plural(candidates, "possible reference", "possible references"),
            plural(collections, "collection", "collections")
        )
    }
}

/// `text.mcp`.
#[allow(missing_docs)]
pub mod mcp {
    #[must_use]
    pub fn not_found(database: &str, collection: &str, connection: &str) -> String {
        format!("{database}.{collection} doesn't exist on {connection}: use list_collections.")
    }
    #[must_use]
    pub fn unreadable(collection: &str, message: &str) -> String {
        format!("Not readable: {collection}: {message}")
    }
    pub const NONE: &str = "No field of the sampled documents refers to another collection.";
}

/// `text.diagram`.
#[allow(missing_docs)]
pub mod diagram {
    use super::{group_thousands, js_number_text, plural};

    pub const PAGE: &str = "Relationship diagram";
    /// The name of the second row of the toolbar for the accessibility tree.
    pub const VIEW_ROW: &str = "Zoom and export";
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Diagram: {database}")
    }
    #[must_use]
    pub fn collections(count: f64) -> String {
        plural(count, "collection", "collections")
    }
    #[must_use]
    pub fn relations(count: f64) -> String {
        plural(count, "relation", "relations")
    }
    #[must_use]
    pub fn views(count: f64) -> String {
        plural(count, "view", "views")
    }
    #[must_use]
    pub fn sampled_per(sample: f64) -> String {
        format!("{} documents sampled per collection", group_thousands(sample))
    }
    pub const SAMPLE: &str = "Sample";
    pub const SAMPLE_HINT: &str = "Documents read per collection to find the fields and the references";
    pub const KEYS_ONLY: &str = "Keys only";
    pub const KEYS_ONLY_HINT: &str = "Show only _id, unique fields and the fields of the relations";
    pub const REFRESH: &str = "Refresh";
    pub const REFRESH_HINT: &str = "Sample the collections again";
    pub const ZOOM_OUT: &str = "−";
    pub const ZOOM_OUT_HINT: &str = "Zoom out";
    pub const ZOOM_IN: &str = "+";
    pub const ZOOM_IN_HINT: &str = "Zoom in";
    pub const FIT: &str = "Fit";
    pub const FIT_HINT: &str = "Fit the diagram in the tab";
    pub const RESET_LAYOUT: &str = "Reset layout";
    pub const RESET_LAYOUT_HINT: &str = "Put the collections back where the automatic layout places them";
    pub const COPY_MERMAID: &str = "Copy Mermaid";
    pub const COPY_MERMAID_HINT: &str = "Copy the diagram as a Mermaid erDiagram (for Markdown, GitHub, docs)";
    pub const SAVE_SVG: &str = "Save SVG…";
    pub const SAVE_SVG_HINT: &str = "Save the diagram as an SVG image";
    #[must_use]
    pub fn list(count: f64) -> String {
        format!("Relations ({})", js_number_text(count))
    }
    pub const NO_RELATIONS: &str = "No field of the sampled documents refers to another collection.";
    #[must_use]
    pub fn empty(database: &str) -> String {
        format!("{database} has no collections.")
    }
    pub const LOADING: &str = "Sampling the collections…";
    #[must_use]
    pub fn documents(count: f64) -> String {
        format!("{} docs", group_thousands(count))
    }
    pub const VIEW: &str = "view";
    #[must_use]
    pub fn more_fields(count: f64) -> String {
        format!("+{} more fields", group_thousands(count))
    }
    pub const EMPTY_BOX: &str = "empty, or not readable";
    pub const SEVERAL_MARK: &str = "N";
    #[must_use]
    pub fn share(percent: f64) -> String {
        format!("in {}% of the sampled documents", js_number_text(percent))
    }
    #[must_use]
    pub fn select_step(collection: &str, database: &str) -> String {
        format!("select {collection} in the diagram of {database}")
    }
    #[must_use]
    pub fn sample_step(database: &str, size: f64) -> String {
        format!("sample the collections of {database}, {} documents each", group_thousands(size))
    }
    pub const NOTHING_WRITTEN: &str = "Nothing is written to a deployment.";
}

/// `text.copied`.
pub const COPIED: &str = "Copied to the clipboard";

/// `text.mermaid`.
#[allow(missing_docs)]
pub mod mermaid {
    pub const TITLE: &str = "Copy Mermaid";
    #[must_use]
    pub fn step(database: &str) -> String {
        format!("copy the Mermaid diagram of {database} to the clipboard")
    }
    pub const NOTHING_WRITTEN: &str = "Nothing is written to a deployment.";
}

/// `text.svg`.
#[allow(missing_docs)]
pub mod svg {
    pub const TITLE: &str = "Save SVG";
    pub const DIALOG: &str = "Save the diagram";
    pub const KIND: &str = "SVG image";
    #[must_use]
    pub fn name(database: &str) -> String {
        format!("{database}-diagram.svg")
    }
    pub const NOTHING_WRITTEN: &str = "Nothing is written to a deployment; the file can be deleted.";
    #[must_use]
    pub fn saved(database: &str, path: &str) -> String {
        format!("Saved the diagram of {database} to {path}.")
    }
    pub const REVEAL: &str = "Reveal";
    pub const REVEAL_TITLE: &str = "Reveal the diagram";
    #[must_use]
    pub fn reveal_step(path: &str) -> String {
        format!("show {path} in its folder")
    }
    #[must_use]
    pub fn not_written(path: &str) -> String {
        format!("Datardo shows only a file it has just written: {path}")
    }
    #[must_use]
    pub fn not_saved(message: &str) -> String {
        format!("Diagram not saved: {message}")
    }
    pub const VIEW_SUFFIX: &str = " (view)";
}

/// `text.open`.
#[allow(missing_docs)]
pub mod open {
    pub const REFERENCED_TITLE: &str = "Open referenced document";
    pub const REFERENCING_TITLE: &str = "Find referencing documents";
    pub const PICK: &str = "Open the referenced document in";
    pub const PICK_BUTTON: &str = "Open";
    #[must_use]
    pub fn step(database: &str, collection: &str, filter: &str) -> String {
        format!("open {database}.{collection} with the filter {filter}")
    }
    pub const NOTHING_WRITTEN: &str = "Nothing is written; Back returns to where you were.";
}

/// `text.follow`.
#[allow(missing_docs)]
pub mod follow {
    use super::group_thousands;

    pub const GO_FROM_HERE: &str = "Go from here";
    pub const REFERENCED_BY: &str = "Referenced by";
    #[must_use]
    pub fn finding(database: &str) -> String {
        format!("Finding the references of {database}…")
    }
    pub const EMPTY: &str = "This document refers to no other, and no collection refers to its collection.";
    #[must_use]
    pub fn not_detected(database: &str) -> String {
        format!("References are not found by themselves: the relationship diagram of {database} finds them.")
    }
    pub const DIAGRAM: &str = "Relationship diagram";
    #[must_use]
    pub fn open_one(collection: &str) -> String {
        format!("Ctrl+click: open the referenced document in {collection}")
    }
    #[must_use]
    pub fn open_many(count: f64, collection: &str) -> String {
        format!("Ctrl+click: open the {} referenced documents in {collection}", group_thousands(count))
    }
    #[must_use]
    pub fn open_several<T: AsRef<str>>(collections: &[T]) -> String {
        let names: Vec<&str> = collections.iter().map(AsRef::as_ref).collect();
        format!("Ctrl+click: open the referenced document (in {})", names.join(", "))
    }
    pub const OPEN_REFERENCED: &str = "Open referenced document";
    pub const OPEN_REFERENCED_MANY: &str = "Open referenced documents";
    pub const SEVERAL_COLLECTIONS: &str = "The field references several collections";
    pub const FIND_REFERENCING: &str = "Find referencing documents";
    pub const FIND_REFERENCING_HINT: &str =
        "The documents of other collections (or of this one) whose fields reference this one";
}

#[cfg(test)]
mod tests {
    mod relation_read {
        use super::super::*;

        #[test]
        fn says_how_far_it_is() {
            assert_eq!(progress::sampling(12.0), "Sampling 12 collections…");
            assert_eq!(progress::sampled(3.0, 12.0), "Sampled 3 of 12 collections…");
            assert_eq!(progress::checking(9.0, 4.0), "Checking 9 possible references in 4 collections…");
        }
    }
}
