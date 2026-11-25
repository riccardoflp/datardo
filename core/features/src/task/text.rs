//! Ported from `src/features/task/text.ts`
//! The text of the interface of the scheduled tasks area, word for word as the cards write it (R10.1).

use datardo_shared::state::tasks::{RunStatus, RunTrigger, TaskFormat};
use datardo_shared::text_units::group_thousands;

/// `1 task`, `3 tasks`, with the thousands grouped: the plural is the singular with an `s`.
#[must_use]
pub fn counted(count: f64, singular: &str) -> String {
    counted_as(count, singular, &format!("{singular}s"))
}

/// `1 index`, `3 indexes`, with the thousands grouped, with its own plural.
#[must_use]
pub fn counted_as(count: f64, singular: &str, plural: &str) -> String {
    #[allow(clippy::float_cmp)]
    let one = count == 1.0;
    format!("{} {}", group_thousands(count), if one { singular } else { plural })
}

/// What `task.next-runs` says of a schedule.
pub mod schedule_text {
    /// A time that does not parse.
    pub const INVALID_TIME: &str = "Invalid time";
    /// A weekly schedule without days.
    pub const NO_DAYS: &str = "No days chosen";
    /// Monday to Friday.
    pub const WEEKDAYS: &str = "Weekdays";
    /// The seven days.
    pub const EVERY_DAY: &str = "Every day";
    /// The names of the days of the week, from Sunday.
    pub const WEEKDAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    /// The names of the months, from January.
    pub const MONTH_NAMES: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

    /// `Daily at 02:00`.
    #[must_use]
    pub fn daily(time: &str) -> String {
        format!("Daily at {time}")
    }

    /// `Mon, Thu at 23:30`.
    #[must_use]
    pub fn weekly(days: &str, time: &str) -> String {
        format!("{days} at {time}")
    }

    /// `Every hour at :30`.
    #[must_use]
    pub fn hourly(minutes: &str) -> String {
        format!("Every hour at :{minutes}")
    }

    /// `Every 6 hours (02:30, 08:30, 14:30, 20:30)`.
    #[must_use]
    pub fn every_hours(every: u32, times: &str) -> String {
        format!("Every {every} hours ({times})")
    }

    /// `today 02:00`.
    #[must_use]
    pub fn today(time: &str) -> String {
        format!("today {time}")
    }

    /// `tomorrow 02:00`.
    #[must_use]
    pub fn tomorrow(time: &str) -> String {
        format!("tomorrow {time}")
    }

    /// `yesterday 23:30`.
    #[must_use]
    pub fn yesterday(time: &str) -> String {
        format!("yesterday {time}")
    }
}

/// The placeholders of a file name pattern, as the form lists them.
pub const PLACEHOLDER_LIST: &str =
    "{name} {connection} {database} {collection} {date} {time} {YYYY} {MM} {DD} {HH} {mm} {ss} {weekday}";

/// What `task.file-names` refuses.
pub mod file_name_text {
    use super::PLACEHOLDER_LIST;

    /// An empty pattern.
    pub const EMPTY: &str = "Enter a file name";
    /// A pattern with a separator.
    pub const SEPARATOR: &str = "The file name cannot contain / or \\: choose the folder instead";
    /// A pattern without the date or the time.
    pub const NO_DATE: &str = "Include the date or time, e.g. {date}_{time}, so the runs write different files";
    /// The name of a name that is left empty.
    pub const FALLBACK: &str = "output";

    /// A placeholder that is not one.
    #[must_use]
    pub fn unknown(placeholder: &str) -> String {
        format!("Unknown placeholder {{{placeholder}}}: use {PLACEHOLDER_LIST}")
    }
}

/// The label of a format, as the form and the page show it.
#[must_use]
pub fn format_label(format: TaskFormat) -> &'static str {
    match format {
        TaskFormat::Archive => "Archive (.agz)",
        TaskFormat::Gzip => "Folder, compressed (gzip)",
        TaskFormat::Plain => "Folder, uncompressed",
        TaskFormat::Json => "JSON",
        TaskFormat::Jsonl => "JSON Lines",
        TaskFormat::Csv => "CSV",
    }
}

/// The form of a task (`task.edit`).
pub mod form_text {
    use super::{PLACEHOLDER_LIST, counted};

    /// The title of the form of a new task.
    pub const NEW_TITLE: &str = "New scheduled task";
    /// The button of a new task.
    pub const CREATE: &str = "Create task";
    /// The button of a task changed.
    pub const SAVE: &str = "Save";
    /// The button that closes the form.
    pub const CANCEL: &str = "Cancel";
    /// The name of a task without a source.
    pub const NO_SOURCE: &str = "Backup";
    /// The kind backup.
    pub const BACKUP: &str = "Backup";
    /// The kind export.
    pub const EXPORT_KIND: &str = "Export";
    /// What a backup writes.
    pub const BACKUP_HINT: &str =
        "In the mongodump formats, as Back up… writes them: restore with Restore from backup… or mongorestore.";
    /// What an export writes.
    pub const EXPORT_HINT: &str = "The documents of a collection, as Export collection… writes them.";
    /// The placeholder of **Database**.
    pub const DATABASE_PLACEHOLDER: &str = "empty: all databases";
    /// The placeholder of **Collection**.
    pub const COLLECTION_PLACEHOLDER: &str = "empty: all collections of the database";
    /// The placeholder of **Filter**.
    pub const FILTER_PLACEHOLDER: &str = "{ status: \"active\" }, empty: all documents";
    /// The placeholder of **Projection**.
    pub const PROJECTION_PLACEHOLDER: &str = "{ name: 1, email: 1 }, empty: all fields";
    /// What CSV writes.
    pub const CSV_HINT: &str = "CSV has the columns of the collection’s tab, as laid out there.";
    /// The button that chooses the folder.
    pub const BROWSE: &str = "Browse…";
    /// The title of the dialog of the folder.
    pub const FOLDER_DIALOG_TITLE: &str = "Folder of the scheduled task";
    /// The button of the dialog of the folder.
    pub const FOLDER_DIALOG_BUTTON: &str = "Choose folder";
    /// A schedule of every few hours.
    pub const EVERY_FEW_HOURS: &str = "Every few hours";
    /// A daily schedule.
    pub const DAILY: &str = "Daily";
    /// A weekly schedule.
    pub const WEEKLY: &str = "Weekly";
    /// Under the schedule.
    pub const LOCAL_TIME: &str = "Local time. Tasks run while Datardo is open.";
    /// Under **Keep**.
    pub const KEEP_HINT: &str = "Older ones written by this task are deleted after each successful run; nothing else in the folder is touched. 0 keeps them all.";
    /// The option of missed runs.
    pub const RUN_MISSED: &str = "Run a missed run when Datardo starts";
    /// Its tooltip.
    pub const RUN_MISSED_TOOLTIP: &str =
        "If Datardo was closed (or the computer asleep) at the time of a run, it runs once when it is open again";
    /// The option of notifications.
    pub const NOTIFY_SUCCESS: &str = "Notify after successful runs too";
    /// Its tooltip.
    pub const NOTIFY_SUCCESS_TOOLTIP: &str = "Failed and skipped runs always notify";
    /// The switch.
    pub const ENABLED: &str = "Enabled";

    /// `Edit <name>`.
    #[must_use]
    pub fn edit_title(name: &str) -> String {
        format!("Edit {name}")
    }

    /// `Back up <what>`.
    #[must_use]
    pub fn back_up(what: &str) -> String {
        format!("Back up {what}")
    }

    /// `Export <what>`.
    #[must_use]
    pub fn export(what: &str) -> String {
        format!("Export {what}")
    }

    /// `e.g. <name>`.
    #[must_use]
    pub fn example(name: &str) -> String {
        format!("e.g. {name}")
    }

    /// The placeholders, under **File name**.
    #[must_use]
    pub fn placeholders() -> String {
        format!("Placeholders: {PLACEHOLDER_LIST}. A number is added if the name exists.")
    }

    /// `<schedule>. Next: <next>`.
    #[must_use]
    pub fn preview(schedule: &str, next: &str) -> String {
        format!("{schedule}. Next: {next}")
    }

    /// `the last 7 files`.
    #[must_use]
    pub fn keep_files(count: f64) -> String {
        format!("the last {}", counted(count, "file"))
    }

    /// `the last 7 folders`.
    #[must_use]
    pub fn keep_folders(count: f64) -> String {
        format!("the last {}", counted(count, "folder"))
    }

    /// The labels of the fields.
    pub mod labels {
        /// **Name**.
        pub const NAME: &str = "Name";
        /// **Kind**.
        pub const KIND: &str = "Kind";
        /// **Connection**.
        pub const CONNECTION: &str = "Connection";
        /// **Database**.
        pub const DATABASE: &str = "Database";
        /// **Collection**.
        pub const COLLECTION: &str = "Collection";
        /// **Format**.
        pub const FORMAT: &str = "Format";
        /// **Filter**.
        pub const FILTER: &str = "Filter";
        /// **Projection**.
        pub const PROJECTION: &str = "Projection";
        /// **Folder**.
        pub const FOLDER: &str = "Folder";
        /// **File name**.
        pub const PATTERN: &str = "File name";
        /// **When**.
        pub const WHEN: &str = "When";
        /// **Every … hours**.
        pub const EVERY: &str = "Every … hours";
        /// **At (HH:MM)**.
        pub const TIME: &str = "At (HH:MM)";
        /// **Keep**.
        pub const KEEP: &str = "Keep";
        /// **Options**.
        pub const OPTIONS: &str = "Options";
    }
}

/// What is wrong with a field of the form (`task.edit`).
pub mod problem_text {
    /// No name.
    pub const NAME: &str = "Enter a name";
    /// No connection.
    pub const CONNECTION: &str = "Choose a connection";
    /// A collection without its database.
    pub const DATABASE_OF_COLLECTION: &str = "Enter the database of the collection";
    /// No database.
    pub const DATABASE: &str = "Enter the database";
    /// An export without a collection.
    pub const COLLECTION: &str = "An export is of one collection: enter it";
    /// An export in a format of backups.
    pub const EXPORT_FORMAT: &str = "Choose JSON, JSON Lines or CSV";
    /// A backup in a format of exports.
    pub const BACKUP_FORMAT: &str = "Choose a backup format";
    /// The label of the filter.
    pub const FILTER: &str = "Filter";
    /// The label of the projection.
    pub const PROJECTION: &str = "Projection";
    /// No folder.
    pub const FOLDER: &str = "Choose the folder";
    /// A time that does not parse.
    pub const TIME: &str = "Enter a time as HH:MM, e.g. 02:30";
    /// A weekly schedule without days.
    pub const DAYS: &str = "Choose at least one day";
    /// Hours that are not a choice.
    pub const EVERY: &str = "Every 1, 2, 3, 4, 6, 8, 12 hours";
    /// A **Keep** that is not a count.
    pub const KEEP: &str = "Enter how many to keep (0: all)";

    /// A query that is not an object.
    #[must_use]
    pub fn not_object(label: &str) -> String {
        format!("{label} must be an object, e.g. {{ status: \"active\" }}")
    }

    /// A query that does not parse.
    #[must_use]
    pub fn parse_error(label: &str, error: &str) -> String {
        format!("{label}: {error}")
    }
}

/// The steps, titles and messages of the plans of the area.
pub mod plan_text {
    /// The title of the plan that opens the form.
    pub const OPEN_FORM: &str = "Open the form of a scheduled task";
    /// Why `task.edit` cannot be undone.
    pub const CANNOT_UNDO_EDIT: &str = "A scheduled task is not in the undo history: edit it again.";
    /// Why the tasks are not saved.
    pub const NEWER_FILE: &str = "the tasks were written by a newer version of Datardo";
    /// The button of the notification of damaged tasks.
    pub const OPEN_DATA_FOLDER: &str = "Open data folder";
    /// Why a run did not start.
    pub const NOT_CONNECTED: &str = "the connection did not open";
    /// The banner of tasks of a newer version.
    pub const NEWER_TASKS: &str = "These tasks were written by a newer version of Datardo. Changes to the tasks are not saved until Datardo is updated.";
    /// Why `task.run` cannot be undone.
    pub const CANNOT_UNDO_RUN: &str =
        "A run writes files, not a deployment; its outputs are kept or deleted by retention.";
    /// A backup of time series collections only.
    pub const NOTHING_TIME_SERIES: &str =
        "Nothing to back up: time series collections aren't supported (use mongodump).";
    /// A backup of nothing.
    pub const NOTHING_AT_ALL: &str = "Nothing to back up: there are no collections.";
    /// An export without its collection.
    pub const EXPORT_NEEDS_COLLECTION: &str = "An export needs a database and a collection.";
    /// The connection of a task was removed.
    pub const CONNECTION_REMOVED: &str = "The connection was removed";
    /// A run cut short by a quit.
    pub const INTERRUPTED: &str = "Interrupted: Datardo was closed during the run";
    /// Why `task.retention` cannot be undone.
    pub const CANNOT_UNDO_RETENTION: &str = "The files are deleted, not moved to the recycle bin.";
    /// Why a run was missed.
    pub const MISSED: &str = "Datardo wasn't running (or the computer was asleep) at that time";
    /// Why `task.missed` cannot be undone.
    pub const CANNOT_UNDO_MISSED: &str = "It records a run in the log.";
    /// A run cancelled.
    pub const CANCELLED: &str = "Cancelled: the incomplete output was deleted";
    /// Why `task.cancel` cannot be undone.
    pub const CANNOT_UNDO_CANCEL: &str = "Run the task again with Run now.";
    /// What the confirmation of `task.delete` says.
    pub const DELETE_TEXT: &str = "Its run log is deleted too. The backups and exports it wrote stay where they are.";
    /// The button of the confirmation of `task.delete`.
    pub const DELETE_BUTTON: &str = "Delete";
    /// Why `task.delete` cannot be undone.
    pub const CANNOT_UNDO_DELETE: &str = "The run log of the task is deleted.";
    /// Why `task.enable` cannot be undone.
    pub const CANNOT_UNDO_ENABLE: &str = "Click the switch again.";

    /// `save the scheduled task "<name>"`.
    #[must_use]
    pub fn save(name: &str) -> String {
        format!("save the scheduled task \"{name}\"")
    }

    /// `Saved "<name>" (<schedule>). Next run: <next>.`
    #[must_use]
    pub fn saved(name: &str, schedule: &str, next: &str) -> String {
        format!("Saved \"{name}\" ({schedule}). Next run: {next}.")
    }

    /// `Saved "<name>" (<schedule>). It is disabled.`
    #[must_use]
    pub fn saved_disabled(name: &str, schedule: &str) -> String {
        format!("Saved \"{name}\" ({schedule}). It is disabled.")
    }

    /// `Could not save the task: <error>`.
    #[must_use]
    pub fn save_failed(error: &str) -> String {
        format!("Could not save the task: {error}")
    }

    /// `The scheduled tasks could not be saved: <error>`.
    #[must_use]
    pub fn not_saved(error: &str) -> String {
        format!("The scheduled tasks could not be saved: {error}")
    }

    /// The tasks set aside, by the last part of the file's path.
    #[must_use]
    pub fn damaged_tasks(file: &str) -> String {
        let name = file.rsplit(['\\', '/']).next().unwrap_or(file);
        format!("The scheduled tasks could not be read and were set aside as {name}.")
    }

    /// `Run the scheduled task "<name>"`.
    #[must_use]
    pub fn run_title(name: &str) -> String {
        format!("Run the scheduled task \"{name}\"")
    }

    /// `start the run of "<name>"`.
    #[must_use]
    pub fn start_run(name: &str) -> String {
        format!("start the run of \"{name}\"")
    }

    /// `write <path>`.
    #[must_use]
    pub fn write(path: &str) -> String {
        format!("write {path}")
    }

    /// `record the run of "<name>"`.
    #[must_use]
    pub fn record_run(name: &str) -> String {
        format!("record the run of \"{name}\"")
    }

    /// `delete <path>`.
    #[must_use]
    pub fn delete(path: &str) -> String {
        format!("delete {path}")
    }

    /// `save the outputs of "<name>" without those deleted`.
    #[must_use]
    pub fn forget_outputs(name: &str) -> String {
        format!("save the outputs of \"{name}\" without those deleted")
    }

    /// `"<name>" is already running.`
    #[must_use]
    pub fn already_running(name: &str) -> String {
        format!("\"{name}\" is already running.")
    }

    /// `The folder <folder> doesn't exist (is the drive connected?)`.
    #[must_use]
    pub fn no_folder(folder: &str) -> String {
        format!("The folder {folder} doesn't exist (is the drive connected?)")
    }

    /// `The collection <database>.<collection> doesn't exist.`
    #[must_use]
    pub fn no_collection(database: &str, collection: &str) -> String {
        format!("The collection {database}.{collection} doesn't exist.")
    }

    /// `Connection unavailable: <error>`.
    #[must_use]
    pub fn connection_unavailable(error: &str) -> String {
        format!("Connection unavailable: {error}")
    }

    /// `Time series collections left out (use mongodump): <names>`.
    #[must_use]
    pub fn time_series_left_out(names: &str) -> String {
        format!("Time series collections left out (use mongodump): {names}")
    }

    /// `The run due at <time> was skipped: this one was still going`.
    #[must_use]
    pub fn skipped_meanwhile(time: &str) -> String {
        format!("The run due at {time} was skipped: this one was still going")
    }

    /// `Could not delete <path>: <error>`.
    #[must_use]
    pub fn could_not_delete(path: &str, error: &str) -> String {
        format!("Could not delete {path}: {error}")
    }

    /// `Delete the older outputs of "<name>"`.
    #[must_use]
    pub fn retention_title(name: &str) -> String {
        format!("Delete the older outputs of \"{name}\"")
    }

    /// `Record the missed run of "<name>"`.
    #[must_use]
    pub fn missed_title(name: &str) -> String {
        format!("Record the missed run of \"{name}\"")
    }

    /// `record the missed run of "<name>"`.
    #[must_use]
    pub fn record_missed(name: &str) -> String {
        format!("record the missed run of \"{name}\"")
    }

    /// `Cancel the run of "<name>"`.
    #[must_use]
    pub fn cancel_title(name: &str) -> String {
        format!("Cancel the run of \"{name}\"")
    }

    /// `cancel the run of "<name>"`.
    #[must_use]
    pub fn cancel_run(name: &str) -> String {
        format!("cancel the run of \"{name}\"")
    }

    /// `Delete the scheduled task "<name>"?`
    #[must_use]
    pub fn delete_question(name: &str) -> String {
        format!("Delete the scheduled task \"{name}\"?")
    }

    /// `delete the scheduled task "<name>" and its run log`.
    #[must_use]
    pub fn delete_task(name: &str) -> String {
        format!("delete the scheduled task \"{name}\" and its run log")
    }

    /// `enable the scheduled task "<name>"`.
    #[must_use]
    pub fn enable(name: &str) -> String {
        format!("enable the scheduled task \"{name}\"")
    }

    /// `disable the scheduled task "<name>"`.
    #[must_use]
    pub fn disable(name: &str) -> String {
        format!("disable the scheduled task \"{name}\"")
    }

    /// `Enable the scheduled task "<name>"`.
    #[must_use]
    pub fn enable_title(name: &str) -> String {
        format!("Enable the scheduled task \"{name}\"")
    }

    /// `Disable the scheduled task "<name>"`.
    #[must_use]
    pub fn disable_title(name: &str) -> String {
        format!("Disable the scheduled task \"{name}\"")
    }
}

/// The Scheduled tasks page (`task.show`).
pub mod page_text {
    use super::{RunStatus, RunTrigger, counted, group_thousands};

    /// The title of the page.
    pub const TITLE: &str = "Scheduled tasks";
    /// What opening the page changes.
    pub const OPENS_NOTHING: &str = "Opening a page changes nothing.";
    /// The button of a new task.
    pub const NEW_TASK: &str = "New task…";
    /// The page without tasks.
    pub const EMPTY: &str = "No scheduled tasks yet. New task… (or Schedule… on a connection, a database or a collection) backs up or exports periodically.";
    /// The note of the tray.
    pub const TRAY_NOTE: &str = "Tasks run while Datardo is open.";
    /// The link of the tray.
    pub const TRAY_LINK: &str = "Keep running in the tray";
    /// A backup of every database.
    pub const ALL_DATABASES: &str = "all databases";
    /// A task whose connection was removed.
    pub const REMOVED_CONNECTION: &str = "The connection was removed";
    /// No next run.
    pub const NO_NEXT_RUN: &str = "—";
    /// No last run.
    pub const NEVER: &str = "never";
    /// A run in progress.
    pub const RUNNING: &str = "running";
    /// A run starting.
    pub const STARTING: &str = "starting…";
    /// **Run now**.
    pub const RUN_NOW: &str = "Run now";
    /// Its tooltip.
    pub const RUN_NOW_TOOLTIP: &str = "Run it once now (the schedule stays as it is)";
    /// **Cancel**.
    pub const CANCEL: &str = "Cancel";
    /// Its tooltip.
    pub const CANCEL_TOOLTIP: &str = "Stop the run: what it wrote so far is deleted";
    /// **Edit**.
    pub const EDIT: &str = "Edit";
    /// **Delete**.
    pub const DELETE: &str = "Delete";
    /// Its tooltip.
    pub const DELETE_TOOLTIP: &str = "Delete the task (the files it wrote stay)";
    /// The tooltip of the switch of an enabled task.
    pub const ENABLED_TOOLTIP: &str = "Enabled: click to disable";
    /// The tooltip of the switch of a disabled task.
    pub const DISABLED_TOOLTIP: &str = "Disabled: click to enable";
    /// A task that keeps every output.
    pub const KEEPS_ALL: &str = "Keeps: everything it writes";
    /// A task that runs its missed runs.
    pub const MISSED_RUNS: &str = "Missed runs: run when Datardo starts";
    /// A task without runs.
    pub const NO_RUNS: &str = "No runs yet.";
    /// An output deleted by retention.
    pub const DELETED_BY_RETENTION: &str = "Deleted by retention";

    /// `3 tasks, 2 enabled`.
    #[must_use]
    pub fn summary(tasks: f64, enabled: f64) -> String {
        format!("{}, {} enabled", counted(tasks, "task"), group_thousands(enabled))
    }

    /// `<kind>, <format>`.
    #[must_use]
    pub fn kind(kind: &str, format: &str) -> String {
        format!("{kind}, {format}")
    }

    /// `<database> (all collections)`.
    #[must_use]
    pub fn all_collections(database: &str) -> String {
        format!("{database} (all collections)")
    }

    /// `Writes: <format> in <folder>, named <pattern>`.
    #[must_use]
    pub fn writes(format: &str, folder: &str, pattern: &str) -> String {
        format!("Writes: {format} in {folder}, named {pattern}")
    }

    /// `Query: <parts>`.
    #[must_use]
    pub fn query(parts: &str) -> String {
        format!("Query: {parts}")
    }

    /// `filter <filter>`.
    #[must_use]
    pub fn filter(filter: &str) -> String {
        format!("filter {filter}")
    }

    /// `projection <projection>`.
    #[must_use]
    pub fn projection(projection: &str) -> String {
        format!("projection {projection}")
    }

    /// `Keeps: the last 7 files it wrote`.
    #[must_use]
    pub fn keeps_files(count: f64) -> String {
        format!("Keeps: the last {} it wrote", counted(count, "file"))
    }

    /// `Keeps: the last 7 folders it wrote`.
    #[must_use]
    pub fn keeps_folders(count: f64) -> String {
        format!("Keeps: the last {} it wrote", counted(count, "folder"))
    }

    /// `2 old outputs deleted`.
    #[must_use]
    pub fn old_outputs(count: f64) -> String {
        format!("{} deleted", counted(count, "old output"))
    }

    /// `2 tasks running`.
    #[must_use]
    pub fn tasks_running(count: f64) -> String {
        format!("{} running", counted(count, "task"))
    }

    /// How a run ended, in words.
    #[must_use]
    pub fn status(status: RunStatus) -> &'static str {
        match status {
            RunStatus::Done => "done",
            RunStatus::Failed => "failed",
            RunStatus::Skipped => "skipped",
            RunStatus::Cancelled => "cancelled",
            RunStatus::Missed => "missed",
        }
    }

    /// How a run was started, in words.
    #[must_use]
    pub fn trigger(trigger: RunTrigger) -> &'static str {
        match trigger {
            RunTrigger::Schedule => "scheduled",
            RunTrigger::Manual => "Run now",
            RunTrigger::Missed => "missed, run late",
        }
    }
}

/// The notifications of runs (`task.notify`).
pub mod notify_text {
    /// The button that shows the page.
    pub const SHOW: &str = "Show scheduled tasks";
    /// The button that reveals the output.
    pub const REVEAL: &str = "Reveal";

    /// `Scheduled task "<name>" failed: <error>`.
    #[must_use]
    pub fn failed(name: &str, error: &str) -> String {
        format!("Scheduled task \"{name}\" failed: {error}")
    }

    /// `Scheduled task "<name>" was skipped: <error>`.
    #[must_use]
    pub fn skipped(name: &str, error: &str) -> String {
        format!("Scheduled task \"{name}\" was skipped: {error}")
    }

    /// `Scheduled task "<name>" done (<what>) in <seconds> s: <file>`.
    #[must_use]
    pub fn done(name: &str, what: &str, seconds: &str, file: &str) -> String {
        format!("Scheduled task \"{name}\" done ({what}) in {seconds} s: {file}")
    }
}

/// The entries other areas show for this one.
pub mod menu_text {
    /// The entry that opens the form of a new task.
    pub const SCHEDULE: &str = "Schedule…";
}
