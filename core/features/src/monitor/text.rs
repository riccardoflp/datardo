//! Ported from `src/features/monitor/text.ts`
//! The text of the interface of the Monitor page, word for word as the cards of `docs/features/monitor.md` write it
//! (R10.1). The texts of the Stats, Replication and Sharding sections are in `parts/*_text.rs` and gathered here.

use super::types::MonitorSection;

pub use super::parts::replication_text as replication;
pub use super::parts::sharding_text as sharding;
pub use super::parts::slow_text as slow;
pub use super::parts::statistics_text as statistics;

/// The page's name.
pub const PAGE: &str = "Monitor";
/// The title of the plan that opens it.
pub const OPEN_PLAN: &str = "Open the Monitor page";

/// The name of a section in the section bar.
#[must_use]
pub fn section(section: MonitorSection) -> &'static str {
    match section {
        MonitorSection::Operations => "Operations",
        MonitorSection::SlowQueries => "Slow queries",
        MonitorSection::Stats => "Stats",
        MonitorSection::Replication => "Replication",
        MonitorSection::Sharding => "Sharding",
    }
}

/// The commands of the palette.
pub mod commands {
    /// The command that opens the page.
    pub const SHOW: &str = "Monitor";
    /// `Monitor: Slow queries`.
    #[must_use]
    pub fn section(section: &str) -> String {
        format!("Monitor: {section}")
    }
}

/// The toolbar of the page.
pub mod toolbar {
    use datardo_shared::text_units::js_number_text;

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

/// The status of a read-only connection.
pub const READ_ONLY_STATUS: &str = "Read-only";
/// **Copy**.
pub const COPY: &str = "Copy";

/// The names the window gives its parts, for the accessibility of the page; no card writes them.
pub mod window {
    /// The section bar.
    pub const SECTION_BAR: &str = "Sections of the Monitor page";
    /// The toolbar.
    pub const TOOLBAR: &str = "Toolbar of the Monitor page";
    /// `Toolbar of Operations`.
    #[must_use]
    pub fn section_toolbar(section: &str) -> String {
        format!("Toolbar of {section}")
    }
    /// The menu of a row.
    pub const ROW_MENU: &str = "More";
    /// The mark after the type of an operation that waits for a lock, whose tooltip says so.
    pub const LOCK_MARK: &str = "lock";
    /// The inspector without a row.
    pub const EMPTY_LINE: &str = "Select a row to see it here.";
    /// The table of the operations.
    pub const OPERATIONS_TABLE: &str = "Operations in progress";
    /// The table of the slow queries.
    pub const SLOW_TABLE: &str = "Slow queries";
    /// The profiler's level.
    pub const PROFILER_LEVEL: &str = "Profiler level";
    /// The threshold.
    pub const THRESHOLD: &str = "Threshold in ms";
    /// While reading.
    pub const READING: &str = "Reading…";
    /// Why an index could help.
    pub const WHY: &str = "Why an index could help";
    /// The query.
    pub const QUERY: &str = "Query";
}

/// *The connection Production is read-only.*
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}

/// The sentence of a command that needs a role (`monitor.show`, "States").
#[must_use]
pub fn needs_role(command: &str, message: &str) -> String {
    format!("{command} needs a role that allows it (clusterMonitor has it): {message}")
}

/// The sentence of a command the server does not allow (`monitor.show`, "States").
#[must_use]
pub fn not_allowed(command: &str, message: &str) -> String {
    format!("This server does not allow {command}: {message}")
}

/// The Operations section.
pub mod operations {
    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by namespace, type, client or command";
    /// The label of the running time's filter.
    pub const RUNNING_AT_LEAST: &str = "Running ≥";
    /// Idle connections.
    pub const IDLE: &str = "Idle connections";
    /// System operations.
    pub const SYSTEM: &str = "System operations";
    /// `3 of 12 operations · 14:02:11`.
    #[must_use]
    pub fn count(shown: &str, read: &str, noun: &str, time: &str) -> String {
        format!("{shown} of {read} {noun} · {time}")
    }
    /// One operation.
    pub const ONE: &str = "operation";
    /// Several operations.
    pub const MANY: &str = "operations";

    /// The headers of the columns.
    pub mod columns {
        /// Opid.
        pub const OPID: &str = "Opid";
        /// Type.
        pub const TYPE: &str = "Type";
        /// Namespace.
        pub const NAMESPACE: &str = "Namespace";
        /// Running.
        pub const RUNNING: &str = "Running";
        /// Client.
        pub const CLIENT: &str = "Client";
        /// Plan.
        pub const PLAN: &str = "Plan";
        /// Command.
        pub const COMMAND: &str = "Command";
    }

    /// The tooltip of the lock mark.
    pub const WAITING_FOR_LOCK: &str = "Waiting for a lock";
    /// The running time of an idle connection.
    pub const IDLE_RUNNING: &str = "idle";
    /// Nothing running.
    pub const NOTHING_RUNNING: &str = "No operations running.";
    /// Nothing matches the filters.
    pub const NOTHING_MATCHES: &str = "No operation matches the filters.";
    /// The item of the row menu.
    pub const KILL: &str = "Kill…";
}

/// The texts of `monitor.kill-operation`.
pub mod kill {
    /// `Kill operation 1204?`.
    #[must_use]
    pub fn title(opid: &str) -> String {
        format!("Kill operation {opid}?")
    }
    /// `find shop.orders — running 12.4 s`.
    #[must_use]
    pub fn operation(kind: &str, namespace: &str, running: &str) -> String {
        format!("{kind} {namespace} — running {running}")
    }
    /// The warning of the confirmation.
    pub const WARNING: &str =
        "The operation is interrupted and its client receives an error. Writes already done are not undone.";
    /// The button of the confirmation.
    pub const BUTTON: &str = "Kill";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "A killed operation cannot be started again, and what it wrote stays written.";
    /// `Killed operation 1204.`.
    #[must_use]
    pub fn killed(opid: &str) -> String {
        format!("Killed operation {opid}.")
    }
}
