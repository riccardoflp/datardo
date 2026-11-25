//! Ported from `src/features/aggregate/text.ts`
//! The text of the interface of the aggregate area, word for word as its cards write it (R10.1). Each group of the
//! TypeScript `text` object is a module here: `text.errors.notOperator` is `text::errors::not_operator`.

use crate::monitor::parts::ejson::json_text;
use datardo_shared::json::Json;

fn stages(count: usize) -> String {
    format!("{count} {}", if count == 1 { "stage" } else { "stages" })
}

/// `text.editor`.
pub mod editor {
    /// The editor without stages.
    pub const EMPTY: &str = "No stages: the pipeline returns the documents unchanged. Add a stage, paste a pipeline with \"Edit as text\", or drag a cell here.";
    /// The button after the last stage.
    pub const ADD_STAGE: &str = "Add a stage at the end";
    /// The button of an empty pipeline.
    pub const ADD_STAGE_EMPTY: &str = "Add a stage";
    /// The number of a stage.
    pub const SHOW_UP_TO: &str = "Show the output up to this stage";
    /// The number of the stage shown.
    pub const PREVIEWING: &str = "Previewing this stage — click to show the full pipeline";
    /// The name field.
    pub const NAME: &str = "Stage operator";
    /// The checkbox.
    pub const ENABLED: &str = "Enabled (uncheck to skip this stage)";
    /// Move left.
    pub const MOVE_LEFT: &str = "Move left";
    /// Move right.
    pub const MOVE_RIGHT: &str = "Move right";
    /// Move up.
    pub const MOVE_UP: &str = "Move up";
    /// Move down.
    pub const MOVE_DOWN: &str = "Move down";
    /// Remove.
    pub const REMOVE: &str = "Remove stage";
    /// Disable.
    pub const DISABLE: &str = "Disable stage";
    /// Enable.
    pub const ENABLE: &str = "Enable stage";
    /// The body of a stage.
    #[must_use]
    pub fn body(number: usize) -> String {
        format!("Body of stage {number}")
    }
    /// The hint of the text.
    pub const TEXT_HINT: &str = "[ { $match: { field: \"value\" } }, { $group: { _id: \"$field\", n: { $sum: 1 } } } ]";
    /// The label of the text.
    pub const TEXT_LABEL: &str = "Pipeline as text";
    /// The region.
    pub const REGION: &str = "Pipeline editor";
    /// The list.
    pub const LIST: &str = "Stages";
    /// A card.
    #[must_use]
    pub fn card(number: usize, name: &str) -> String {
        format!("Stage {number} ({name})")
    }
    /// The menu of a card.
    #[must_use]
    pub fn menu(number: usize) -> String {
        format!("Stage {number} menu")
    }
    /// The marks.
    pub const MARKS: &str = "Marks";
}

/// `text.toolbar`.
pub mod toolbar {
    /// Its name.
    pub const NAME: &str = "Pipeline toolbar";
    /// Run.
    pub const RUN: &str = "Run";
    /// Its tip.
    pub const RUN_TIP: &str = "Run the whole pipeline (Ctrl+Enter in a stage)";
    /// Clear.
    pub const CLEAR: &str = "Clear";
    /// Its tip.
    pub const CLEAR_TIP: &str = "Remove all stages";
    /// Explain.
    pub const EXPLAIN: &str = "Explain";
    /// Its tip.
    pub const EXPLAIN_TIP: &str = "Show how MongoDB runs the pipeline (up to the stage shown)";
    /// Save as view.
    pub const SAVE_AS_VIEW: &str = "Save as view…";
    /// Its tip.
    pub const SAVE_AS_VIEW_TIP: &str = "Create a view with the pipeline up to the stage shown";
    /// Edit as text.
    pub const EDIT_AS_TEXT: &str = "Edit as text";
    /// Its tip.
    pub const EDIT_AS_TEXT_TIP: &str = "Edit or paste the whole pipeline as text";
    /// Edit as stages.
    pub const EDIT_AS_STAGES: &str = "Edit as stages";
    /// Copy.
    pub const COPY: &str = "Copy";
    /// Its tip.
    pub const COPY_TIP: &str = "Copy the pipeline (mongosh syntax)";
    /// Code.
    pub const CODE: &str = "Code";
    /// Its tip.
    pub const CODE_TIP: &str = "The pipeline as code for mongosh, Node.js, Python, Java, C# or Go";
}

/// `text.line`.
pub mod line {
    /// How many stages are enabled.
    #[must_use]
    pub fn enabled(enabled: usize, all: usize) -> String {
        format!("{enabled} of {} enabled", super::stages(all))
    }
    /// The stage shown.
    #[must_use]
    pub fn shown(number: usize, name: &str) -> String {
        format!("Output of stage {number} ({name}) · ")
    }
    /// The link back.
    pub const SHOW_FULL: &str = "show full pipeline";
    /// The text leaves out the disabled stages.
    pub const TEXT_DISABLED: &str = " · disabled stages are not shown in text";
}

/// `text.marks`.
pub mod marks {
    /// A stage that writes.
    pub const WRITES: &str = "writes";
    /// An Atlas Search stage that is not first.
    pub const MUST_BE_FIRST: &str = "must be first";
    /// Why.
    pub const MUST_BE_FIRST_WHY: &str =
        "Atlas Search stages ($search, $searchMeta, $vectorSearch) only work as the first stage of the pipeline";
    /// A name that is not a stage operator.
    pub const INVALID_NAME: &str = "The name is not a stage operator";
    /// A body that does not parse.
    pub const INVALID_BODY: &str = "The body does not parse";
    /// The stage of the last error.
    pub const ERROR: &str = "The last run stopped on this stage";
    /// Disabled.
    pub const DISABLED: &str = "disabled";
    /// After the stage shown.
    pub const SKIPPED: &str = "not sent: after the stage shown";
    /// The stage shown.
    pub const SHOWN: &str = "the stage shown";
}

/// `text.drop`.
pub mod drop {
    /// The zones.
    pub const ZONES: &str = "Conditions to drop on the pipeline";
    /// Into a `$match`.
    #[must_use]
    pub fn into(number: usize) -> String {
        format!("Drop to add the condition into $match (stage {number})")
    }
    /// After a stage.
    #[must_use]
    pub fn after(number: usize) -> String {
        format!("Drop to add the condition as a new $match after stage {number}")
    }
    /// As a new stage.
    pub const AS_NEW: &str = "Drop to add the condition as a new $match stage";
}

/// `text.results`.
pub mod results {
    /// No documents.
    pub const NO_DOCUMENTS: &str = "The pipeline returned no documents.";
    /// The output written.
    #[must_use]
    pub fn written(name: &str, target: &str) -> String {
        format!("Pipeline output written by {name} to {target}.")
    }
    /// Cancelled.
    #[must_use]
    pub fn cancelled(name: &str) -> String {
        format!("Not run: the {name} stage was cancelled.")
    }
    /// Copied.
    pub const COPIED: &str = "Copied to the clipboard";
    /// A view created.
    #[must_use]
    pub fn created_view(name: &str) -> String {
        format!("Created view {name}.")
    }
    /// Open view.
    pub const OPEN_VIEW: &str = "Open view";
}

/// `text.summary`.
pub mod summary {
    /// No stages enabled.
    pub const EMPTY: &str = "empty pipeline";
    /// Between the names.
    pub const SEPARATOR: &str = " → ";
}

/// `text.errors`.
pub mod errors {
    use super::{Json, json_text};

    /// A text that is not a pipeline.
    #[must_use]
    pub fn invalid_pipeline(reason: &str) -> String {
        format!("Invalid pipeline: {reason}")
    }
    /// A stage that is wrong.
    #[must_use]
    pub fn stage(number: usize, name: &str, reason: &str) -> String {
        format!("Stage {number} ({name}): {reason}")
    }
    /// A name that is not a stage operator.
    #[must_use]
    pub fn not_operator(name: &str) -> String {
        format!("{} is not a stage operator (e.g. $match)", json_text(&Json::String(name.to_owned())))
    }
    /// An empty body.
    pub const EMPTY_BODY: &str = "The stage body is empty";
    /// A stage that must be first.
    #[must_use]
    pub fn must_be_first(name: &str) -> String {
        format!("{name} must be the first stage of the pipeline")
    }
    /// A stage that must be last.
    #[must_use]
    pub fn must_be_last(name: &str) -> String {
        format!("{name} must be the last stage of the pipeline")
    }
    /// An item of a text that is not a stage.
    #[must_use]
    pub fn stage_shape(number: usize) -> String {
        format!("Stage {number} must be an object with a single $operator key")
    }
    /// A `$match` that does not parse, before a drop.
    #[must_use]
    pub fn fix_before_drop(number: usize, reason: &str) -> String {
        format!("Fix stage {number} before adding conditions by drag & drop: {reason}")
    }
    /// Not an object.
    pub const NOT_AN_OBJECT: &str = "must be an object";
    /// A read-only connection.
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }
    /// A read-only connection and a pipeline that writes.
    #[must_use]
    pub fn read_only_writes(connection: &str, name: &str) -> String {
        format!("The connection {connection} is read-only. Pipelines ending with {name} write to the database.")
    }
    /// A view that would write.
    #[must_use]
    pub fn view_writes(name: &str) -> String {
        format!("A view can't contain {name}: select an earlier stage.")
    }
    /// A name taken.
    pub const NAME_TAKEN: &str = "A collection or view with this name already exists";
    /// No name.
    pub const NAME_EMPTY: &str = "Enter a name";
    /// A `$` in the name.
    pub const NAME_DOLLAR: &str = "A collection name cannot contain $";
    /// A `system.` name.
    pub const NAME_SYSTEM: &str = "Names starting with \"system.\" are reserved";
    /// A dot at an end of the name.
    pub const NAME_DOT: &str = "A collection name cannot start or end with a dot";
    /// Not on a collection.
    pub const NOT_A_COLLECTION: &str = "The pipeline editor works on the tab of a collection or a view.";
}

/// `text.writeOutput`.
pub mod write_output {
    /// The title.
    pub const TITLE: &str = "Run pipeline";
    /// The question.
    #[must_use]
    pub fn question(name: &str, target: &str) -> String {
        format!("Run this pipeline? Its {name} stage writes to {target}.")
    }
    /// It modifies the database.
    pub const MODIFIES: &str = "This modifies the database. Select an earlier stage to preview without writing.";
    /// It replaces a collection.
    #[must_use]
    pub fn replaces(collection: &str) -> String {
        format!(
            "It replaces the collection {collection}: the documents it holds now are lost. Select an earlier stage to preview without writing."
        )
    }
    /// The button.
    pub const BUTTON: &str = "Run";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The server writes the output itself, so Datardo never holds the documents that $out replaced or $merge changed.";
}

/// `text.saveAsView`.
pub mod save_as_view {
    /// The title.
    pub const TITLE: &str = "Save pipeline as view";
    /// The field.
    #[must_use]
    pub fn field(collection: &str, count: usize) -> String {
        format!("Name of the view on {collection} ({})", super::stages(count))
    }
    /// The label.
    pub const LABEL: &str = "Name of the view";
    /// The button.
    pub const BUTTON: &str = "Save";
    /// The plan.
    pub const PLAN: &str = "Save pipeline as view";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The view is removed with Drop, which loses no documents.";
}

/// `text.plans`.
pub mod plans {
    /// `aggregate.add-stage`.
    pub const ADD_STAGE: &str = "Add stage";
    /// `aggregate.remove-stage`.
    pub const REMOVE_STAGE: &str = "Remove stage";
    /// `aggregate.move-stage`.
    pub const MOVE_STAGE: &str = "Move stage";
    /// `aggregate.toggle-stage`, disabling.
    pub const DISABLE_STAGE: &str = "Disable stage";
    /// `aggregate.toggle-stage`, enabling.
    pub const ENABLE_STAGE: &str = "Enable stage";
    /// `aggregate.clear`.
    pub const CLEAR: &str = "Clear pipeline";
    /// `aggregate.show-stage`.
    pub const SHOW_STAGE: &str = "Show the output after a stage";
    /// `aggregate.edit-as-text`, to the text.
    pub const EDIT_AS_TEXT: &str = "Edit pipeline as text";
    /// `aggregate.edit-as-text`, back to the stages.
    pub const EDIT_AS_STAGES: &str = "Edit pipeline as stages";
    /// `aggregate.copy`.
    pub const COPY: &str = "Copy pipeline";
    /// `aggregate.drop-condition`.
    pub const DROP_CONDITION: &str = "Drop a condition into the pipeline";
    /// `aggregate.sort-column`.
    pub const SORT_COLUMN: &str = "Sort the output";
    /// `aggregate.run`.
    pub const RUN: &str = "Run pipeline";
}

/// `text.steps`.
pub mod steps {
    /// A stage added.
    #[must_use]
    pub fn add(name: &str, collection: &str) -> String {
        format!("add the stage {name} to the pipeline of {collection}")
    }
    /// A stage removed.
    #[must_use]
    pub fn remove(number: usize, name: &str, collection: &str) -> String {
        format!("remove stage {number} ({name}) from the pipeline of {collection}")
    }
    /// A stage moved.
    #[must_use]
    pub fn move_(number: usize, name: &str, collection: &str, place: usize) -> String {
        format!("move stage {number} ({name}) of the pipeline of {collection} to place {place}")
    }
    /// A stage disabled.
    #[must_use]
    pub fn disable(number: usize, name: &str, collection: &str) -> String {
        format!("disable stage {number} ({name}) of the pipeline of {collection}")
    }
    /// A stage enabled.
    #[must_use]
    pub fn enable(number: usize, name: &str, collection: &str) -> String {
        format!("enable stage {number} ({name}) of the pipeline of {collection}")
    }
    /// Every stage removed.
    #[must_use]
    pub fn clear(collection: &str) -> String {
        format!("remove every stage from the pipeline of {collection}")
    }
    /// A stage shown.
    #[must_use]
    pub fn show(number: usize, name: &str, collection: &str) -> String {
        format!("show the output of stage {number} ({name}) of the pipeline of {collection}")
    }
    /// The whole pipeline shown.
    #[must_use]
    pub fn show_whole(collection: &str) -> String {
        format!("show the output of the whole pipeline of {collection}")
    }
    /// The text shown.
    #[must_use]
    pub fn as_text(collection: &str) -> String {
        format!("show the pipeline of {collection} as text")
    }
    /// The stages shown.
    #[must_use]
    pub fn as_stages(collection: &str) -> String {
        format!("show the pipeline of {collection} as stages")
    }
    /// The pipeline copied.
    #[must_use]
    pub fn copy(collection: &str) -> String {
        format!("copy the pipeline of {collection} to the clipboard")
    }
    /// A condition added to a `$match`.
    #[must_use]
    pub fn add_into(condition: &str, number: usize, name: &str, collection: &str) -> String {
        format!("add {condition} to stage {number} ({name}) of the pipeline of {collection}")
    }
    /// A stage inserted after another.
    #[must_use]
    pub fn insert_after(stage: &str, number: usize, collection: &str) -> String {
        format!("add the stage {stage} after stage {number} of the pipeline of {collection}")
    }
    /// A stage inserted in an empty pipeline.
    #[must_use]
    pub fn insert_first(stage: &str, collection: &str) -> String {
        format!("add the stage {stage} to the pipeline of {collection}")
    }
    /// The body of a stage set.
    #[must_use]
    pub fn set_body(number: usize, name: &str, collection: &str, body: &str) -> String {
        format!("set stage {number} ({name}) of the pipeline of {collection} to {body}")
    }
}

/// `text.commands`.
pub mod commands {
    /// `aggregate.add-stage`.
    pub const ADD_STAGE: &str = "Add stage";
    /// `aggregate.move-stage:left`.
    pub const MOVE_LEFT: &str = "Move stage left";
    /// `aggregate.move-stage:right`.
    pub const MOVE_RIGHT: &str = "Move stage right";
    /// `aggregate.clear`.
    pub const CLEAR: &str = "Clear pipeline";
    /// `aggregate.edit-as-text:text`.
    pub const EDIT_AS_TEXT: &str = "Edit pipeline as text";
    /// `aggregate.edit-as-text:stages`.
    pub const EDIT_AS_STAGES: &str = "Edit pipeline as stages";
    /// `aggregate.copy`.
    pub const COPY: &str = "Copy pipeline";
    /// `aggregate.run`.
    pub const RUN: &str = "Run pipeline";
    /// `aggregate.save-as-view`.
    pub const SAVE_AS_VIEW: &str = "Save pipeline as view…";
}

/// `text.suggestions`.
pub mod suggestions {
    /// The `_id` of `$group`.
    pub const GROUP_KEY: &str = "group key";
    /// An option.
    pub const OPTION: &str = "option";
    /// A variable.
    pub const VARIABLE: &str = "variable";
    /// A field.
    pub const FIELD: &str = "field";
}
