//! Ported from `src/features/saved-query/text.ts`
//! The text of the interface of the saved-query area, word for word as its cards write it (R10.1).

/// A name between double quotes: `"Late orders"`.
fn quoted(name: &str) -> String {
    format!("\"{name}\"")
}

/// What `saved-query.parse-file` says of a file, completing *Datardo skipped the saved query <file>:*.
pub mod file {
    use datardo_shared::text_units::js_number_text;

    /// `not valid JSON: ${reason}`
    #[must_use]
    pub fn not_json(reason: &str) -> String {
        format!("not valid JSON: {reason}")
    }

    /// *it must be a JSON object.*
    pub const NOT_OBJECT: &str = "it must be a JSON object.";

    /// `"${field}" is missing: it must be a non-empty string.`
    #[must_use]
    pub fn missing(field: &str) -> String {
        format!("\"{field}\" is missing: it must be a non-empty string.")
    }

    /// `"${field}"${where} must be a string or an array of lines.`
    #[must_use]
    pub fn not_lines(field: &str, where_: &str) -> String {
        format!("\"{field}\"{where_} must be a string or an array of lines.")
    }

    /// *"connection" must be a string.*
    pub const CONNECTION: &str = "\"connection\" must be a string.";

    /// *it has both a "pipeline" and "filter", "sort" or "projection": keep one or the other.*
    pub const BOTH: &str =
        "it has both a \"pipeline\" and \"filter\", \"sort\" or \"projection\": keep one or the other.";

    /// *"pipeline" must be an array of stages.*
    pub const PIPELINE_NOT_ARRAY: &str = "\"pipeline\" must be an array of stages.";

    /// ` of stage ${String(number)}`
    #[must_use]
    pub fn of_stage(number: f64) -> String {
        format!(" of stage {}", js_number_text(number))
    }

    /// `stage ${String(number)} of "pipeline" must be an object with "stage" and "body".`
    #[must_use]
    pub fn stage_not_object(number: f64) -> String {
        format!("stage {} of \"pipeline\" must be an object with \"stage\" and \"body\".", js_number_text(number))
    }

    /// `"stage"${where} must be a stage name such as "$match".`
    #[must_use]
    pub fn stage_name(where_: &str) -> String {
        format!("\"stage\"{where_} must be a stage name such as \"$match\".")
    }

    /// `"enabled"${where} must be true or false.`
    #[must_use]
    pub fn enabled(where_: &str) -> String {
        format!("\"enabled\"{where_} must be true or false.")
    }

    /// *the file is larger than 1 MB.*
    pub const TOO_LARGE: &str = "the file is larger than 1 MB.";
}

/// The warning of `saved-query.read-folder`.
pub mod folder {
    use datardo_shared::text_units::js_number_text;

    /// `Datardo skipped the saved query ${file}: ${message}`
    #[must_use]
    pub fn skipped_one(file: &str, message: &str) -> String {
        format!("Datardo skipped the saved query {file}: {message}")
    }

    /// `Datardo skipped ${String(count)} saved query files that aren't valid, such as ${file}: ${message}`
    #[must_use]
    pub fn skipped_many(count: f64, file: &str, message: &str) -> String {
        format!(
            "Datardo skipped {} saved query files that aren't valid, such as {file}: {message}",
            js_number_text(count)
        )
    }

    /// *Reveal file*
    pub const REVEAL_FILE: &str = "Reveal file";
}

/// The texts of `recent`.
pub mod recent {
    /// *Add to the recent queries*
    pub const TITLE: &str = "Add to the recent queries";

    /// `add the query to the recent queries of ${path}`
    #[must_use]
    pub fn add(path: &str) -> String {
        format!("add the query to the recent queries of {path}")
    }

    /// *It changes Datardo's own data: Remove from history takes one away.*
    pub const CANNOT_UNDO: &str = "It changes Datardo's own data: Remove from history takes one away.";

    /// *Remove from history*
    pub const REMOVE_TITLE: &str = "Remove from history";

    /// `remove a query from the recent queries of ${path}`
    #[must_use]
    pub fn remove(path: &str) -> String {
        format!("remove a query from the recent queries of {path}")
    }

    /// *The query is forgotten; running it again adds it back.*
    pub const REMOVE_CANNOT_UNDO: &str = "The query is forgotten; running it again adds it back.";

    /// `Clear the recent queries of ${collection}?`
    #[must_use]
    pub fn clear_question(collection: &str) -> String {
        format!("Clear the recent queries of {collection}?")
    }

    /// *Saved queries are kept.*
    pub const CLEAR_TEXT: &str = "Saved queries are kept.";

    /// *Clear*
    pub const CLEAR_BUTTON: &str = "Clear";

    /// `clear the recent queries of ${path}`
    #[must_use]
    pub fn clear(path: &str) -> String {
        format!("clear the recent queries of {path}")
    }

    /// *The recent queries are forgotten.*
    pub const CLEAR_CANNOT_UNDO: &str = "The recent queries are forgotten.";
}

/// The texts of `save`.
pub mod save {
    use crate::saved_query::text::quoted;

    /// *Save query*
    pub const TITLE: &str = "Save query";

    /// *Save query in the folder*
    pub const TITLE_IN_FOLDER: &str = "Save query in the folder";

    /// *Save*
    pub const BUTTON: &str = "Save";

    /// `Name for this ${collection} query`
    #[must_use]
    pub fn name(collection: &str) -> String {
        format!("Name for this {collection} query")
    }

    /// *Enter a name*
    pub const ENTER_NAME: &str = "Enter a name";

    /// *Where*
    pub const WHERE: &str = "Where";

    /// *For me*
    pub const FOR_ME: &str = "For me";

    /// `kept by Datardo, on ${connection} only`
    #[must_use]
    pub fn for_me_description(connection: &str) -> String {
        format!("kept by Datardo, on {connection} only")
    }

    /// *In the folder*
    pub const IN_FOLDER: &str = "In the folder";

    /// `a file in ${folder}, shared through git, on every connection with this folder and ${namespace}`
    #[must_use]
    pub fn in_folder_description(folder: &str, namespace: &str) -> String {
        format!("a file in {folder}, shared through git, on every connection with this folder and {namespace}")
    }

    /// *a file in a folder you choose*
    pub const IN_CHOSEN_FOLDER: &str = "a file in a folder you choose";

    /// *Nothing to save: filter, sort and projection are empty.*
    pub const EMPTY_FIND: &str = "Nothing to save: filter, sort and projection are empty.";

    /// *Nothing to save: the pipeline has no stages.*
    pub const EMPTY_PIPELINE: &str = "Nothing to save: the pipeline has no stages.";

    /// `save the query ${quoted(name)} of ${namespace} for me on ${connection}`
    #[must_use]
    pub fn for_me_step(name: &str, namespace: &str, connection: &str) -> String {
        format!("save the query {} of {namespace} for me on {connection}", quoted(name))
    }

    /// `The folder already has a query of ${collection} named ${quoted(name)}. Replace it?`
    #[must_use]
    pub fn replace_question(collection: &str, name: &str) -> String {
        format!("The folder already has a query of {collection} named {}. Replace it?", quoted(name))
    }

    /// `Its file ${file} is overwritten.`
    #[must_use]
    pub fn replace_text(file: &str) -> String {
        format!("Its file {file} is overwritten.")
    }

    /// *Replace*
    pub const REPLACE_BUTTON: &str = "Replace";

    /// *The undo history keeps documents and keys, not saved queries: a file that is replaced is lost unless the folder is versioned.*
    pub const CANNOT_UNDO: &str = "The undo history keeps documents and keys, not saved queries: a file that is replaced is lost unless the folder is versioned.";

    /// `Saved ${file}`
    #[must_use]
    pub fn saved(file: &str) -> String {
        format!("Saved {file}")
    }

    /// *Could not save the query in the folder:*
    pub const COULD_NOT_SAVE: &str = "Could not save the query in the folder:";
}

/// The file steps, as the confirmation shows them and the Log writes them.
pub mod steps {
    /// `write ${path}`
    #[must_use]
    pub fn write(path: &str) -> String {
        format!("write {path}")
    }

    /// `delete ${path}`
    #[must_use]
    pub fn delete(path: &str) -> String {
        format!("delete {path}")
    }

    /// `rename ${path} to ${name}`
    #[must_use]
    pub fn rename(path: &str, name: &str) -> String {
        format!("rename {path} to {name}")
    }
}

/// The texts of `rename`.
pub mod rename {
    use crate::saved_query::text::quoted;

    /// *Rename saved query*
    pub const TITLE: &str = "Rename saved query";

    /// *Rename*
    pub const BUTTON: &str = "Rename";

    /// *New name*
    pub const NEW_NAME: &str = "New name";

    /// *Enter a name*
    pub const ENTER_NAME: &str = "Enter a name";

    /// `New name (the file ${file} is renamed too)`
    #[must_use]
    pub fn new_name_of_file(file: &str) -> String {
        format!("New name (the file {file} is renamed too)")
    }

    /// *Another saved query of yours has this name*
    pub const TAKEN_MINE: &str = "Another saved query of yours has this name";

    /// *Another saved query in the folder has this name*
    pub const TAKEN_FOLDER: &str = "Another saved query in the folder has this name";

    /// `rename the query ${quoted(name)} of ${namespace} to ${quoted(to)}`
    #[must_use]
    pub fn for_me_step(name: &str, namespace: &str, to: &str) -> String {
        format!("rename the query {} of {namespace} to {}", quoted(name), quoted(to))
    }

    /// *The undo history keeps documents and keys, not saved queries: renaming again puts the name back.*
    pub const CANNOT_UNDO: &str =
        "The undo history keeps documents and keys, not saved queries: renaming again puts the name back.";

    /// *Could not rename the query:*
    pub const COULD_NOT_RENAME: &str = "Could not rename the query:";
}

/// The texts of `delete`.
pub mod delete {
    use crate::saved_query::text::quoted;

    /// *Delete saved query*
    pub const TITLE: &str = "Delete saved query";

    /// `Delete the saved query ${quoted(name)} from the folder?`
    #[must_use]
    pub fn question(name: &str) -> String {
        format!("Delete the saved query {} from the folder?", quoted(name))
    }

    /// `Its file ${file} is deleted.`
    #[must_use]
    pub fn text(file: &str) -> String {
        format!("Its file {file} is deleted.")
    }

    /// *Delete*
    pub const BUTTON: &str = "Delete";

    /// `delete the query ${quoted(name)} of ${namespace} for me on ${connection}`
    #[must_use]
    pub fn for_me_step(name: &str, namespace: &str, connection: &str) -> String {
        format!("delete the query {} of {namespace} for me on {connection}", quoted(name))
    }

    /// *A query for me is forgotten, and a file is deleted for good unless the folder is versioned.*
    pub const CANNOT_UNDO: &str =
        "A query for me is forgotten, and a file is deleted for good unless the folder is versioned.";

    /// *Could not delete the query:*
    pub const COULD_NOT_DELETE: &str = "Could not delete the query:";
}

/// The texts of `move`.
pub mod move_ {
    use crate::saved_query::text::quoted;

    /// *Move to the folder*
    pub const TO_FOLDER_TITLE: &str = "Move to the folder";

    /// *Save it as a file in the folder, shared through git*
    pub const TO_FOLDER_DESCRIPTION: &str = "Save it as a file in the folder, shared through git";

    /// *Move to my queries*
    pub const TO_MINE_TITLE: &str = "Move to my queries";

    /// *Keep it only for you and delete its file from the folder*
    pub const TO_MINE_DESCRIPTION: &str = "Keep it only for you and delete its file from the folder";

    /// `Move ${quoted(name)} from the folder to your queries?`
    #[must_use]
    pub fn question(name: &str) -> String {
        format!("Move {} from the folder to your queries?", quoted(name))
    }

    /// `Its file ${file} is deleted from the folder: once the change is committed, the others no longer have it.`
    #[must_use]
    pub fn text(file: &str) -> String {
        format!(
            "Its file {file} is deleted from the folder: once the change is committed, the others no longer have it."
        )
    }

    /// *Move*
    pub const BUTTON: &str = "Move";

    /// `remove the query ${quoted(name)} of ${namespace} for me on ${connection}`
    #[must_use]
    pub fn remove_mine(name: &str, namespace: &str, connection: &str) -> String {
        format!("remove the query {} of {namespace} for me on {connection}", quoted(name))
    }

    /// *The undo history keeps documents and keys, not saved queries: moving it back makes a new file.*
    pub const CANNOT_UNDO: &str =
        "The undo history keeps documents and keys, not saved queries: moving it back makes a new file.";

    /// *Could not move the query:*
    pub const COULD_NOT_MOVE: &str = "Could not move the query:";
}

/// The texts of `reveal`.
pub mod reveal {
    /// *Reveal file*
    pub const TITLE: &str = "Reveal file";

    /// `reveal ${path} in the file manager`
    #[must_use]
    pub fn step(path: &str) -> String {
        format!("reveal {path} in the file manager")
    }

    /// *There is nothing to put back.*
    pub const CANNOT_UNDO: &str = "There is nothing to put back.";

    /// *Could not open the file:*
    pub const COULD_NOT_OPEN: &str = "Could not open the file:";
}

/// The texts of `chooseFolder`.
pub mod choose_folder {
    /// `Queries folder of ${connection}`
    #[must_use]
    pub fn title(connection: &str) -> String {
        format!("Queries folder of {connection}")
    }

    /// `Choose the queries folder of ${connection}. Saved queries are written there as files, one per query, to be shared and versioned with git.`
    #[must_use]
    pub fn intro(connection: &str) -> String {
        format!(
            "Choose the queries folder of {connection}. Saved queries are written there as files, one per query, to be shared and versioned with git."
        )
    }

    /// *Choose folder…*
    pub const BUTTON: &str = "Choose folder…";

    /// *Choose the queries folder*
    pub const PLAN_TITLE: &str = "Choose the queries folder";

    /// `save the connection ${connection}`
    #[must_use]
    pub fn step(connection: &str) -> String {
        format!("save the connection {connection}")
    }

    /// `Queries saved in the folder go to ${folder}.`
    #[must_use]
    pub fn chosen(folder: &str) -> String {
        format!("Queries saved in the folder go to {folder}.")
    }

    /// *It changes a connection of Datardo: choosing again puts another folder, and no file is moved or deleted.*
    pub const CANNOT_UNDO: &str =
        "It changes a connection of Datardo: choosing again puts another folder, and no file is moved or deleted.";
}

/// The texts of `run`.
pub mod run {
    /// *Run saved query*
    pub const TITLE: &str = "Run saved query";

    /// `set the query of ${collection} to ${what}`
    #[must_use]
    pub fn step(collection: &str, what: &str) -> String {
        format!("set the query of {collection} to {what}")
    }

    /// *It changes the query of the tab, not a deployment.*
    pub const CANNOT_UNDO: &str = "It changes the query of the tab, not a deployment.";
}

/// The texts of `list`.
pub mod list {
    /// `No saved or recent queries for ${namespace} on ${connection}.`
    #[must_use]
    pub fn none(namespace: &str, connection: &str) -> String {
        format!("No saved or recent queries for {namespace} on {connection}.")
    }
}

/// The texts of `show`.
pub mod show {
    use datardo_shared::text_units::js_number_text;

    /// *Search queries*
    pub const SEARCH: &str = "Search queries";

    /// *Save current*
    pub const SAVE_CURRENT: &str = "Save current";

    /// *Saved*
    pub const SAVED: &str = "Saved";

    /// *Recent*
    pub const RECENT: &str = "Recent";

    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// *Queries you run on this collection appear here.*
    pub const EMPTY: &str = "Queries you run on this collection appear here.";

    /// *No queries match your search.*
    pub const NO_MATCH: &str = "No queries match your search.";

    /// *Me*
    pub const ME: &str = "Me";

    /// *Saved for you, in Datardo*
    pub const ME_TOOLTIP: &str = "Saved for you, in Datardo";

    /// *Folder*
    pub const FOLDER: &str = "Folder";

    /// `In the folder: ${file}`
    #[must_use]
    pub fn folder_tooltip(file: &str) -> String {
        format!("In the folder: {file}")
    }

    /// `Only on the connection ${connection}`
    #[must_use]
    pub fn only_on(connection: &str) -> String {
        format!("Only on the connection {connection}")
    }

    /// *…*
    pub const MORE: &str = "…";

    /// *Delete saved query*
    pub const DELETE_SAVED: &str = "Delete saved query";

    /// *Save with a name*
    pub const SAVE_WITH_NAME: &str = "Save with a name";

    /// *Remove from history*
    pub const REMOVE_FROM_HISTORY: &str = "Remove from history";

    /// *Rename…*
    pub const RENAME: &str = "Rename…";

    /// *Move to the folder*
    pub const MOVE_TO_FOLDER: &str = "Move to the folder";

    /// *Move to my queries*
    pub const MOVE_TO_MINE: &str = "Move to my queries";

    /// *Reveal file*
    pub const REVEAL_FILE: &str = "Reveal file";

    /// *Pin*
    pub const PIN: &str = "Pin";

    /// *Delete*
    pub const DELETE: &str = "Delete";

    /// *just now*
    pub const JUST_NOW: &str = "just now";

    /// `${String(count)}m ago`
    #[must_use]
    pub fn minutes_ago(count: f64) -> String {
        format!("{}m ago", js_number_text(count))
    }

    /// `${String(count)}h ago`
    #[must_use]
    pub fn hours_ago(count: f64) -> String {
        format!("{}h ago", js_number_text(count))
    }

    /// `${String(count)}d ago`
    #[must_use]
    pub fn days_ago(count: f64) -> String {
        format!("{}d ago", js_number_text(count))
    }

    /// *aggregate*
    pub const AGGREGATE: &str = "aggregate";

    /// *aggregate empty pipeline*
    pub const EMPTY_PIPELINE: &str = "aggregate empty pipeline";

    /// *sort*
    pub const SORT: &str = "sort";

    /// *project*
    pub const PROJECT: &str = "project";
}

/// The steps that make the pin of a saved query follow it or go with it.
pub mod pin {
    /// `pin ${pin} in place of ${before} on ${connection}`
    #[must_use]
    pub fn follow(pin: &str, before: &str, connection: &str) -> String {
        format!("pin {pin} in place of {before} on {connection}")
    }

    /// `unpin ${pin} on ${connection}`
    #[must_use]
    pub fn remove(pin: &str, connection: &str) -> String {
        format!("unpin {pin} on {connection}")
    }
}

/// The texts of `connectionList`.
pub mod connection_list {
    /// `${namespace} · ${place}`
    #[must_use]
    pub fn context(namespace: &str, place: &str) -> String {
        format!("{namespace} · {place}")
    }
}

/// The texts of `commands`.
pub mod commands {
    /// *Queries*
    pub const SHOW: &str = "Queries";

    /// *Clear recent queries*
    pub const CLEAR_RECENT: &str = "Clear recent queries";

    /// *Save query…*
    pub const SAVE: &str = "Save query…";

    /// *Save query in the folder…*
    pub const SAVE_IN_FOLDER: &str = "Save query in the folder…";

    /// *Choose the queries folder…*
    pub const CHOOSE_FOLDER: &str = "Choose the queries folder…";
}
