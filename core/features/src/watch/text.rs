//! Ported from `src/features/watch/text.ts`
//! The text of the interface of the Watch changes page, word for word as the cards write it (R10.1).

use datardo_shared::text_units::group_thousands;

/// `1 change event`, `1,000 change events`.
#[must_use]
pub fn change_events(count: f64) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { "change event" } else { "change events" })
}

/// What `watch.event-diff` notes on a truncated array.
#[must_use]
pub fn truncated_note(size: f64) -> String {
    format!("truncated to {} {}", group_thousands(size), if size == 1.0 { "element" } else { "elements" })
}

/// The texts of `showText`.
pub mod show_text {
    use crate::watch::text::change_events;
    use datardo_shared::text_units::group_thousands;

    /// *Watch changes*
    pub const COMMAND: &str = "Watch changes";

    /// `Watch: ${name}`
    #[must_use]
    pub fn tab_title(name: &str) -> String {
        format!("Watch: {name}")
    }

    /// *all databases*
    pub const ALL_DATABASES: &str = "all databases";

    /// The texts of `states`.
    pub mod states {
        use datardo_shared::text_units::group_thousands;

        /// *Starting…*
        pub const STARTING: &str = "Starting…";

        /// *Watching*
        pub const WATCHING: &str = "Watching";

        /// *Stopped*
        pub const STOPPED: &str = "Stopped";

        /// *Paused*
        pub const PAUSED: &str = "Paused";

        /// `Paused · ${groupThousands(count)} new`
        #[must_use]
        pub fn paused_new(count: f64) -> String {
            format!("Paused · {} new", group_thousands(count))
        }
    }

    /// The texts of `types`.
    pub mod types {
        /// *insert*
        pub const INSERT: &str = "insert";

        /// *update*
        pub const UPDATE: &str = "update";

        /// *replace*
        pub const REPLACE: &str = "replace";

        /// *delete*
        pub const DELETE: &str = "delete";

        /// *other*
        pub const OTHER: &str = "other";
    }

    /// *Types of change events*
    pub const TYPES_LABEL: &str = "Types of change events";

    /// *Change event*
    pub const LINE_MENU: &str = "Change event";

    /// The texts of `typeTips`.
    pub mod type_tips {
        /// *Show the insert events*
        pub const INSERT: &str = "Show the insert events";

        /// *Show the update events*
        pub const UPDATE: &str = "Show the update events";

        /// *Show the replace events*
        pub const REPLACE: &str = "Show the replace events";

        /// *Show the delete events*
        pub const DELETE: &str = "Show the delete events";

        /// *drop, rename, dropDatabase, invalidate…*
        pub const OTHER: &str = "drop, rename, dropDatabase, invalidate…";
    }

    /// *Search the change events*
    pub const SEARCH: &str = "Search the change events";

    /// *Filter*
    pub const FILTER: &str = "Filter";

    /// *A $match on the change events, or a list of stages, applied by the server*
    pub const FILTER_TIP: &str = "A $match on the change events, or a list of stages, applied by the server";

    /// *{ "fullDocument.status": "active" } — Enter applies*
    pub const FILTER_PLACEHOLDER: &str = "{ \"fullDocument.status\": \"active\" }  —  Enter applies";

    /// *Current document on update*
    pub const FULL_DOCUMENT: &str = "Current document on update";

    /// *On updates, also read the current version of the document*
    pub const FULL_DOCUMENT_TIP: &str = "On updates, also read the current version of the document";

    /// *Pre-images recorded*
    pub const PRE_IMAGES: &str = "Pre-images recorded";

    /// *The collection stores the document before each change: updates show the values before.*
    pub const PRE_IMAGES_TIP: &str =
        "The collection stores the document before each change: updates show the values before.";

    /// *Values before a change: not recorded*
    pub const NO_PRE_IMAGES: &str = "Values before a change: not recorded";

    /// *The collection does not store pre-images (changeStreamPreAndPostImages).*
    pub const NO_PRE_IMAGES_TIP: &str = "The collection does not store pre-images (changeStreamPreAndPostImages).";

    /// shown === all ? changeEvents(all) : `${groupThousands(shown)} of ${changeEvents(all)}`
    #[must_use]
    pub fn count(shown: f64, all: f64) -> String {
        if shown == all { change_events(all) } else { format!("{} of {}", group_thousands(shown), change_events(all)) }
    }

    /// `(${groupThousands(count)} older dropped)`
    #[must_use]
    pub fn dropped(count: f64) -> String {
        format!("({} older dropped)", group_thousands(count))
    }

    /// The texts of `columns`.
    pub mod columns {
        /// *time*
        pub const TIME: &str = "time";

        /// *type*
        pub const TYPE: &str = "type";

        /// *collection*
        pub const COLLECTION: &str = "collection";

        /// *_id*
        pub const ID: &str = "_id";

        /// *changes*
        pub const CHANGES: &str = "changes";
    }

    /// *Starting the change stream…*
    pub const STARTING: &str = "Starting the change stream…";

    /// *Waiting for changes… Insert, update or delete a document to see it here.*
    pub const WAITING: &str = "Waiting for changes… Insert, update or delete a document to see it here.";

    /// *No change event matches the filters.*
    pub const NOTHING_MATCHES: &str = "No change event matches the filters.";

    /// *Not watching. Press Start.*
    pub const NOT_WATCHING: &str = "Not watching. Press Start.";

    /// *The stream was invalidated: the collection or database was dropped or renamed.*
    pub const INVALIDATED: &str = "The stream was invalidated: the collection or database was dropped or renamed.";
}

/// The texts of `streamText`.
pub mod stream_text {
    /// *Change streams need a replica set or a sharded cluster: this server is a standalone. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)*
    pub const STANDALONE: &str = "Change streams need a replica set or a sharded cluster: this server is a standalone. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)";
}

/// The texts of `pipelineText`.
pub mod pipeline_text {
    /// `A change stream doesn't accept the stage ${stage}.`
    #[must_use]
    pub fn stage(stage: &str) -> String {
        format!("A change stream doesn't accept the stage {stage}.")
    }

    /// *The filter must be a document { … } or a list of stages [ … ].*
    pub const NOT_DOCUMENT: &str = "The filter must be a document { … } or a list of stages [ … ].";

    /// `Invalid filter: ${found}`
    #[must_use]
    pub fn invalid(found: &str) -> String {
        format!("Invalid filter: {found}")
    }
}

/// The texts of `summaryText`.
pub mod summary_text {
    /// `set ${fields}`
    #[must_use]
    pub fn set(fields: &str) -> String {
        format!("set {fields}")
    }

    /// `unset ${fields}`
    #[must_use]
    pub fn unset(fields: &str) -> String {
        format!("unset {fields}")
    }

    /// `truncated ${fields}`
    #[must_use]
    pub fn truncated(fields: &str) -> String {
        format!("truncated {fields}")
    }

    /// `→ ${to}`
    #[must_use]
    pub fn renamed(to: &str) -> String {
        format!("→ {to}")
    }
}

/// The texts of `controlText`.
pub mod control_text {
    use datardo_shared::text_units::group_thousands;

    /// *Pause*
    pub const PAUSE: &str = "Pause";

    /// *Hold the new change events without stopping the stream*
    pub const PAUSE_TIP: &str = "Hold the new change events without stopping the stream";

    /// *Resume*
    pub const RESUME: &str = "Resume";

    /// `Resume (${groupThousands(count)})`
    #[must_use]
    pub fn resume_held(count: f64) -> String {
        format!("Resume ({})", group_thousands(count))
    }

    /// *Pause the list*
    pub const PAUSE_TITLE: &str = "Pause the list";

    /// *Resume the list*
    pub const RESUME_TITLE: &str = "Resume the list";

    /// *hold the new change events out of the list*
    pub const PAUSE_STEP: &str = "hold the new change events out of the list";

    /// *add the held change events to the list*
    pub const RESUME_STEP: &str = "add the held change events to the list";

    /// *Stop*
    pub const STOP: &str = "Stop";

    /// *Close the change stream*
    pub const STOP_TIP: &str = "Close the change stream";

    /// *Start*
    pub const START: &str = "Start";

    /// *Open the change stream (changes made while stopped are not shown)*
    pub const START_TIP: &str = "Open the change stream (changes made while stopped are not shown)";

    /// *Stop the change stream*
    pub const STOP_TITLE: &str = "Stop the change stream";

    /// *Start the change stream*
    pub const START_TITLE: &str = "Start the change stream";

    /// *close the change stream*
    pub const STOP_STEP: &str = "close the change stream";

    /// *Start from the last change*
    pub const RESUME_FROM_LAST: &str = "Start from the last change";

    /// *Open the change stream right after the last change event received, so that nothing is missed*
    pub const RESUME_FROM_LAST_TIP: &str =
        "Open the change stream right after the last change event received, so that nothing is missed";

    /// *Start from the last change*
    pub const RESUME_FROM_LAST_TITLE: &str = "Start from the last change";

    /// *The changes after the last change event are no longer in the oplog: the stream can only start from now.*
    pub const HISTORY_LOST: &str =
        "The changes after the last change event are no longer in the oplog: the stream can only start from now.";

    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// *Remove the change events from the list*
    pub const CLEAR_TIP: &str = "Remove the change events from the list";

    /// *Clear the list*
    pub const CLEAR_TITLE: &str = "Clear the list";

    /// *remove the change events from the list*
    pub const CLEAR_STEP: &str = "remove the change events from the list";

    /// *Cannot be undone: nothing is written.*
    pub const NOTHING_WRITTEN: &str = "Cannot be undone: nothing is written.";
}

/// The texts of `preImagesText`.
pub mod pre_images_text {
    /// *Enable…*
    pub const ENABLE: &str = "Enable…";

    /// *Record the document before each change (collMod)*
    pub const ENABLE_TIP: &str = "Record the document before each change (collMod)";

    /// `Record pre-images of ${namespace}?`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Record pre-images of {namespace}?")
    }

    /// *Enables changeStreamPreAndPostImages on the collection (collMod): from now on, the document before each update, replace and delete is stored, so it can be shown here. It uses storage, and is a change to the collection options.*
    pub const LINE: &str = "Enables changeStreamPreAndPostImages on the collection (collMod): from now on, the document before each update, replace and delete is stored, so it can be shown here. It uses storage, and is a change to the collection options.";

    /// *Enable*
    pub const BUTTON: &str = "Enable";

    /// `The connection ${name} is read-only: the collection options can't be changed.`
    #[must_use]
    pub fn read_only(name: &str) -> String {
        format!("The connection {name} is read-only: the collection options can't be changed.")
    }

    /// *Cannot be undone: it changes the options of the collection, not its documents. The same command with enabled: false turns it off again.*
    pub const CANNOT_UNDO: &str = "Cannot be undone: it changes the options of the collection, not its documents. The same command with enabled: false turns it off again.";

    /// `Pre-images not enabled: ${message}`
    #[must_use]
    pub fn failed(message: &str) -> String {
        format!("Pre-images not enabled: {message}")
    }
}

/// The texts of `copyText`.
pub mod copy_text {
    /// *Copy event*
    pub const COPY_EVENT: &str = "Copy event";

    /// *Copy the events shown*
    pub const COPY_SHOWN: &str = "Copy the events shown";

    /// *Copy the change event*
    pub const TITLE_ONE: &str = "Copy the change event";

    /// *Copy the change events shown*
    pub const TITLE_SHOWN: &str = "Copy the change events shown";

    /// *Copied to the clipboard*
    pub const COPIED: &str = "Copied to the clipboard";
}

/// The texts of `exportText`.
pub mod export_text {
    use crate::watch::text::change_events;
    use datardo_shared::text_units::group_thousands;

    /// *Export…*
    pub const EXPORT: &str = "Export…";

    /// *Export the change events*
    pub const TITLE: &str = "Export the change events";

    /// *Change events*
    pub const WHICH: &str = "Change events";

    /// *Export*
    pub const BUTTON: &str = "Export";

    /// `The ${groupThousands(count)} shown`
    #[must_use]
    pub fn shown(count: f64) -> String {
        format!("The {} shown", group_thousands(count))
    }

    /// `All ${groupThousands(count)}`
    #[must_use]
    pub fn all(count: f64) -> String {
        format!("All {}", group_thousands(count))
    }

    /// *There is no change event to export.*
    pub const NOTHING: &str = "There is no change event to export.";

    /// *Cannot be undone: it writes a file, which the user can delete.*
    pub const CANNOT_UNDO: &str = "Cannot be undone: it writes a file, which the user can delete.";

    /// `Exported ${changeEvents(count)} to ${path}`
    #[must_use]
    pub fn done(count: f64, path: &str) -> String {
        format!("Exported {} to {path}", change_events(count))
    }

    /// *Show in folder*
    pub const SHOW_IN_FOLDER: &str = "Show in folder";
}

/// The texts of `detailText`.
pub mod detail_text {
    /// *Select a change event to see what it changed.*
    pub const NOTHING_SELECTED: &str = "Select a change event to see what it changed.";

    /// *Open document*
    pub const OPEN_DOCUMENT: &str = "Open document";

    /// *Open the current version of the document in a document tab*
    pub const OPEN_DOCUMENT_TIP: &str = "Open the current version of the document in a document tab";

    /// *Changes*
    pub const CHANGES: &str = "Changes";

    /// *Changes (the values before are not recorded)*
    pub const CHANGES_NO_BEFORE: &str = "Changes (the values before are not recorded)";

    /// The texts of `columns`.
    pub mod columns {
        /// *field*
        pub const FIELD: &str = "field";

        /// *before*
        pub const BEFORE: &str = "before";

        /// *after*
        pub const AFTER: &str = "after";

        /// *value*
        pub const VALUE: &str = "value";
    }

    /// *(removed)*
    pub const REMOVED: &str = "(removed)";

    /// *—*
    pub const MISSING: &str = "—";

    /// *No field changed.*
    pub const NO_CHANGE: &str = "No field changed.";

    /// *Inserted document*
    pub const INSERTED: &str = "Inserted document";

    /// *New document*
    pub const NEW_DOCUMENT: &str = "New document";

    /// *Deleted document*
    pub const DELETED: &str = "Deleted document";

    /// *Not recorded: the collection does not store pre-images.*
    pub const NOT_RECORDED: &str = "Not recorded: the collection does not store pre-images.";

    /// *Current document*
    pub const CURRENT: &str = "Current document";

    /// *Current document (not read: enable "Current document on update", or the document was deleted)*
    pub const CURRENT_NOT_READ: &str =
        "Current document (not read: enable \"Current document on update\", or the document was deleted)";

    /// *Change event*
    pub const EVENT: &str = "Change event";
}

/// The texts of `rememberText`.
pub mod remember_text {
    /// *Change what the list of change events shows*
    pub const TITLE: &str = "Change what the list of change events shows";

    /// *remember the toggles, the search and the filter of the page*
    pub const STEP: &str = "remember the toggles, the search and the filter of the page";
}
