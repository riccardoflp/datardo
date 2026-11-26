//! Ported from `src/features/playground/text.ts`
//! The text of the interface of the playground area, word for word as its cards write it (R10.1). Each object of the
//! TypeScript `text` is a module here; a text with parts is a function.

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

#[allow(clippy::float_cmp)]
fn counted(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// What a playground does, said before its first run.
pub const WHAT_IT_DOES: &str = "A playground runs what its script says. Dropping a collection or a database is confirmed first; every other write runs as written. Nothing a playground does is recorded in the undo history.";

/// playground.show.
pub mod show {
    /// **Run all**.
    pub const RUN_ALL: &str = "Run all";
    /// Its tooltip.
    pub const RUN_ALL_TOOLTIP: &str =
        "Run the script (Ctrl+Enter). Drops are confirmed first; nothing is recorded in the undo history.";
    /// **Stop**.
    pub const STOP: &str = "Stop";
    /// The tooltip of the target.
    pub const TARGET_TOOLTIP: &str = "Connection and default database of this playground";
    /// **Open…**.
    pub const OPEN: &str = "Open…";
    /// **Save**.
    pub const SAVE: &str = "Save";
    /// **Run**.
    pub const RUN: &str = "Run";
    /// The name of the toolbar.
    pub const TOOLBAR: &str = "Playground";
    /// The name of the editor.
    pub const EDITOR: &str = "Script";
    /// The name of the column of the Run buttons.
    pub const RUN_BUTTONS: &str = "Statements";
    /// The name of the results.
    pub const RESULTS: &str = "Results";
    /// The name of the toolbar of the results.
    pub const RESULTS_TOOLBAR: &str = "Results";
    /// The line between the script and the results.
    pub const SPLIT: &str = "Resize the script and the results";

    /// The name of a Run button.
    #[must_use]
    pub fn run_statement(line: u64) -> String {
        format!("Run the statement at line {line}")
    }

    /// The mark of the line a run failed at.
    #[must_use]
    pub fn failed_line(line: u64) -> String {
        format!("The run failed at line {line}")
    }
}

/// playground.results.
pub mod results {
    use super::{counted, js_number_text};

    /// Before the first run.
    pub const BEFORE_FIRST_RUN: &str = "Run a playground with Ctrl+Enter.";
    /// What a playground does.
    pub const WHAT_IT_DOES: &str = super::WHAT_IT_DOES;
    /// On a read-only connection.
    pub const READ_ONLY: &str =
        "The connection is read-only: the script can read, and every write it makes is refused.";
    /// A run with no value.
    pub const NO_VALUE: &str = "The script ran; its last statement has no value.";
    /// An empty cursor.
    pub const NO_DOCUMENTS: &str = "No documents.";
    /// **Output**.
    pub const OUTPUT: &str = "Output";
    /// The link to a line.
    pub const SHOW_LINE: &str = "Show the line in the playground";
    /// **Table**.
    pub const TABLE: &str = "Table";
    /// **JSON**.
    pub const JSON: &str = "JSON";
    /// **Copy**.
    pub const COPY: &str = "Copy";
    /// **Copy as JSON**.
    pub const COPY_JSON: &str = "Copy as JSON";
    /// Once copied.
    pub const COPIED: &str = "Copied to the clipboard";
    /// A run stopped.
    pub const CANCELLED: &str = "Cancelled. Operations already sent may still complete on the server.";
    /// A process gone before its script ended.
    pub const OUT_OF_MEMORY: &str =
        "The playground's process ended before the script did: it may have run out of memory.";

    /// `Running Playground 1 on Local › shop…`.
    #[must_use]
    pub fn running(title: &str, connection: &str, database: &str) -> String {
        format!("Running {title} on {connection} › {database}…")
    }

    /// `Playground 1 · Local › shop · 38 ms`.
    #[must_use]
    pub fn summary(title: &str, connection: &str, database: &str, duration_ms: f64) -> String {
        format!("{title} · {connection} › {database} · {} ms", js_number_text(duration_ms))
    }

    /// `2 documents`.
    #[must_use]
    pub fn documents(count: f64) -> String {
        counted(count, "document", "documents")
    }

    /// `200 documents (first 200; add .limit() or .toArray() for others)`.
    #[must_use]
    pub fn first_documents(count: f64) -> String {
        format!(
            "{} (first {}; add .limit() or .toArray() for others)",
            counted(count, "document", "documents"),
            js_number_text(count)
        )
    }

    /// `Showing 1000 of 1500 documents.`.
    #[must_use]
    pub fn showing(shown: f64, count: f64) -> String {
        format!("Showing {} of {} documents.", js_number_text(shown), js_number_text(count))
    }

    /// `line 4`.
    #[must_use]
    pub fn line(line: u64) -> String {
        format!("line {line}")
    }
}

/// playground.open.
pub mod open {
    /// The title of the plan.
    pub const TITLE: &str = "New playground";
    /// With no MongoDB connection.
    pub const NO_CONNECTION: &str = "Add a MongoDB connection first.";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Cannot be undone, and needs none: the tab is closed.";
    /// The first line of a new playground.
    pub const FIRST_COMMENT: &str =
        "// Datardo playground: Ctrl+Enter runs the script (or the selected lines) on the connection shown above.";
    /// Its second line.
    pub const SECOND_COMMENT: &str = "// mongosh syntax; the value of the last expression is shown below, print() and printjson() write to the output.";

    /// The step.
    #[must_use]
    pub fn step(title: &str) -> String {
        format!("open the playground {title}")
    }
}

/// playground.open-file.
pub mod open_file {
    /// The title of the plan.
    pub const TITLE: &str = "Open playground…";
    /// The title of the dialog.
    pub const DIALOG: &str = "Open playground";
    /// The filter of the dialog.
    pub const FILTER: &str = "Playgrounds";
    /// The other filter.
    pub const ALL_FILES: &str = "All files";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Cannot be undone, and needs none: the tab is closed.";

    /// The step.
    #[must_use]
    pub fn step(path: &str) -> String {
        format!("open the playground {path}")
    }

    /// A file that is gone.
    #[must_use]
    pub fn no_file(path: &str) -> String {
        format!("The file {path} doesn't exist.")
    }

    /// A file over 5 MB.
    #[must_use]
    pub fn too_large(file: &str) -> String {
        format!("{file} is too large to open as a playground (over 5 MB).")
    }

    /// A file that is not text.
    #[must_use]
    pub fn not_text(file: &str) -> String {
        format!("{file} is not a text file.")
    }

    /// A file that could not be read.
    #[must_use]
    pub fn open_failed(file: &str, error: &str) -> String {
        format!("Could not open {file}: {error}")
    }
}

/// playground.save.
pub mod save {
    /// The title of the plan.
    pub const TITLE: &str = "Save playground";
    /// The title of **Save as**.
    pub const TITLE_AS: &str = "Save playground as…";
    /// The title of the dialog.
    pub const DIALOG: &str = "Save playground";
    /// The filter of the dialog.
    pub const FILTER: &str = "Playgrounds";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Cannot be undone from the undo history, which holds writes to documents and keys.";

    /// The step that remembers the target of a file.
    #[must_use]
    pub fn remember(path: &str) -> String {
        format!("remember the connection and the database of {path}")
    }

    /// A file that could not be written.
    #[must_use]
    pub fn failed(file: &str, error: &str) -> String {
        format!("Could not save {file}: {error}")
    }
}

/// playground.target.
pub mod target {
    /// The title of the plan.
    pub const TITLE: &str = "Change playground connection…";
    /// The question of the connection.
    pub const CONNECTION: &str = "Playground connection";
    /// Its line.
    pub const CONNECTION_LINE: &str = "Connection the playground runs on";
    /// The line of the question of the database.
    pub const DATABASE_LINE: &str = "Used until the script calls use(\"…\")";
    /// **Other database…**.
    pub const OTHER_DATABASE: &str = "Other database…";
    /// The question of a name.
    pub const DEFAULT_DATABASE: &str = "Default database";
    /// Its field.
    pub const DATABASE_NAME: &str = "Database name";
    /// An empty name.
    pub const REQUIRED: &str = "Required";
    /// **Choose**.
    pub const CHOOSE: &str = "Choose";
    /// The note of the current connection.
    pub const CURRENT: &str = "current";
    /// The note of a connected one.
    pub const CONNECTED: &str = "connected";
    /// The note of a read-only one.
    pub const READ_ONLY: &str = "read-only";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Cannot be undone, and needs none: it is chosen again.";

    /// The question of the database.
    #[must_use]
    pub fn database(connection: &str) -> String {
        format!("Default database on {connection}")
    }

    /// The step.
    #[must_use]
    pub fn step(title: &str, connection: &str, database: &str) -> String {
        format!("set the playground {title} to {connection} › {database}")
    }

    /// A connection that cannot be reached.
    #[must_use]
    pub fn not_connected(connection: &str, error: &str) -> String {
        format!("Could not connect to {connection}: {error}")
    }
}

/// playground.run.
pub mod run {
    /// The title of the command.
    pub const TITLE: &str = "Run playground";
    /// **Run selection**.
    pub const SELECTION: &str = "Run selection";
    /// **Run statement**.
    pub const STATEMENT: &str = "Run statement";
    /// With no playground.
    pub const NO_PLAYGROUND: &str = "Open a playground to run it: New playground creates one.";
    /// While another runs.
    pub const RUNNING: &str = "A playground is already running.";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Cannot be undone: the writes of a playground are not recorded in the undo history.";

    /// `Playground 1 (line 4)`, `Playground 1 (lines 3–5)`.
    #[must_use]
    pub fn lines(title: &str, first: u64, last: u64) -> String {
        if first == last { format!("{title} (line {first})") } else { format!("{title} (lines {first}–{last})") }
    }

    /// The step.
    #[must_use]
    pub fn step(title: &str, connection: &str, database: &str) -> String {
        format!("run {title} on {connection} › {database}")
    }

    /// A connection that cannot be reached.
    #[must_use]
    pub fn not_connected(connection: &str, error: &str) -> String {
        format!("Could not connect to {connection}: {error}")
    }

    /// The work in progress.
    #[must_use]
    pub fn work(title: &str) -> String {
        format!("Running {title}…")
    }

    /// The first line of a run in the Log.
    #[must_use]
    pub fn log_start(title: &str, connection: &str, database: &str) -> String {
        format!("▶ {title} on {connection} › {database}")
    }

    /// The last line of a run that failed, in the Log.
    #[must_use]
    pub fn log_failed(message: &str, line: Option<u64>) -> String {
        match line {
            None => format!("✖ {message}"),
            Some(line) => format!("✖ {message} (line {line})"),
        }
    }

    /// A text that does not parse.
    #[must_use]
    pub fn syntax_error(message: &str) -> String {
        format!("SyntaxError: {message}")
    }
}

/// playground.stop.
pub mod stop {
    /// The title of the plan.
    pub const TITLE: &str = "Stop playground";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str =
        "Cannot be undone: the writes the script had already made stay, and are not in the undo history.";

    /// The step.
    #[must_use]
    pub fn step(title: &str) -> String {
        format!("stop the run of {title}")
    }
}

/// playground.writes.
pub mod writes {
    use super::counted;

    /// A drop of a view.
    pub const VIEW_NOT_AFFECTED: &str =
        "The documents of its source collection are not affected. This cannot be undone.";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "This cannot be undone.";
    /// **Drop**.
    pub const DROP: &str = "Drop";

    /// A write refused on a read-only connection.
    #[must_use]
    pub fn read_only(method: &str) -> String {
        format!("{method}() is not allowed: the connection is read-only.")
    }

    /// A pipeline that writes, refused on a read-only connection.
    #[must_use]
    pub fn pipeline(stage: &str) -> String {
        format!("A pipeline with {stage} is not allowed: the connection is read-only.")
    }

    /// A command refused on a read-only connection.
    #[must_use]
    pub fn command(name: &str) -> String {
        format!("The command {name} is not allowed: the connection is read-only.")
    }

    /// The title of the drop of a collection.
    #[must_use]
    pub fn drop_collection(namespace: &str) -> String {
        format!("Drop collection {namespace}")
    }

    /// The title of the drop of a view.
    #[must_use]
    pub fn drop_view(namespace: &str) -> String {
        format!("Drop view {namespace}")
    }

    /// The title of the drop of a database.
    #[must_use]
    pub fn drop_database(database: &str) -> String {
        format!("Drop database {database}")
    }

    /// Where the script drops it.
    #[must_use]
    pub fn drops_at(title: &str, line: u64) -> String {
        format!("The script of {title} drops it at line {line}.")
    }

    /// What the drop of a collection deletes.
    #[must_use]
    pub fn deletes_documents(documents: f64, indexes: f64) -> String {
        format!(
            "Deletes {} and {}. This cannot be undone.",
            counted(documents, "document", "documents"),
            counted(indexes, "index", "indexes")
        )
    }

    /// What the drop of a database deletes.
    #[must_use]
    pub fn deletes_collections(collections: f64) -> String {
        format!(
            "Deletes {} with all their documents. This cannot be undone.",
            counted(collections, "collection", "collections")
        )
    }

    /// The rule of the name to type.
    #[must_use]
    pub fn type_to_confirm(name: &str) -> String {
        format!("Type {name} to confirm")
    }

    /// The drop of a collection was cancelled.
    #[must_use]
    pub fn cancelled_collection(namespace: &str) -> String {
        format!("Dropping {namespace} was cancelled.")
    }

    /// The drop of a database was cancelled.
    #[must_use]
    pub fn cancelled_database(database: &str) -> String {
        format!("Dropping the database {database} was cancelled.")
    }

    /// A step confirmed, in the Log.
    #[must_use]
    pub fn confirmed(step: &str) -> String {
        format!("{step}: confirmed")
    }

    /// A step cancelled, in the Log.
    #[must_use]
    pub fn cancelled(step: &str) -> String {
        format!("{step}: cancelled")
    }
}

/// playground.sessions.
pub mod sessions {
    /// Why: at the end of the script.
    pub const AT_THE_END: &str = "at the end of the script";
    /// Why: after the error.
    pub const AFTER_THE_ERROR: &str = "after the error";
    /// Why: the run was cancelled.
    pub const BECAUSE_CANCELLED: &str = "because the run was cancelled";
    /// A run cancelled.
    pub const CANCELLED: &str = "The run was cancelled.";
    /// `getDatabase()` with a name that is not a string.
    pub const DATABASE_NAME: &str = "getDatabase(): the database name is a string";
    /// `withTransaction()` without a function.
    pub const CALLBACK: &str = "withTransaction(): the first argument is a function";
    /// What a transaction needs.
    pub const REPLICA_SET: &str =
        " — transactions need a replica set or a sharded cluster (a single-node replica set is enough).";

    /// The note of the transactions aborted.
    #[must_use]
    pub fn transactions_aborted(count: u64, why: &str) -> String {
        if count == 1 {
            format!(
                "Note: The transaction still open was aborted {why}: nothing of it was committed (session.commitTransaction() commits)."
            )
        } else {
            format!(
                "Note: The {count} transactions still open were aborted {why}: nothing of them was committed (session.commitTransaction() commits)."
            )
        }
    }

    /// The note of the sessions ended.
    #[must_use]
    pub fn sessions_ended(count: u64) -> String {
        if count == 1 {
            "Note: a session left open was ended.".to_owned()
        } else {
            format!("Note: {count} sessions left open were ended.")
        }
    }
}

/// playground.runtime.
pub mod runtime {
    /// `use()` with a name that is not a string.
    pub const USE_NAME: &str = "use(): the database name is a string";
    /// How a cursor prints.
    pub const CURSOR: &str = "[cursor]";
    /// How the connection prints.
    pub const MONGO: &str = "[Mongo]";

    /// `switched to db shop`.
    #[must_use]
    pub fn switched(database: &str) -> String {
        format!("switched to db {database}")
    }

    /// A method a cursor does not have.
    #[must_use]
    pub fn not_on_cursor(method: &str) -> String {
        format!("cursor.{method}() is not available on this cursor")
    }

    /// How a function prints.
    #[must_use]
    pub fn function_named(name: &str) -> String {
        format!("[Function {}]", if name.is_empty() { "anonymous" } else { name })
    }
}

/// The names of the commands of the palette.
pub mod commands {
    /// playground.open.
    pub const OPEN: &str = "New playground";
    /// playground.open-file.
    pub const OPEN_FILE: &str = "Open playground…";
    /// playground.save.
    pub const SAVE: &str = "Save playground";
    /// playground.save, as.
    pub const SAVE_AS: &str = "Save playground as…";
    /// playground.target.
    pub const TARGET: &str = "Change playground connection…";
    /// playground.run, all.
    pub const RUN_ALL: &str = "Run playground";
    /// playground.run, the selection.
    pub const RUN_SELECTION: &str = "Run selection";
    /// playground.run, a statement.
    pub const RUN_STATEMENT: &str = "Run statement";
    /// playground.stop.
    pub const STOP: &str = "Stop playground";
}
