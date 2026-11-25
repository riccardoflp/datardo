//! Ported from `src/features/monitor/parts/slow-text.ts`
//! The text of the interface of the Slow queries section of the Monitor page and of its Operations, word for word as
//! their cards write it; `text.rs` gathers it with the rest of the area's (R10.1).

use super::intervals::SinceMinutes;
use super::units::counted;

/// The label of the source's choice.
pub const SOURCE: &str = "Source";
/// The profiler.
pub const PROFILER: &str = "Profiler";
/// The server log.
pub const SERVER_LOG: &str = "Server log";
/// The label of the database's choice.
pub const DATABASE: &str = "Database";
/// Every database.
pub const ALL_DATABASES: &str = "All databases";
/// The label of **Since**.
pub const SINCE: &str = "Since";

/// The choices of **Since**: `15 minutes`, `1 hour`, `24 hours`, `All`.
#[must_use]
pub fn since_choice(minutes: SinceMinutes) -> Option<&'static str> {
    match minutes {
        15 => Some("15 minutes"),
        60 => Some("1 hour"),
        1440 => Some("24 hours"),
        0 => Some("All"),
        _ => None,
    }
}

/// **By query**.
pub const BY_QUERY: &str = "By query";
/// **All**.
pub const ALL: &str = "All";
/// The placeholder of the filter.
pub const FILTER: &str = "Filter by namespace, operation, plan or query";

/// What the profiler or the log records.
pub mod recording {
    /// The profiler is off.
    pub const OFF: &str = "Profiler off";
    /// `Recording operations slower than 100 ms`.
    #[must_use]
    pub fn slower(ms: &str) -> String {
        format!("Recording operations slower than {ms} ms")
    }
    /// The profiler records every operation.
    pub const EVERY: &str = "Recording all operations";
    /// `The server logs the operations slower than 100 ms`.
    #[must_use]
    pub fn log(ms: &str) -> String {
        format!("The server logs the operations slower than {ms} ms")
    }
}

/// `1 operation`, `12 operations`.
#[must_use]
pub fn operations(count: f64) -> String {
    counted(count, "operation", "operations")
}

/// `1 query`, `12 queries`.
#[must_use]
pub fn queries(count: f64) -> String {
    counted(count, "query", "queries")
}

/// `the latest 1,000`.
#[must_use]
pub fn latest(count: &str) -> String {
    format!("the latest {count}")
}

/// What the log no longer has.
pub const OLDER_LINES: &str = "older lines are no longer in the log";

/// The headers of the columns of the table by query.
pub mod group_columns {
    /// Count.
    pub const COUNT: &str = "Count";
    /// Total ms.
    pub const TOTAL: &str = "Total ms";
    /// Avg ms.
    pub const AVERAGE: &str = "Avg ms";
    /// Max ms.
    pub const MAX: &str = "Max ms";
    /// Examined / returned.
    pub const EXAMINED: &str = "Examined / returned";
    /// Op.
    pub const OP: &str = "Op";
    /// Namespace.
    pub const NAMESPACE: &str = "Namespace";
    /// Query.
    pub const QUERY: &str = "Query";
    /// Plan.
    pub const PLAN: &str = "Plan";
    /// Last.
    pub const LAST: &str = "Last";
}

/// The headers of the columns of the table of every operation.
pub mod operation_columns {
    /// Time.
    pub const TIME: &str = "Time";
    /// Op.
    pub const OP: &str = "Op";
    /// Namespace.
    pub const NAMESPACE: &str = "Namespace";
    /// Ms.
    pub const MS: &str = "Ms";
    /// Docs examined.
    pub const DOCS_EXAMINED: &str = "Docs examined";
    /// Keys examined.
    pub const KEYS_EXAMINED: &str = "Keys examined";
    /// Returned.
    pub const RETURNED: &str = "Returned";
    /// Plan.
    pub const PLAN: &str = "Plan";
    /// Command.
    pub const COMMAND: &str = "Command";
}

/// After a next batch of a cursor.
pub const GET_MORE_MARK: &str = "(getMore)";

/// `1 getMore batch`, `3 getMore batches`.
#[must_use]
pub fn get_mores(count: f64) -> String {
    counted(count, "getMore batch", "getMore batches")
}

/// `120 documents examined per document returned`.
#[must_use]
pub fn examined_per_returned(count: &str) -> String {
    format!("{count} documents examined per document returned")
}

/// The mark of a query an index could help.
pub const INDEX_COULD_HELP: &str = "An index could help";

/// Why an index could help.
pub mod why {
    /// A collection scan.
    pub const COLLECTION_SCAN: &str = "The plan scans the whole collection (COLLSCAN).";
    /// A sort in memory.
    pub const IN_MEMORY_SORT: &str = "The results are sorted in memory.";
    /// `120 documents are examined per document returned.`.
    #[must_use]
    pub fn examined(count: &str) -> String {
        format!("{count} documents are examined per document returned.")
    }
    /// `An index on { status: 1 } (…) could serve this query.`.
    #[must_use]
    pub fn index(keys: &str) -> String {
        format!("An index on {keys} (equality fields, then sort, then range) could serve this query.")
    }
}

/// The button that creates the suggested index.
pub const CREATE_INDEX: &str = "Create index…";
/// The button that opens the query in its collection.
pub const OPEN_IN_COLLECTION: &str = "Open in collection";
/// The button that explains the query.
pub const EXPLAIN: &str = "Explain";
/// The button that copies the query.
pub const COPY_QUERY: &str = "Copy query";
/// The button that shows the operations of a query.
pub const SHOW_OPERATIONS: &str = "Show operations";

/// `example: the slowest, 850 ms at 17/11/2026, 14:02:11 · 3 getMore batches · apps: shop`.
#[must_use]
pub fn example(millis: &str, time: &str, get_mores: &str, applications: &str) -> String {
    format!("example: the slowest, {millis} ms at {time}{get_mores}{applications}")
}

/// ` · apps: shop, admin`.
#[must_use]
pub fn apps(applications: &str) -> String {
    format!(" · apps: {applications}")
}

/// The title of a profiler document in the inspector.
pub const PROFILER_DOCUMENT: &str = "Profiler document";
/// The title of a log entry in the inspector.
pub const LOG_ENTRY: &str = "Log entry";

/// What an empty table says.
pub mod empty {
    use super::SinceMinutes;

    /// Nothing matches the filter.
    pub const FILTERED: &str = "No operation matches the filter.";
    /// Nothing in the log.
    #[must_use]
    pub fn log(ms: &str, since: &str) -> String {
        format!("No operations slower than {ms} ms in the server log{since}. Lower the threshold to log more of them.")
    }
    /// The profiler is off.
    pub const PROFILER_OFF: &str = "The profiler of this database is off: choose \"slow operations\" and Apply to record the operations slower than the threshold, or look at the server log.";
    /// Nothing recorded.
    #[must_use]
    pub fn nothing(since: &str) -> String {
        format!("No operations recorded{since}.")
    }
    /// The end of the sentences by **Since**: ` in the last 15 minutes`, …, and nothing for **All**.
    #[must_use]
    pub fn since(minutes: SinceMinutes) -> Option<&'static str> {
        match minutes {
            15 => Some(" in the last 15 minutes"),
            60 => Some(" in the last hour"),
            1440 => Some(" in the last 24 hours"),
            0 => Some(""),
            _ => None,
        }
    }
}

/// What the section says on a mongos.
pub const MONGOS: &str = "A mongos keeps no profiler: connect to a shard to use it.";
/// What the section says on a server older than 4.4.
pub const TOO_OLD: &str =
    "The server log lists slow queries in a form Datardo reads from MongoDB 4.4: use the profiler.";

/// The controls and texts of the profiler (`monitor.set-profiler`).
pub mod profile {
    /// Its label.
    pub const LABEL: &str = "Profile";
    /// Off.
    pub const OFF: &str = "Off";
    /// Slow operations.
    pub const SLOW: &str = "Slow operations";
    /// All operations.
    pub const EVERY: &str = "All operations";
    /// Before the threshold.
    pub const SLOWER_THAN: &str = "slower than";
    /// After the threshold.
    pub const MS: &str = "ms";
    /// The button that applies.
    pub const APPLY: &str = "Apply";
    /// The button that clears.
    pub const CLEAR: &str = "Clear";
    /// `Set the profiler of shop`.
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Set the profiler of {database}")
    }
    /// `The profiler of shop is off.`.
    #[must_use]
    pub fn is_off(database: &str) -> String {
        format!("The profiler of {database} is off.")
    }
    /// `The profiler of shop records operations slower than 100 ms.`.
    #[must_use]
    pub fn records_slower(database: &str, ms: &str) -> String {
        format!("The profiler of {database} records operations slower than {ms} ms.")
    }
    /// `The profiler of shop records every operation.`.
    #[must_use]
    pub fn records_every(database: &str) -> String {
        format!("The profiler of {database} records every operation.")
    }
    /// `Profiler not changed: …`.
    #[must_use]
    pub fn not_changed(message: &str) -> String {
        format!("Profiler not changed: {message}")
    }
    /// The refusal on a read-only connection.
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: the profiler can't be changed.")
    }
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "It changes a server setting, not documents. Setting the former values puts it back.";
}

/// The texts of `monitor.set-log-threshold`.
pub mod log_threshold {
    /// Its label.
    pub const LABEL: &str = "Log operations slower than";
    /// `Log operations slower than 100 ms`.
    #[must_use]
    pub fn title(ms: &str) -> String {
        format!("Log operations slower than {ms} ms")
    }
    /// `Operations slower than 100 ms are now logged.`.
    #[must_use]
    pub fn done(ms: &str) -> String {
        format!("Operations slower than {ms} ms are now logged.")
    }
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "It changes a server setting. Setting the former value puts it back.";
}

/// The texts of `monitor.clear-profiler`.
pub mod clear {
    /// `Clear the profiler of shop`.
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Clear the profiler of {database}")
    }
    /// `Clear the operations recorded by the profiler of shop?`.
    #[must_use]
    pub fn question(database: &str) -> String {
        format!("Clear the operations recorded by the profiler of {database}?")
    }
    /// The warning of the confirmation.
    pub const WARNING: &str =
        "The system.profile collection is emptied; the profiler keeps recording with the same settings.";
    /// The button of the confirmation.
    pub const BUTTON: &str = "Clear";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The recorded operations are not kept anywhere else.";
    /// `Cleared the profiler of shop.`.
    #[must_use]
    pub fn done(database: &str) -> String {
        format!("Cleared the profiler of {database}.")
    }
    /// `The profiler of shop could not be read: nothing was cleared.`.
    #[must_use]
    pub fn not_read(database: &str) -> String {
        format!("The profiler of {database} could not be read: nothing was cleared.")
    }
}

/// The texts of `monitor.create-suggested-index`.
pub mod create_suggested {
    /// `Create the index { status: 1 } on shop.orders`.
    #[must_use]
    pub fn title(keys: &str, namespace: &str) -> String {
        format!("Create the index {keys} on {namespace}")
    }
    /// `Create the index { status: 1 } on shop.orders?`.
    #[must_use]
    pub fn question(keys: &str, namespace: &str) -> String {
        format!("Create the index {keys} on {namespace}?")
    }
    /// The warning of the confirmation.
    pub const WARNING: &str = "Building an index reads the whole collection: on a large collection it takes time and loads the server. Every write then also updates the index.";
    /// The button of the confirmation.
    pub const BUTTON: &str = "Create index";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "An index is not a document. Dropping the index in the Indexes section removes it.";
    /// `Created the index status_1 on shop.orders.`.
    #[must_use]
    pub fn created(name: &str, namespace: &str) -> String {
        format!("Created the index {name} on {namespace}.")
    }
    /// `Index not created: …`.
    #[must_use]
    pub fn not_created(message: &str) -> String {
        format!("Index not created: {message}")
    }
    /// `shop.orders already has the index status_1 on { status: 1 }.`.
    #[must_use]
    pub fn exists(namespace: &str, name: &str, keys: &str) -> String {
        format!("{namespace} already has the index {name} on {keys}.")
    }
    /// `shop.recent is a view: it has no indexes of its own.`.
    #[must_use]
    pub fn view(namespace: &str) -> String {
        format!("{namespace} is a view: it has no indexes of its own.")
    }
}

/// The texts of `monitor.open-slow-query`.
pub mod open {
    /// `Open shop.orders`.
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Open {namespace}")
    }
    /// `open shop.orders with the filter { status: "paid" }`.
    #[must_use]
    pub fn filter(namespace: &str, filter: &str) -> String {
        format!("open {namespace} with the filter {filter}")
    }
    /// `open shop.orders with the pipeline`.
    #[must_use]
    pub fn pipeline(namespace: &str) -> String {
        format!("open {namespace} with the pipeline")
    }
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "Nothing is written; closing the tab is enough.";
    /// The refusal of an operation that cannot be opened.
    pub const CANNOT_OPEN: &str = "This operation cannot be opened in its collection.";
}
