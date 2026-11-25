//! Ported from `src/features/monitor/parts/statistics-text.ts`
//! The text of the interface of the Stats section of the Monitor page and of its Reads, word for word as their cards
//! write it (`monitor.stats`, `monitor.rates`); `text.rs` gathers it with the rest of the area's (R10.1).

/// The tiles of the section.
pub mod tiles {
    /// Server.
    pub const SERVER: &str = "Server";
    /// Uptime.
    pub const UPTIME: &str = "Uptime";
    /// Connections.
    pub const CONNECTIONS: &str = "Connections";
    /// `812 available · 1,204 created`.
    #[must_use]
    pub fn connections_line(available: &str, created: &str) -> String {
        format!("{available} available · {created} created")
    }
    /// The label of the rates' tile.
    pub const OPERATIONS_PER_SECOND: &str = "Operations / s";
    /// The label of the counters' tile, before a second read.
    pub const OPERATIONS: &str = "Operations";
    /// The line of the counters' tile, before a second read.
    pub const SINCE_START: &str = "since start · rates after the next refresh";
    /// Network / s.
    pub const NETWORK: &str = "Network / s";
    /// `↓ 1.5 MB`.
    #[must_use]
    pub fn bytes_in(size: &str) -> String {
        format!("↓ {size}")
    }
    /// `↑ 1.5 MB`.
    #[must_use]
    pub fn bytes_out(size: &str) -> String {
        format!("↑ {size}")
    }
    /// Memory.
    pub const MEMORY: &str = "Memory";
    /// `512 MB`.
    #[must_use]
    pub fn megabytes(count: &str) -> String {
        format!("{count} MB")
    }
    /// `2,048 MB virtual`.
    #[must_use]
    pub fn virtual_(count: &str) -> String {
        format!("{count} MB virtual")
    }
}

/// The table of the databases.
pub mod databases {
    /// Its title.
    pub const TITLE: &str = "Databases";

    /// The headers of its columns.
    pub mod columns {
        /// Database.
        pub const NAME: &str = "Database";
        /// Collections.
        pub const COLLECTIONS: &str = "Collections";
        /// Views.
        pub const VIEWS: &str = "Views";
        /// Documents.
        pub const DOCUMENTS: &str = "Documents";
        /// Data.
        pub const DATA: &str = "Data";
        /// Storage.
        pub const STORAGE: &str = "Storage";
        /// Indexes.
        pub const INDEXES: &str = "Indexes";
        /// Index size.
        pub const INDEX_SIZE: &str = "Index size";
    }
}

/// The table of the collections of a database.
pub mod collections {
    /// `Collections of shop`.
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Collections of {database}")
    }

    /// The headers of its columns.
    pub mod columns {
        /// Collection.
        pub const NAME: &str = "Collection";
        /// Type.
        pub const TYPE: &str = "Type";
        /// Documents.
        pub const DOCUMENTS: &str = "Documents";
        /// Avg size.
        pub const AVERAGE_SIZE: &str = "Avg size";
        /// Data.
        pub const DATA: &str = "Data";
        /// Storage.
        pub const STORAGE: &str = "Storage";
        /// Indexes.
        pub const INDEXES: &str = "Indexes";
        /// Index size.
        pub const INDEX_SIZE: &str = "Index size";
    }
}
