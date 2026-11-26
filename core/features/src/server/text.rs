//! Ported from `src/features/server/text.ts`
//! The text of the interface of the Server area, word for word as its cards write it (R10.1).

use super::types::{ServerSection, UnavailableKind};
use datardo_shared::text_units::group_thousands;

/// A count and its noun, singular for 1: `1 replica`, `2 replicas`.
#[must_use]
pub fn counted(value: f64, one: &str, many: &str) -> String {
    #[allow(clippy::float_cmp)]
    let single = value == 1.0;
    format!("{} {}", group_thousands(value), if single { one } else { many })
}

/// **Server**.
pub const PAGE: &str = "Server";

/// The name of a section in the section bar.
#[must_use]
pub fn section(section: ServerSection) -> &'static str {
    match section {
        ServerSection::Overview => "Overview",
        ServerSection::Clients => "Clients",
        ServerSection::SlowLog => "Slow log",
        ServerSection::Memory => "Memory",
        ServerSection::Replication => "Replication",
        ServerSection::Configuration => "Configuration",
    }
}

/// The commands of Go to.
pub mod commands {
    /// **Server**.
    pub const SHOW: &str = "Server";
    /// `Server: Clients`.
    #[must_use]
    pub fn section(section: &str) -> String {
        format!("Server: {section}")
    }
    /// **Clear slow log…**.
    pub const SLOW_LOG_RESET: &str = "Clear slow log…";
    /// **Find largest keys**.
    pub const LARGEST_KEYS: &str = "Find largest keys";
}

/// The toolbar of the page.
pub mod toolbar {
    use datardo_shared::js::js_number_text;

    /// **Auto**.
    pub const AUTO: &str = "Auto";
    /// **Off**.
    pub const OFF: &str = "Off";
    /// `5 s`.
    #[must_use]
    pub fn seconds(seconds: f64) -> String {
        format!("{} s", js_number_text(seconds))
    }
    /// **Refresh**.
    pub const REFRESH: &str = "Refresh";
}

/// The title of the plan that opens the page.
pub const OPEN_PLAN: &str = "Open the Server page";

/// The sentence of `server.unavailable`, by its kind.
#[must_use]
pub fn unavailable(kind: UnavailableKind, command: &str, error: &str) -> String {
    match kind {
        UnavailableKind::NotAllowed => format!("{command} needs a user that may run it: {error}"),
        UnavailableKind::NotThere => format!("This server does not allow {command}: {error}"),
        UnavailableKind::Loading => {
            format!("The server is loading its data and does not answer {command} yet: {error}")
        }
        UnavailableKind::Other => error.to_owned(),
    }
}

/// What a value that is missing is written as.
pub const MISSING: &str = "—";

/// `1,288,490,188 bytes`.
#[must_use]
pub fn bytes(bytes: &str) -> String {
    format!("{bytes} bytes")
}

/// The Overview section.
pub mod overview {
    use super::counted;

    /// The titles of the tiles.
    pub mod tiles {
        /// **Version**.
        pub const VERSION: &str = "Version";
        /// **Mode**.
        pub const MODE: &str = "Mode";
        /// **Role**.
        pub const ROLE: &str = "Role";
        /// **Uptime**.
        pub const UPTIME: &str = "Uptime";
        /// **Memory**.
        pub const MEMORY: &str = "Memory";
        /// **Clients**.
        pub const CLIENTS: &str = "Clients";
        /// **Commands per second**.
        pub const COMMANDS: &str = "Commands per second";
        /// **Hit rate**.
        pub const HIT_RATE: &str = "Hit rate";
        /// **Keys**.
        pub const KEYS: &str = "Keys";
        /// **Persistence**.
        pub const PERSISTENCE: &str = "Persistence";
    }

    /// `Valkey 8.0.1 · answers as Redis 7.2.4`.
    #[must_use]
    pub fn named_server(name: &str, version: &str, redis_version: &str) -> String {
        format!("{name} {version} · answers as Redis {redis_version}")
    }
    /// `port 6379`.
    #[must_use]
    pub fn port(port: &str) -> String {
        format!("port {port}")
    }
    /// `master`.
    pub const MASTER: &str = "master";
    /// `2 replicas`.
    #[must_use]
    pub fn replicas(count: f64) -> String {
        counted(count, "replica", "replicas")
    }
    /// `replica of 10.0.0.5:6379`.
    #[must_use]
    pub fn replica_of(address: &str) -> String {
        format!("replica of {address}")
    }
    /// `link up`.
    pub const LINK_UP: &str = "link up";
    /// `link down`.
    pub const LINK_DOWN: &str = "link down";
    /// `1.2 GB of 4.0 GB (30%)`.
    #[must_use]
    pub fn memory_of(used: &str, limit: &str, percent: f64) -> String {
        format!("{used} of {limit} ({}%)", datardo_shared::js::js_number_text(percent))
    }
    /// `1.2 GB · no limit`.
    #[must_use]
    pub fn no_limit(used: &str) -> String {
        format!("{used} · no limit")
    }
    /// `peak 1.5 GB`.
    #[must_use]
    pub fn peak(peak: &str) -> String {
        format!("peak {peak}")
    }
    /// `12 connected`.
    #[must_use]
    pub fn connected(count: &str) -> String {
        format!("{count} connected")
    }
    /// `0 blocked · up to 10,000`.
    #[must_use]
    pub fn blocked(blocked: &str, limit: &str) -> String {
        format!("{blocked} blocked · up to {limit}")
    }
    /// `3 connections were refused: the limit of clients was reached.`
    #[must_use]
    pub fn refused(count: f64) -> String {
        format!("{} refused: the limit of clients was reached.", counted(count, "connection was", "connections were"))
    }
    /// `in 1.2 KB/s · out 3.4 KB/s`.
    #[must_use]
    pub fn traffic(input: &str, output: &str) -> String {
        format!("in {input}/s · out {output}/s")
    }
    /// The hits and misses.
    #[must_use]
    pub fn hits(hits: &str, misses: &str) -> String {
        format!("{hits} hits · {misses} misses since the server started or its statistics were reset")
    }
    /// `52,310 in 3 databases`.
    #[must_use]
    pub fn keys(keys: &str, databases: f64) -> String {
        format!("{keys} in {}", counted(databases, "database", "databases"))
    }
    /// `12 expired · 0 evicted`.
    #[must_use]
    pub fn expired(expired: &str, evicted: &str) -> String {
        format!("{expired} expired · {evicted} evicted")
    }
    /// The server loads its dataset.
    pub const LOADING: &str = "Loading the dataset from disk.";
    /// A snapshot is being saved.
    pub const SAVING: &str = "Saving a snapshot now.";
    /// The last snapshot failed.
    pub const SNAPSHOT_FAILED: &str = "The last snapshot failed.";
    /// `Last snapshot 4 min ago · 12 changes since.`
    #[must_use]
    pub fn last_snapshot(ago: &str, changes: &str) -> String {
        format!("Last snapshot {ago} ago · {changes} changes since.")
    }
    /// The append-only file is off.
    pub const AOF_OFF: &str = "Append-only file off.";
    /// The append-only file is on.
    pub const AOF_ON: &str = "Append-only file on.";
    /// It is being rewritten.
    pub const REWRITING: &str = "Rewriting it now.";
    /// Its last rewrite failed.
    pub const REWRITE_FAILED: &str = "The last rewrite failed.";
    /// Its last write failed.
    pub const WRITE_FAILED: &str = "The last write to it failed.";
    /// The table of the databases.
    pub const DATABASES: &str = "Keys per database";
    /// The columns of the table of the databases.
    pub mod columns {
        /// **Database**.
        pub const DATABASE: &str = "Database";
        /// **Keys**.
        pub const KEYS: &str = "Keys";
        /// **With an expiry**.
        pub const EXPIRES: &str = "With an expiry";
        /// **Average TTL**.
        pub const AVERAGE_TTL: &str = "Average TTL";
    }
    /// No database has keys.
    pub const NO_KEYS: &str = "No keys.";
    /// **Open keys**.
    pub const OPEN_KEYS: &str = "Open keys";
}

/// The Replication section.
pub mod replication {
    /// The titles of the tiles.
    pub mod tiles {
        /// **Role**.
        pub const ROLE: &str = "Role";
        /// **Replicas**.
        pub const REPLICAS: &str = "Replicas";
        /// **Offset**.
        pub const OFFSET: &str = "Offset";
        /// **Backlog**.
        pub const BACKLOG: &str = "Backlog";
        /// **Failover**.
        pub const FAILOVER: &str = "Failover";
        /// **Link**.
        pub const LINK: &str = "Link";
        /// **Last contact**.
        pub const LAST_CONTACT: &str = "Last contact";
        /// **Sync**.
        pub const SYNC: &str = "Sync";
        /// **Priority**.
        pub const PRIORITY: &str = "Priority";
    }
    /// `on · 1.0 MB`.
    #[must_use]
    pub fn on(size: &str) -> String {
        format!("on · {size}")
    }
    /// `off`.
    pub const OFF: &str = "off";
    /// `up`.
    pub const UP: &str = "up";
    /// `down`.
    pub const DOWN: &str = "down";
    /// `down for 12 s`.
    #[must_use]
    pub fn down_for(time: &str) -> String {
        format!("down for {time}")
    }
    /// `12 s ago`.
    #[must_use]
    pub fn ago(time: &str) -> String {
        format!("{time} ago")
    }
    /// `in progress · 1.2 MB left`.
    #[must_use]
    pub fn syncing(left: &str) -> String {
        format!("in progress · {left} left")
    }
    /// The note of a replica.
    pub const REFUSES_WRITES: &str = "This server is a replica: it refuses writes.";
    /// No replica.
    pub const NO_REPLICA: &str = "No replica is connected to this server.";
    /// The columns of the table of the replicas.
    pub mod columns {
        /// **Address**.
        pub const ADDRESS: &str = "Address";
        /// **State**.
        pub const STATE: &str = "State";
        /// **Offset**.
        pub const OFFSET: &str = "Offset";
        /// **Behind**.
        pub const BEHIND: &str = "Behind";
        /// **Lag**.
        pub const LAG: &str = "Lag";
    }
}

/// The Clients section.
pub mod clients {
    use super::counted;
    use crate::server::clients::ClientColumn;
    use datardo_shared::text_units::group_thousands;

    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by address, name, user or command";
    /// **Idle ≤**.
    pub const IDLE: &str = "Idle ≤";
    /// `3 of 12 clients · 14:02:11`.
    #[must_use]
    pub fn count(shown: f64, read: f64, at: &str) -> String {
        format!("{} of {} · {at}", group_thousands(shown), counted(read, "client", "clients"))
    }
    /// The header of a column.
    #[must_use]
    pub fn column(column: ClientColumn) -> &'static str {
        match column {
            ClientColumn::Id => "ID",
            ClientColumn::Address => "Address",
            ClientColumn::Name => "Name",
            ClientColumn::User => "User",
            ClientColumn::Db => "DB",
            ClientColumn::Age => "Age",
            ClientColumn::Idle => "Idle",
            ClientColumn::Command => "Command",
            ClientColumn::State => "State",
            ClientColumn::Subscriptions => "Subscriptions",
            ClientColumn::Memory => "Memory",
        }
    }
    /// **Datardo**.
    pub const DATARDO: &str = "Datardo";
    /// **this page**.
    pub const THIS_PAGE: &str = "this page";
    /// `2 channels`.
    #[must_use]
    pub fn channels(count: f64) -> String {
        counted(count, "channel", "channels")
    }
    /// `1 pattern`.
    #[must_use]
    pub fn patterns(count: f64) -> String {
        counted(count, "pattern", "patterns")
    }
    /// `1 shard channel`.
    #[must_use]
    pub fn shard_channels(count: f64) -> String {
        counted(count, "shard channel", "shard channels")
    }
    /// **Disconnect…**.
    pub const DISCONNECT: &str = "Disconnect…";
    /// **Copy address**.
    pub const COPY_ADDRESS: &str = "Copy address";
    /// **Copy row**.
    pub const COPY_ROW: &str = "Copy row";
    /// No client matches.
    pub const NO_MATCH: &str = "No client matches the filters.";
}

/// **State**: the word of a letter of `flags`, when it is known.
#[must_use]
pub fn state(letter: char) -> Option<&'static str> {
    Some(match letter {
        'S' => "replica",
        'M' => "master",
        'P' => "subscriber",
        'O' => "monitor",
        'x' => "in a transaction",
        'b' => "blocked",
        'd' => "watched key changed",
        't' => "tracking",
        'c' | 'A' => "closing",
        'r' => "read-only",
        'U' => "unix socket",
        'e' => "not evicted",
        'T' => "no-touch",
        _ => return None,
    })
}

/// The confirmation of `server.kill-client`.
pub mod kill {
    /// `Disconnect client 42?`
    #[must_use]
    pub fn title(id: &str) -> String {
        format!("Disconnect client {id}?")
    }
    /// `idle 3 s`.
    #[must_use]
    pub fn idle(time: &str) -> String {
        format!("idle {time}")
    }
    /// `user app`.
    #[must_use]
    pub fn user(user: &str) -> String {
        format!("user {user}")
    }
    /// `last command blpop`.
    #[must_use]
    pub fn last_command(command: &str) -> String {
        format!("last command {command}")
    }
    /// What closing does.
    pub const CLOSED: &str = "Its connection is closed at once, and a transaction it had open is discarded. Most clients connect again by themselves.";
    /// A replica.
    pub const REPLICA: &str = "This client is a replica: it will connect again and may copy the whole dataset.";
    /// The master.
    pub const MASTER: &str = "This is the link to the master: this server stops replicating until it connects again.";
    /// **Disconnect**.
    pub const BUTTON: &str = "Disconnect";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str =
        "A closed connection cannot be opened again from the server, and what the client had not finished is lost.";
    /// The page's own client.
    pub const OWN_CONNECTION: &str =
        "This is the connection Datardo reads this page with. Use Disconnect in the connection island.";
    /// `Disconnected client 42.`
    #[must_use]
    pub fn disconnected(id: &str) -> String {
        format!("Disconnected client {id}.")
    }
    /// `Client 42 was already gone.`
    #[must_use]
    pub fn already_gone(id: &str) -> String {
        format!("Client {id} was already gone.")
    }
}

/// The Slow log section.
pub mod slow_log {
    use super::counted;
    use datardo_shared::text_units::group_thousands;

    /// The line of a positive threshold.
    #[must_use]
    pub fn logs_slower(time: &str, microseconds: &str) -> String {
        format!("The server logs the commands that take longer than {time} (slowlog-log-slower-than {microseconds}).")
    }
    /// The line of a threshold of 0.
    pub const LOGS_EVERY: &str = "The server logs every command (slowlog-log-slower-than 0).";
    /// The line of a negative threshold.
    #[must_use]
    pub fn off(microseconds: &str) -> String {
        format!("The slow log is off (slowlog-log-slower-than {microseconds}): no command is logged.")
    }
    /// The line of a threshold that could not be read.
    #[must_use]
    pub fn not_known(sentence: &str) -> String {
        format!("The threshold is not known: {sentence}")
    }
    /// How to change it.
    pub const TO_CHANGE: &str = "To change it, run CONFIG SET slowlog-log-slower-than in the console.";
    /// **Open console**.
    pub const OPEN_CONSOLE: &str = "Open console";
    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by command, client or name";
    /// **Slower than**.
    pub const SLOWER_THAN: &str = "Slower than";
    /// `3 of 12 entries · 14:02:11`.
    #[must_use]
    pub fn count(shown: f64, read: f64, at: &str) -> String {
        format!("{} of {} · {at}", group_thousands(shown), counted(read, "entry", "entries"))
    }
    /// `3 of 1,000 entries (the server has 1,204)`.
    #[must_use]
    pub fn count_of_more(shown: f64, read: f64, length: f64) -> String {
        format!(
            "{} of {} (the server has {})",
            group_thousands(shown),
            counted(read, "entry", "entries"),
            group_thousands(length)
        )
    }
    /// **Clear…**.
    pub const CLEAR: &str = "Clear…";
    /// The headers of the columns.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
    pub struct Columns {
        /// **Time**.
        pub time: &'static str,
        /// **Duration**.
        pub duration: &'static str,
        /// **Command**.
        pub command: &'static str,
        /// **Client**.
        pub client: &'static str,
        /// **Name**.
        pub name: &'static str,
    }
    /// The headers of the columns.
    pub const COLUMNS: Columns =
        Columns { time: "Time", duration: "Duration", command: "Command", client: "Client", name: "Name" };
    /// The note under the table.
    pub const NOTE: &str = "A duration is the time the server spent running the command. It leaves out the time the command waited for its turn and the time on the network.";
    /// The empty log, with a positive threshold.
    #[must_use]
    pub fn empty(time: &str) -> String {
        format!("No slow commands: none took longer than {time} since the log was last cleared.")
    }
    /// The empty log, with a threshold of 0 or not known.
    pub const EMPTY_EVERY: &str = "No slow commands since the log was last cleared.";
    /// The empty log, with the log off.
    pub const NOTHING_LOGGED: &str = "Nothing is logged.";
    /// No entry matches.
    pub const NO_MATCH: &str = "No entry matches the filters.";
    /// **Copy command**.
    pub const COPY_COMMAND: &str = "Copy command";
    /// The fields of the inspector.
    pub mod fields {
        /// **ID**.
        pub const ID: &str = "ID";
        /// **Time**.
        pub const TIME: &str = "Time";
        /// **Duration**.
        pub const DURATION: &str = "Duration";
        /// **Client**.
        pub const CLIENT: &str = "Client";
        /// **Name**.
        pub const NAME: &str = "Name";
        /// **Command**.
        pub const COMMAND: &str = "Command";
    }
    /// `12,345 µs`.
    #[must_use]
    pub fn microseconds(value: &str) -> String {
        format!("{value} µs")
    }
}

/// The confirmation of `server.slow-log-reset`.
pub mod reset {
    use super::counted;

    /// `Clear the slow log of Cache local?`
    #[must_use]
    pub fn title(connection: &str) -> String {
        format!("Clear the slow log of {connection}?")
    }
    /// What clearing does.
    #[must_use]
    pub fn removed(count: f64) -> String {
        format!(
            "The {} removed from the server, for every client and every tool that reads them. The server goes on logging with the same threshold.",
            counted(count, "entry is", "entries are")
        )
    }
    /// `12 entries`.
    #[must_use]
    pub fn touches(count: f64) -> String {
        counted(count, "entry", "entries")
    }
    /// **Clear**.
    pub const BUTTON: &str = "Clear";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The entries are kept nowhere else.";
    /// `Cleared the slow log of Cache local.`
    #[must_use]
    pub fn cleared(connection: &str) -> String {
        format!("Cleared the slow log of {connection}.")
    }
    /// `The slow log of Cache local is already empty.`
    #[must_use]
    pub fn empty(connection: &str) -> String {
        format!("The slow log of {connection} is already empty.")
    }
}

/// The Memory section.
pub mod memory {
    use datardo_shared::js::js_number_text;

    /// The titles of the tiles.
    pub mod tiles {
        /// **Allocated**.
        pub const ALLOCATED: &str = "Allocated";
        /// **Peak**.
        pub const PEAK: &str = "Peak";
        /// **Data**.
        pub const DATA: &str = "Data";
        /// **Overhead**.
        pub const OVERHEAD: &str = "Overhead";
        /// **Keys**.
        pub const KEYS: &str = "Keys";
        /// **Fragmentation**.
        pub const FRAGMENTATION: &str = "Fragmentation";
    }
    /// `now at 80% of the peak`.
    #[must_use]
    pub fn of_peak(percent: f64) -> String {
        format!("now at {}% of the peak", js_number_text(percent))
    }
    /// `60% of what is allocated beyond the start`.
    #[must_use]
    pub fn of_allocated(percent: f64) -> String {
        format!("{}% of what is allocated beyond the start", js_number_text(percent))
    }
    /// `about 120 B each`.
    #[must_use]
    pub fn each(size: &str) -> String {
        format!("about {size} each")
    }
    /// `1.2 MB more in the system than allocated`.
    #[must_use]
    pub fn more(size: &str) -> String {
        format!("{size} more in the system than allocated")
    }
    /// `1.2 MB less in the system than allocated`.
    #[must_use]
    pub fn less(size: &str) -> String {
        format!("{size} less in the system than allocated")
    }
    /// The table of the overhead.
    pub const OVERHEAD_TABLE: &str = "Where the overhead goes";
    /// The parts of the overhead.
    pub mod parts {
        /// The server at start.
        pub const STARTUP: &str = "The server at start";
        /// The replication backlog.
        pub const BACKLOG: &str = "Replication backlog";
        /// The buffers of the replicas.
        pub const REPLICAS: &str = "Buffers of the replicas";
        /// The buffers of the clients.
        pub const CLIENTS: &str = "Buffers of the clients";
        /// The append-only file buffer.
        pub const AOF: &str = "Append-only file buffer";
        /// The cached scripts.
        pub const SCRIPTS: &str = "Cached scripts";
        /// The functions.
        pub const FUNCTIONS: &str = "Functions";
        /// `Tables of db0`.
        #[must_use]
        pub fn tables(database: &str) -> String {
            format!("Tables of {database}")
        }
    }
    /// **Advice of the server**.
    pub const ADVICE: &str = "Advice of the server";
    /// **Largest keys**.
    pub const LARGEST_KEYS: &str = "Largest keys";
}

/// `server.largest-keys`.
pub mod largest_keys {
    use super::counted;
    use datardo_shared::text_units::group_thousands;

    /// **Database**.
    pub const DATABASE: &str = "Database";
    /// `db0 (52,310 keys)`.
    #[must_use]
    pub fn database_choice(database: &str, keys: f64) -> String {
        format!("{database} ({})", counted(keys, "key", "keys"))
    }
    /// **Find largest keys**.
    pub const FIND: &str = "Find largest keys";
    /// **Examine 100,000 more**.
    pub const MORE: &str = "Examine 100,000 more";
    /// What it does, before it runs.
    pub const BEFORE: &str =
        "Find the keys that take the most memory in a database. Datardo examines up to 100,000 keys at a time.";
    /// The progress.
    #[must_use]
    pub fn progress(database: &str, examined: f64, about: &str) -> String {
        format!("Finding the largest keys of {database} — {} of about {about} keys", group_thousands(examined))
    }
    /// Every key was examined.
    #[must_use]
    pub fn all(examined: f64, database: &str, seconds: &str) -> String {
        format!("Examined all {} of {database} in {seconds} s.", counted(examined, "key", "keys"))
    }
    /// Some keys were examined.
    #[must_use]
    pub fn bound(examined: f64, about: &str, database: &str, seconds: &str) -> String {
        format!(
            "Examined {} of about {about} keys of {database} in {seconds} s. Larger keys may be among the others.",
            group_thousands(examined)
        )
    }
    /// It was stopped.
    #[must_use]
    pub fn stopped(examined: f64, about: &str, database: &str) -> String {
        format!("Stopped after {} of about {about} keys of {database}.", group_thousands(examined))
    }
    /// Keys that could not be measured.
    #[must_use]
    pub fn failed(count: f64) -> String {
        format!(
            "{} could not be measured: the user of this connection may not read them.",
            counted(count, "key", "keys")
        )
    }
    /// `db3 has no keys.`
    #[must_use]
    pub fn no_keys(database: &str) -> String {
        format!("{database} has no keys.")
    }
    /// How a size is measured.
    pub const ESTIMATE: &str = "The size of a hash, a list, a set, a sorted set or a stream is an estimate: the server measures 5 of its elements (SAMPLES 5).";
    /// The columns of the table.
    pub mod columns {
        /// **#**.
        pub const RANK: &str = "#";
        /// **Key**.
        pub const KEY: &str = "Key";
        /// **Type**.
        pub const TYPE: &str = "Type";
        /// **Memory**.
        pub const MEMORY: &str = "Memory";
    }
    /// **Open key**.
    pub const OPEN_KEY: &str = "Open key";
    /// **Copy name**.
    pub const COPY_NAME: &str = "Copy name";
    /// **Delete key…**.
    pub const DELETE_KEY: &str = "Delete key…";
}

/// The names the window gives its parts, for the accessibility of the page.
pub mod window {
    /// The section bar.
    pub const SECTION_BAR: &str = "Sections of the Server page";
    /// The toolbar.
    pub const TOOLBAR: &str = "Toolbar of the Server page";
    /// The time of the last read.
    pub const LAST_READ: &str = "The time of the last read";
    /// The menu of a row.
    pub const ROW_MENU: &str = "More";
    /// **Copy**.
    pub const COPY: &str = "Copy";
    /// **Cancel**.
    pub const CANCEL: &str = "Cancel";
    /// The inspector without a row.
    pub const EMPTY_LINE: &str = "Select a row or a tile to see it here.";
    /// The tables.
    pub mod tables {
        /// The clients.
        pub const CLIENTS: &str = "Clients";
        /// The slow log.
        pub const SLOW_LOG: &str = "Slow log";
        /// The configuration.
        pub const CONFIG: &str = "Configuration";
        /// The databases.
        pub const DATABASES: &str = "Keys per database";
        /// The replicas.
        pub const REPLICAS: &str = "Replicas";
        /// The overhead.
        pub const OVERHEAD: &str = "Where the overhead goes";
        /// The largest keys.
        pub const LARGEST_KEYS: &str = "Largest keys";
    }
}

/// The Configuration section.
pub mod config {
    use super::counted;
    use datardo_shared::text_units::group_thousands;

    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by parameter or value";
    /// `3 of 180 parameters · 14:02:11`.
    #[must_use]
    pub fn count(shown: f64, read: f64, at: &str) -> String {
        format!("{} of {} · {at}", group_thousands(shown), counted(read, "parameter", "parameters"))
    }
    /// The notice.
    pub const NOTICE: &str = "The configuration is read-only in this release. To change a parameter, run CONFIG SET in the console, which confirms it.";
    /// **Open console**.
    pub const OPEN_CONSOLE: &str = "Open console";
    /// The columns.
    pub mod columns {
        /// **Parameter**.
        pub const PARAMETER: &str = "Parameter";
        /// **Value**.
        pub const VALUE: &str = "Value";
    }
    /// An empty value.
    pub const EMPTY: &str = "empty";
    /// A secret.
    pub const HIDDEN: &str = "Hidden: Datardo does not show the passwords of the server.";
    /// A secret not set.
    pub const NOT_SET: &str = "not set";
    /// **Copy parameter**.
    pub const COPY_PARAMETER: &str = "Copy parameter";
    /// **Copy value**.
    pub const COPY_VALUE: &str = "Copy value";
    /// No parameter matches.
    pub const NO_MATCH: &str = "No parameter matches the filter.";
}
