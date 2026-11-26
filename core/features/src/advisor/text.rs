//! Ported from `src/features/advisor/text.ts`
//! The text of the interface of the Index advisor, word for word as the cards of `docs/features/advisor.md` write it
//! (R10.1). Each object of the TypeScript `text` is a module; each text that takes values is a function.
#![allow(missing_docs)]

use datardo_shared::text_units::group_thousands;
use datardo_shared::js::js_number_text;

#[allow(clippy::cast_precision_loss)]
fn thousands(count: u64) -> String {
    group_thousands(count as f64)
}

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{} {}", thousands(count), if count == 1 { one } else { many })
}

pub const PAGE: &str = "Index advisor";

/// The name of a tab: `Index advisor`, `Index advisor · shop`, `Index advisor · shop.orders`.
#[must_use]
pub fn tab(scope: Option<&str>) -> String {
    scope.map_or_else(|| "Index advisor".to_owned(), |scope| format!("Index advisor · {scope}"))
}

pub const OPEN_PLAN: &str = "Open the Index advisor";

pub mod commands {
    pub const SHOW: &str = "Index advisor";
    pub const TURN_ON_PROFILER: &str = "Turn on the profiler";
}

pub mod toolbar {
    pub const EVERY_DATABASE: &str = "every database";

    #[must_use]
    pub fn analyzed_at(time: &str) -> String {
        format!("Analyzed at {time}")
    }

    pub const REFRESH: &str = "Refresh";
    pub const REFRESH_TOOLTIP: &str = "Read the indexes and the slow operations again";
    pub const ANALYZING: &str = "Analyzing…";
}

pub mod summary {
    use super::plural;

    #[must_use]
    pub fn collections(count: u64) -> String {
        plural(count, "collection", "collections")
    }

    #[must_use]
    pub fn indexes(count: u64) -> String {
        plural(count, "index", "indexes")
    }

    #[must_use]
    pub fn size(size: &str) -> String {
        format!("{size} of indexes")
    }

    #[must_use]
    pub fn suggestions(count: u64) -> String {
        plural(count, "suggestion", "suggestions")
    }

    pub const NOTHING: &str = "nothing to suggest";
    pub const LOADING: &str = "Reading the indexes and the slow operations…";
}

pub mod sources {
    use super::{js_number_text, plural, thousands};

    #[must_use]
    pub fn line(threshold: f64, parts: &str, since: &str) -> String {
        format!("Slow operations (slower than {} ms): {parts}, since {since}.", js_number_text(threshold))
    }

    #[must_use]
    pub fn none(threshold: f64) -> String {
        format!("Slow operations (slower than {} ms): none.", js_number_text(threshold))
    }

    #[must_use]
    pub fn from_profiler(count: u64, database: Option<&str>) -> String {
        let of = database.map_or_else(String::new, |database| format!(" of {database}"));
        format!("{} from the profiler{of}", plural(count, "operation", "operations"))
    }

    #[must_use]
    pub fn from_log(count: u64) -> String {
        format!("{} from the server log", plural(count, "operation", "operations"))
    }

    #[must_use]
    pub fn log_unreadable(message: &str) -> String {
        format!("The server log can't be read: {message}")
    }

    #[must_use]
    pub fn profiler_off(database: &str) -> String {
        format!("The profiler of {database} is off: only the slow operations still in the server log are seen.")
    }

    #[must_use]
    pub fn profilers_off(count: u64) -> String {
        format!(
            "The profiler is off on {} databases: only the slow operations still in the server log are seen.",
            thousands(count)
        )
    }

    pub const TURN_ON: &str = "Turn on…";

    #[must_use]
    pub fn turn_on_for(database: &str) -> String {
        format!("Turn on for {database}…")
    }

    #[must_use]
    pub fn turn_on_tooltip(database: &str, threshold: f64) -> String {
        format!("Record the operations on {database} slower than {} ms", js_number_text(threshold))
    }

    #[must_use]
    pub fn failed(what: &str, message: &str) -> String {
        format!("{what}: {message}")
    }
}

pub mod lists {
    pub const CREATE: &str = "Indexes to create";
    pub const REDUNDANT: &str = "Redundant indexes";
    pub const UNUSED: &str = "Unused indexes";
}

pub mod create {
    use super::{plural, thousands};

    #[must_use]
    pub fn why(operations: u64, total: &str, reason: &str) -> String {
        format!("{}, {total} in total, {reason}.", plural(operations, "slow operation", "slow operations"))
    }

    pub const SERVES: &str = "This index (equality fields, then sort, then range) can serve it.";

    #[must_use]
    pub fn serves_all(shapes: u64) -> String {
        format!("This index (equality fields, then sort, then range) can serve all {} query shapes.", thousands(shapes))
    }

    pub const COLLECTION_SCAN: &str = "read the whole collection";
    pub const IN_MEMORY_SORT: &str = "sorted in memory";
    pub const EXAMINED_MANY: &str = "examined many more documents than they returned";

    #[must_use]
    pub fn query(times: u64, average: &str, examined: &str, returned: &str) -> String {
        format!("{} · avg {average} · {examined} examined / {returned} returned", plural(times, "time", "times"))
    }

    pub const COLLECTION_SCAN_MARK: &str = "collection scan";
    pub const IN_MEMORY_SORT_MARK: &str = "in-memory sort";
    pub const OPEN: &str = "Open";
    pub const OPEN_TOOLTIP: &str = "Open the slowest of these queries in the collection tab";
    pub const EXPLAIN: &str = "Explain";
    pub const EXPLAIN_TOOLTIP: &str = "Open it and show how the server runs it now";

    #[must_use]
    pub fn more(count: u64) -> String {
        format!("+{} more {}", thousands(count), if count == 1 { "query" } else { "queries" })
    }

    pub const FEWER: &str = "Fewer queries";
    pub const CREATE_INDEX: &str = "Create index…";

    #[must_use]
    pub fn create_tooltip(keys: &str, namespace: &str) -> String {
        format!("Create {keys} on {namespace}")
    }

    pub const COPY: &str = "Copy";
    pub const COPY_TOOLTIP: &str = "Copy the mongosh command";
}

pub mod redundant {
    use super::plural;

    #[must_use]
    pub fn why(by: &str) -> String {
        format!(
            "Every query that can use it can use {by}, which starts with the same fields: this one only costs writes and memory."
        )
    }

    #[must_use]
    pub fn used(uses: u64, since: &str) -> String {
        format!("Used {} since {since} (the planner may pick either index).", plural(uses, "time", "times"))
    }

    #[must_use]
    pub fn drop_reason(by: &str) -> String {
        format!("Its fields are the start of {by}, which serves the same queries.")
    }
}

pub mod unused {
    use super::thousands;

    pub const NOTE: &str = "Use is counted since the server started (or the index was created), on the server Datardo is connected to: on a replica set, check the other members too before dropping. Unique and TTL indexes are not listed: they work without being read by queries.";

    #[must_use]
    pub fn too_recent(count: u64) -> String {
        if count == 1 {
            "1 more index wasn’t used yet, but its statistics started less than a day ago: check again later."
                .to_owned()
        } else {
            format!(
                "{} more indexes weren’t used yet, but their statistics started less than a day ago: check again later.",
                thousands(count)
            )
        }
    }

    #[must_use]
    pub fn since(ago: &str, when: &str) -> String {
        format!("Not used by any query since {ago} ({when}).")
    }

    pub const SINCE_START: &str = "Not used by any query since the statistics started.";
    pub const HIDDEN: &str = "Hidden: no query uses it, yet every write keeps it up to date. If nothing got slower since it was hidden, drop it.";

    #[must_use]
    pub fn drop_reason(ago: &str) -> String {
        format!("No query used it since {ago}.")
    }

    pub const HIDDEN_DROP_REASON: &str = "It is hidden, so no query uses it.";
}

pub mod buttons {
    pub const HIDE: &str = "Hide";
    pub const HIDE_TOOLTIP: &str =
        "Queries stop using it, but it is kept up to date: unhide it at once if something gets slower";
    pub const UNHIDE: &str = "Unhide";
    pub const UNHIDE_TOOLTIP: &str = "Let queries use the index again";
    pub const DROP: &str = "Drop…";
}

pub mod empty {
    pub const CREATE: &str = "No slow operation needs a new index.";
    pub const NO_SLOW_OPERATIONS: &str =
        "No slow operations recorded yet: turn on the profiler, use the application for a while, then refresh.";
    pub const REDUNDANT: &str = "No index is the start of another one.";
    pub const UNUSED_TOO_RECENT: &str = "No index has been unused for a day or more.";
    pub const UNUSED: &str = "Every index was used since the statistics started.";
}

pub const READ_ONLY_TOOLTIP: &str = "The connection is read-only";
pub const READ_ONLY_STATUS: &str = "Read-only";

pub mod ago {
    use super::thousands;

    pub const MINUTE: &str = "a minute ago";

    #[must_use]
    pub fn minutes(count: u64) -> String {
        format!("{} minutes ago", thousands(count))
    }

    #[must_use]
    pub fn hours(count: u64) -> String {
        format!("{} hours ago", thousands(count))
    }

    #[must_use]
    pub fn days(count: u64) -> String {
        format!("{} days ago", thousands(count))
    }
}

pub mod turn_on {
    use super::js_number_text;

    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Turn on the profiler of {database}")
    }

    #[must_use]
    pub fn question(database: &str) -> String {
        format!("Turn on the profiler of {database}?")
    }

    #[must_use]
    pub fn says(database: &str, threshold: f64) -> String {
        format!(
            "Operations on {database} slower than {} ms will be recorded in {database}.system.profile (a small capped collection), so the advisor can see which queries need an index. Profiling adds a little work to slow operations; it can be turned off from the Monitor page.",
            js_number_text(threshold)
        )
    }

    pub const BUTTON: &str = "Turn on";
    pub const CANNOT_UNDO: &str = "It changes a setting of the server, not documents. The Slow queries section of the Monitor page turns the profiler off again.";

    #[must_use]
    pub fn done(database: &str, threshold: f64) -> String {
        format!(
            "The profiler of {database} records operations slower than {} ms. Use the application for a while, then refresh.",
            js_number_text(threshold)
        )
    }

    #[must_use]
    pub fn failed(message: &str) -> String {
        format!("Profiler not changed: {message}")
    }

    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: the profiler can't be changed.")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_counts_and_the_numbers_as_typescript_does() {
        assert_eq!(tab(None), "Index advisor");
        assert_eq!(tab(Some("shop.orders")), "Index advisor · shop.orders");
        assert_eq!(summary::indexes(1), "1 index");
        assert_eq!(summary::indexes(1200), "1,200 indexes");
        assert_eq!(sources::none(100.0), "Slow operations (slower than 100 ms): none.");
        assert_eq!(sources::from_profiler(3, Some("shop")), "3 operations from the profiler of shop");
        assert_eq!(create::more(1), "+1 more query");
        assert_eq!(create::more(2), "+2 more queries");
        assert_eq!(
            unused::too_recent(2),
            "2 more indexes weren’t used yet, but their statistics started less than a day ago: check again later."
        );
        assert_eq!(
            turn_on::done("shop", 12.5),
            "The profiler of shop records operations slower than 12.5 ms. Use the application for a while, then refresh."
        );
    }
}
