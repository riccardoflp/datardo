//! Ported from `src/features/monitor/parts/replication-text.ts`
//! The text of the interface of the Replication section of the Monitor page and of its Reads and Operations, word for
//! word as their cards write it (`monitor.replication`, `monitor.read-oplog`, `monitor.step-down`); `text.rs` gathers
//! it with the rest of the area's (R10.1).

/// The tiles of the section.
pub mod tiles {
    use datardo_shared::text_units::js_number_text;

    /// The label of the replica set's tile.
    pub const REPLICA_SET: &str = "Replica set";
    /// `term 12 · protocol v1`.
    #[must_use]
    pub fn term_line(term: &str, protocol: &str) -> String {
        format!("term {term} · protocol v{protocol}")
    }
    /// The label of the primary's tile.
    pub const PRIMARY: &str = "Primary";
    /// No primary.
    pub const NONE: &str = "none";
    /// `connected to db1:27017 (SECONDARY)`.
    #[must_use]
    pub fn connected_to(host: &str, state: &str) -> String {
        format!("connected to {host} ({state})")
    }
    /// The label of the members' tile.
    pub const MEMBERS: &str = "Members";
    /// `3 / 3 healthy`.
    #[must_use]
    pub fn healthy(healthy: f64, total: f64) -> String {
        format!("{} / {} healthy", js_number_text(healthy), js_number_text(total))
    }
    /// The label of the lag's tile.
    pub const LAG: &str = "Replication lag";
    /// No lag.
    pub const UP_TO_DATE: &str = "every member is up to date";
    /// The delayed members are not counted.
    pub const DELAYED_LEFT_OUT: &str = "delayed members left out";
    /// The label of the oplog's tile.
    pub const OPLOG_WINDOW: &str = "Oplog window";
    /// `1.2 GB of 5 GB · 1,204 entries · since 2026-11-12 08:14:02`.
    #[must_use]
    pub fn oplog_line(size: &str, max_size: &str, entries: &str, since: &str) -> String {
        format!("{size} of {max_size} · {entries} entries · since {since}")
    }
    /// The label of the elections' tile.
    pub const ELECTIONS: &str = "Elections";
    /// `10 s timeout`.
    #[must_use]
    pub fn timeout(seconds: &str) -> String {
        format!("{seconds} timeout")
    }
    /// `heartbeat every 2 s`.
    #[must_use]
    pub fn heartbeat(seconds: &str) -> String {
        format!("heartbeat every {seconds}")
    }
    /// Chaining allowed.
    pub const CHAINING_ALLOWED: &str = "chaining allowed";
    /// Chaining not allowed.
    pub const CHAINING_NOT_ALLOWED: &str = "chaining not allowed";
}

/// The table of the members.
pub mod members {
    /// Its title.
    pub const TITLE: &str = "Members";
    /// `as of 14:02:11`.
    #[must_use]
    pub fn as_of(time: &str) -> String {
        format!("as of {time}")
    }
    /// The button that steps the primary down.
    pub const STEP_DOWN: &str = "Step down…";
    /// Why it is disabled.
    pub const NO_PRIMARY: &str = "There is no primary";

    /// The headers of the columns.
    pub mod columns {
        /// Member.
        pub const MEMBER: &str = "Member";
        /// State.
        pub const STATE: &str = "State";
        /// Lag.
        pub const LAG: &str = "Lag";
        /// Last applied.
        pub const LAST_APPLIED: &str = "Last applied";
        /// Heartbeat.
        pub const HEARTBEAT: &str = "Heartbeat";
        /// Ping.
        pub const PING: &str = "Ping";
        /// Sync source.
        pub const SYNC_SOURCE: &str = "Sync source";
        /// Priority.
        pub const PRIORITY: &str = "Priority";
        /// Votes.
        pub const VOTES: &str = "Votes";
        /// Notes.
        pub const NOTES: &str = "Notes";
        /// Uptime.
        pub const UPTIME: &str = "Uptime";
    }

    /// After a member that is down.
    pub const DOWN: &str = "(down)";
    /// `4 s ago`.
    #[must_use]
    pub fn ago(time: &str) -> String {
        format!("{time} ago")
    }
    /// `2 ms`.
    #[must_use]
    pub fn milliseconds(count: &str) -> String {
        format!("{count} ms")
    }
    /// A value that is missing.
    pub const MISSING: &str = "—";
    /// A hidden member.
    pub const HIDDEN: &str = "hidden";
    /// `delayed 1h 0m`.
    #[must_use]
    pub fn delayed(span: &str) -> String {
        format!("delayed {span}")
    }
    /// A member of priority 0.
    pub const NEVER_PRIMARY: &str = "never primary";
    /// A member that builds no index.
    pub const NO_INDEX_BUILDS: &str = "no index builds";
}

/// The oplog's table.
pub mod oplog {
    /// Its title.
    pub const TITLE: &str = "Oplog";
    /// The placeholder of the filter.
    pub const FILTER: &str = "Database or collection (shop, shop.users)";
    /// The label of the operation's choice.
    pub const OPERATION: &str = "Operation";

    /// The choices of the operation.
    pub mod operations {
        /// All but no-ops.
        pub const ALL_BUT_NOOPS: &str = "All but no-ops";
        /// Insert.
        pub const INSERT: &str = "Insert";
        /// Update.
        pub const UPDATE: &str = "Update";
        /// Delete.
        pub const DELETE: &str = "Delete";
        /// Command / transaction.
        pub const COMMAND: &str = "Command / transaction";
        /// No-op.
        pub const NOOP: &str = "No-op";
        /// Everything.
        pub const EVERYTHING: &str = "Everything";
    }

    /// The label of the count's choice.
    pub const LAST: &str = "Last";
    /// `the 50 most recent entries, newest first`.
    #[must_use]
    pub fn most_recent(count: &str) -> String {
        format!("the {count} most recent entries, newest first")
    }
    /// `all 50 most recent matching entries, newest first`.
    #[must_use]
    pub fn all_matching(count: &str) -> String {
        format!("all {count} most recent matching entries, newest first")
    }

    /// The headers of the columns.
    pub mod columns {
        /// Time.
        pub const TIME: &str = "Time";
        /// Op.
        pub const OP: &str = "Op";
        /// Namespace.
        pub const NAMESPACE: &str = "Namespace";
        /// `_id`.
        pub const ID: &str = "_id";
        /// Change.
        pub const CHANGE: &str = "Change";
    }

    /// An empty oplog.
    pub const EMPTY: &str = "The oplog is empty.";
    /// No entry matches the filters.
    pub const NOTHING_MATCHES: &str = "No entry matches.";
}

/// `db1:27017 is a standalone server: …`.
#[must_use]
pub fn standalone(server: &str) -> String {
    format!(
        "{server} is a standalone server: it is not part of a replica set, so there is no replication and no oplog."
    )
}

/// The server when its name is not known.
pub const THIS_SERVER: &str = "This server";

/// What the section says on a mongos.
pub const MONGOS: &str = "Connected to a mongos (sharded cluster): add a connection to a shard to see its replica set and oplog. The Sharding section shows the cluster.";

/// `Member details need the clusterMonitor role: …`.
#[must_use]
pub fn needs_cluster_monitor(message: &str) -> String {
    format!("Member details need the clusterMonitor role: {message}")
}

/// `Oplog: …`.
#[must_use]
pub fn oplog_failed(message: &str) -> String {
    format!("Oplog: {message}")
}

/// What the section says when reading the oplog took too long.
#[must_use]
pub fn oplog_too_slow(message: &str) -> String {
    format!("Few entries match and the oplog is long: reading it took more than 10 s. {message}")
}

/// The texts of `monitor.step-down`.
pub mod step_down {
    /// `Step down the primary db1:27017 of rs0`.
    #[must_use]
    pub fn title(primary: &str, set: &str) -> String {
        format!("Step down the primary {primary} of {set}")
    }
    /// `Step down the primary db1:27017 of rs0?`.
    #[must_use]
    pub fn question(primary: &str, set: &str) -> String {
        format!("Step down the primary {primary} of {set}?")
    }
    /// The warning of the confirmation.
    pub const WARNING: &str = "The members elect a new primary: writes fail until then (usually a few seconds). The current primary can not be elected again for 60 seconds.";
    /// The button of the confirmation.
    pub const BUTTON: &str = "Step down";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The election is the replica set’s: it cannot be undone.";
    /// `db1:27017 stepped down: a new primary is being elected.`.
    #[must_use]
    pub fn done(primary: &str) -> String {
        format!("{primary} stepped down: a new primary is being elected.")
    }
    /// The refusal without a primary.
    pub const NO_PRIMARY: &str = "There is no primary to step down.";
}
