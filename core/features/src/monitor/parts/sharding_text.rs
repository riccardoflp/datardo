//! Ported from `src/features/monitor/parts/sharding-text.ts`
//! The text of the interface of the Sharding section of the Monitor page and of its Reads, Derivation and Operations,
//! word for word as their cards write it (`monitor.sharding`, `monitor.read-sharding`, `monitor.read-sharding-events`,
//! `monitor.balance`, `monitor.set-balancer`, `monitor.set-collection-balancing`); `text.rs` gathers it with the rest
//! of the area's (R10.1).

/// The tiles of the section.
pub mod tiles {
    /// Shards.
    pub const SHARDS: &str = "Shards";
    /// `1 draining`.
    #[must_use]
    pub fn draining(count: &str) -> String {
        format!("{count} draining")
    }
    /// `1 not active`.
    #[must_use]
    pub fn not_active(count: &str) -> String {
        format!("{count} not active")
    }
    /// `zones: EU, US`.
    #[must_use]
    pub fn zones(zones: &str) -> String {
        format!("zones: {zones}")
    }
    /// No zones.
    pub const NO_ZONES: &str = "no zones";
    /// Sharded collections.
    pub const COLLECTIONS: &str = "Sharded collections";
    /// `1 with balancing off`.
    #[must_use]
    pub fn balancing_off(count: &str) -> String {
        format!("{count} with balancing off")
    }
    /// `1 not balanced`.
    #[must_use]
    pub fn not_balanced(count: &str) -> String {
        format!("{count} not balanced")
    }
    /// Chunks.
    pub const CHUNKS: &str = "Chunks";
    /// `2 jumbo`.
    #[must_use]
    pub fn jumbo(count: &str) -> String {
        format!("{count} jumbo")
    }
    /// No jumbo chunks.
    pub const NO_JUMBO: &str = "no jumbo chunks";
    /// `chunk size 128 MB`.
    #[must_use]
    pub fn chunk_size(size: &str) -> String {
        format!("chunk size {size} MB")
    }
    /// Balancer.
    pub const BALANCER: &str = "Balancer";
    /// Enabled.
    pub const ENABLED: &str = "enabled";
    /// Disabled.
    pub const DISABLED: &str = "disabled";
    /// Not known.
    pub const UNKNOWN: &str = "?";
    /// A round in progress.
    pub const IN_ROUND: &str = "round in progress";
    /// Idle.
    pub const IDLE: &str = "idle";
    /// `12 rounds`.
    #[must_use]
    pub fn rounds(count: &str) -> String {
        format!("{count} rounds")
    }
    /// `window 23:00–06:00 (config server time)`.
    #[must_use]
    pub fn window(start: &str, stop: &str) -> String {
        format!("window {start}–{stop} (config server time)")
    }
    /// No secondary throttle.
    pub const NO_THROTTLE: &str = "no secondary throttle";
    /// Migrations (24 h).
    pub const MIGRATIONS: &str = "Migrations (24 h)";
    /// `12 done · 1 failed`.
    #[must_use]
    pub fn migrations_value(done: &str, failed: &str) -> String {
        format!("{done} done · {failed} failed")
    }
    /// `2 balancer rounds with errors`.
    #[must_use]
    pub fn failed_rounds(count: &str) -> String {
        format!("{count} balancer rounds with errors")
    }
    /// See the recent events.
    pub const SEE_EVENTS: &str = "see the recent events";
    /// Config servers.
    pub const CONFIG_SERVERS: &str = "Config servers";
    /// `3 members`.
    #[must_use]
    pub fn members(count: &str) -> String {
        format!("{count} members")
    }
    /// `2 of 3 mongos active`.
    #[must_use]
    pub fn routers(active: &str, total: &str) -> String {
        format!("{active} of {total} mongos active")
    }
    /// `mongos 8.2.0`.
    #[must_use]
    pub fn mongos_version(version: &str) -> String {
        format!("mongos {version}")
    }
}

/// The table of the shards.
pub mod shards {
    /// Its title.
    pub const TITLE: &str = "Shards";
    /// `as of 14:02:11`.
    #[must_use]
    pub fn as_of(time: &str) -> String {
        format!("as of {time}")
    }
    /// The button that stops the balancer.
    pub const STOP_BALANCER: &str = "Stop balancer…";
    /// The button that starts the balancer.
    pub const START_BALANCER: &str = "Start balancer…";

    /// The headers of its columns.
    pub mod columns {
        /// Shard.
        pub const SHARD: &str = "Shard";
        /// Replica set.
        pub const REPLICA_SET: &str = "Replica set";
        /// Members.
        pub const MEMBERS: &str = "Members";
        /// State.
        pub const STATE: &str = "State";
        /// Draining.
        pub const DRAINING: &str = "Draining";
        /// Zones.
        pub const ZONES: &str = "Zones";
        /// Chunks.
        pub const CHUNKS: &str = "Chunks";
        /// Data.
        pub const DATA: &str = "Data";
        /// Documents.
        pub const DOCUMENTS: &str = "Documents";
        /// Primary of.
        pub const PRIMARY_OF: &str = "Primary of";
    }

    /// A shard that is not a replica set.
    pub const STANDALONE: &str = "(standalone)";
    /// An active shard.
    pub const ACTIVE: &str = "active";
    /// `state 2`.
    #[must_use]
    pub fn state(state: &str) -> String {
        format!("state {state}")
    }
    /// Yes.
    pub const YES: &str = "yes";
    /// `40% of the sharded data`.
    #[must_use]
    pub fn share(percent: &str) -> String {
        format!("{percent}% of the sharded data")
    }
    /// A cluster without shards.
    pub const EMPTY: &str = "The cluster has no shards yet (addShard).";
    /// The shards could not be read.
    pub const FAILED: &str = "The shards could not be read.";
}

/// The table of the sharded collections.
pub mod collections {
    /// Its title.
    pub const TITLE: &str = "Sharded collections";
    /// The placeholder of the filter.
    pub const FILTER: &str = "Filter by namespace or shard key";
    /// `3 of 12 collections`.
    #[must_use]
    pub fn count(shown: &str, total: &str) -> String {
        format!("{shown} of {total} collections")
    }
    /// `· data per shard of the first 50 only`.
    #[must_use]
    pub fn limited(count: &str) -> String {
        format!("· data per shard of the first {count} only")
    }

    /// The headers of its columns.
    pub mod columns {
        /// Namespace.
        pub const NAMESPACE: &str = "Namespace";
        /// Shard key.
        pub const KEY: &str = "Shard key";
        /// Unique.
        pub const UNIQUE: &str = "Unique";
        /// Balancing.
        pub const BALANCING: &str = "Balancing";
        /// Chunks.
        pub const CHUNKS: &str = "Chunks";
        /// Chunks per shard.
        pub const CHUNKS_PER_SHARD: &str = "Chunks per shard";
        /// Data.
        pub const DATA: &str = "Data";
        /// Documents.
        pub const DOCUMENTS: &str = "Documents";
        /// Distribution.
        pub const DISTRIBUTION: &str = "Distribution";
        /// Balance.
        pub const BALANCE: &str = "Balance";
        /// Jumbo.
        pub const JUMBO: &str = "Jumbo";
    }

    /// Balancing on.
    pub const ON: &str = "on";
    /// Balancing off.
    pub const OFF: &str = "off";
    /// Yes.
    pub const YES: &str = "yes";
    /// `shard01: 1.5 GB (40%)`.
    #[must_use]
    pub fn portion(shard: &str, amount: &str, percent: &str) -> String {
        format!("{shard}: {amount} ({percent}%)")
    }
    /// No sharded collection.
    pub const EMPTY: &str = "No collection is sharded yet.";
    /// Nothing matches the filter.
    pub const NOTHING_MATCHES: &str = "No collection matches the filter.";
    /// The collections could not be read.
    pub const FAILED: &str = "The sharded collections could not be read.";
}

/// The inspector of a sharded collection.
pub mod inspector {
    /// The button that disables its balancing.
    pub const DISABLE: &str = "Disable balancing…";
    /// The button that enables its balancing.
    pub const ENABLE: &str = "Enable balancing…";
    /// The button that copies its shard key.
    pub const COPY_KEY: &str = "Copy shard key";

    /// The headers of the columns of its shards.
    pub mod columns {
        /// Shard.
        pub const SHARD: &str = "Shard";
        /// Chunks.
        pub const CHUNKS: &str = "Chunks";
        /// Data.
        pub const DATA: &str = "Data";
        /// Documents.
        pub const DOCUMENTS: &str = "Documents";
        /// Share.
        pub const SHARE: &str = "Share";
    }

    /// Zones.
    pub const ZONES: &str = "Zones";
    /// `{ a: 1 } → { a: 10 }`.
    #[must_use]
    pub fn zone_range(min: &str, max: &str) -> String {
        format!("{min} → {max}")
    }
    /// `on shard01, shard02`.
    #[must_use]
    pub fn on_shards(shards: &str) -> String {
        format!("on {shards}")
    }
    /// A zone without shards.
    pub const NO_SHARD_IN_ZONE: &str = "no shard in this zone";
    /// A collection without zone ranges.
    pub const NO_ZONE_RANGES: &str = "No zone ranges for this collection.";
}

/// The table of the recent events.
pub mod events {
    /// Its title.
    pub const TITLE: &str = "Recent events";
    /// The placeholder of the filter.
    pub const FILTER: &str = "Database or collection (shop, shop.orders)";
    /// The label of the scope's choice.
    pub const SHOW: &str = "Show";

    /// The scopes.
    pub mod scopes {
        /// Migrations, splits, balancer.
        pub const BALANCER: &str = "Migrations, splits, balancer";
        /// Every event.
        pub const EVERY: &str = "Every event";
    }

    /// `the 50 most recent, newest first`.
    #[must_use]
    pub fn count(count: &str) -> String {
        format!("the {count} most recent, newest first")
    }
    /// `2 with errors`.
    #[must_use]
    pub fn with_errors(count: &str) -> String {
        format!("{count} with errors")
    }

    /// The headers of its columns.
    pub mod columns {
        /// Time.
        pub const TIME: &str = "Time";
        /// Event.
        pub const EVENT: &str = "Event";
        /// Namespace.
        pub const NAMESPACE: &str = "Namespace";
        /// Shard.
        pub const SHARD: &str = "Shard";
        /// Details.
        pub const DETAILS: &str = "Details";
    }

    /// No events.
    pub const EMPTY: &str = "No events recorded.";
    /// No event for the filter's namespace.
    pub const NOTHING_FOR_NAMESPACE: &str = "No event for this namespace.";
    /// `1,204 documents copied`.
    #[must_use]
    pub fn documents_copied(count: &str) -> String {
        format!("{count} documents copied")
    }
    /// `at { a: 5 }`.
    #[must_use]
    pub fn at(point: &str) -> String {
        format!("at {point}")
    }
    /// `2 of 3`.
    #[must_use]
    pub fn of(number: &str, of: &str) -> String {
        format!("{number} of {of}")
    }
    /// `120 ms`.
    #[must_use]
    pub fn milliseconds(count: &str) -> String {
        format!("{count} ms")
    }
    /// One chunk moved.
    pub const CHUNK_MOVED: &str = "chunk moved";
    /// Chunks moved.
    pub const CHUNKS_MOVED: &str = "chunks moved";
    /// One candidate.
    pub const CANDIDATE: &str = "candidate";
    /// Candidates.
    pub const CANDIDATES: &str = "candidates";
    /// `orders: …`.
    #[must_use]
    pub fn failed(collection: &str, message: &str) -> String {
        format!("{collection}: {message}")
    }
}

/// The balance of a collection (`monitor.balance`).
pub mod balance {
    /// Balanced.
    pub const BALANCED: &str = "balanced";
    /// The tooltip of a compliant collection.
    pub const COMPLIANT: &str = "balancerCollectionStatus: compliant";

    /// The words of the violations of `balancerCollectionStatus`, by their names.
    #[must_use]
    pub fn violation_name(violation: &str) -> Option<&'static str> {
        match violation {
            "chunksImbalance" => Some("uneven chunks"),
            "zoneViolation" => Some("zone violation"),
            "draining" => Some("draining"),
            "defragmentingChunks" => Some("defragmenting"),
            _ => None,
        }
    }

    /// Not balanced.
    pub const NOT_BALANCED: &str = "not balanced";
    /// The tooltip of a violation.
    #[must_use]
    pub fn violation(violation: &str) -> String {
        format!("balancerCollectionStatus: {violation}: the balancer has chunks of this collection to move or merge")
    }
    /// Uneven.
    pub const UNEVEN: &str = "uneven";
    /// `The largest shard holds 70% of the data`.
    #[must_use]
    pub fn largest_holds(percent: &str) -> String {
        format!("The largest shard holds {percent}% of the data")
    }
}

/// The parts of the section that are read, as an error line names them.
pub mod parts {
    /// The shards.
    pub const SHARDS: &str = "shards (listShards)";
    /// The balancer.
    pub const BALANCER: &str = "balancer (balancerStatus)";
    /// The settings.
    pub const SETTINGS: &str = "settings (config.settings)";
    /// The sharded collections.
    pub const COLLECTIONS: &str = "sharded collections (config.collections)";
    /// The chunks.
    pub const CHUNKS: &str = "chunks (config.chunks)";
    /// The zones.
    pub const ZONES: &str = "zones (config.tags)";
    /// The migrations.
    pub const MIGRATIONS: &str = "migrations (config.changelog)";
    /// The data per shard.
    pub const DATA: &str = "data per shard ($shardedDataDistribution, $collStats)";
    /// The verdicts of the balancer.
    pub const VERDICTS: &str = "balancer status of the collections (balancerCollectionStatus, clusterManager role)";
}

/// Before the parts that could not be read.
pub const NOT_EVERYTHING: &str = "Not everything could be read (the cluster’s state needs the clusterMonitor role, the balancer status of each collection clusterManager):";

/// `db1:27017 is a standalone server: …`.
#[must_use]
pub fn standalone(server: &str) -> String {
    format!("{server} is a standalone server: it is not part of a sharded cluster.")
}

/// `db1:27017 is a replica set member, not a mongos: …`.
#[must_use]
pub fn replica_set(server: &str) -> String {
    format!("{server} is a replica set member, not a mongos: it is not part of a sharded cluster.")
}

/// `db1:27017 is a member of the shard shard01 of a sharded cluster (…): …`.
#[must_use]
pub fn shard_member(server: &str, shard: &str, config_servers: &str) -> String {
    format!(
        "{server} is a member of the shard {shard} of a sharded cluster (config servers {config_servers}): connect to a mongos to see the whole cluster."
    )
}

/// `cfg1:27019 is a config server of a sharded cluster: …`.
#[must_use]
pub fn config_server(server: &str) -> String {
    format!(
        "{server} is a config server of a sharded cluster: connect to a mongos to see the shards, the sharded collections and the balancer."
    )
}

/// The server when its name is not known.
pub const THIS_SERVER: &str = "This server";

/// The texts of `monitor.set-balancer`.
pub mod set_balancer {
    /// The title of stopping.
    pub const STOP_TITLE: &str = "Stop the balancer";
    /// The title of starting.
    pub const START_TITLE: &str = "Start the balancer";
    /// The question of stopping.
    pub const STOP_QUESTION: &str = "Stop the balancer?";
    /// The warning of stopping.
    pub const STOP_WARNING: &str = "No more chunks are moved between the shards until it is started again: the data can become uneven and ranges can stay on shards outside their zone. A migration in progress is completed first (balancerStop waits for it).";
    /// The button of stopping.
    pub const STOP_BUTTON: &str = "Stop balancer";
    /// The question of starting.
    pub const START_QUESTION: &str = "Start the balancer?";
    /// The warning of starting.
    pub const START_WARNING: &str = "The balancer moves chunks between the shards to even out the data and to respect the zones (within its active window, if one is set). Migrations load the shards involved.";
    /// The button of starting.
    pub const START_BUTTON: &str = "Start balancer";
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "It changes a setting of the cluster: the other button puts it back; the chunks already moved stay where they are.";
    /// After stopping.
    pub const STOPPED: &str = "The balancer is stopped.";
    /// After starting.
    pub const STARTED: &str = "The balancer is started.";
    /// The refusal off a mongos.
    pub const UNSUPPORTED: &str = "The balancer can be stopped or started only through a mongos.";
}

/// The texts of `monitor.set-collection-balancing`.
pub mod set_collection_balancing {
    /// `Disable balancing for shop.orders`.
    #[must_use]
    pub fn disable_title(namespace: &str) -> String {
        format!("Disable balancing for {namespace}")
    }
    /// `Enable balancing for shop.orders`.
    #[must_use]
    pub fn enable_title(namespace: &str) -> String {
        format!("Enable balancing for {namespace}")
    }
    /// `Disable balancing for shop.orders?`.
    #[must_use]
    pub fn disable_question(namespace: &str) -> String {
        format!("Disable balancing for {namespace}?")
    }
    /// The warning of disabling.
    pub const DISABLE_WARNING: &str = "The balancer no longer moves the chunks of this collection (a migration in progress is completed): its data can become uneven across the shards.";
    /// The button of disabling.
    pub const DISABLE_BUTTON: &str = "Disable balancing";
    /// `Enable balancing for shop.orders?`.
    #[must_use]
    pub fn enable_question(namespace: &str) -> String {
        format!("Enable balancing for {namespace}?")
    }
    /// The warning of enabling.
    pub const ENABLE_WARNING: &str = "The balancer can move the chunks of this collection again.";
    /// The button of enabling.
    pub const ENABLE_BUTTON: &str = "Enable balancing";
    /// Which of the two ways runs.
    #[must_use]
    pub fn which_way(first: &str, second: &str) -> String {
        format!("A server that knows enableBalancing runs {first}; an older one runs {second} instead.")
    }
    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "It changes a setting of the cluster: the other button puts it back.";
    /// `Balancing disabled for shop.orders (configureCollectionBalancing).`.
    #[must_use]
    pub fn disabled(namespace: &str, way: &str) -> String {
        format!("Balancing disabled for {namespace} ({way}).")
    }
    /// `Balancing enabled for shop.orders (configureCollectionBalancing).`.
    #[must_use]
    pub fn enabled(namespace: &str, way: &str) -> String {
        format!("Balancing enabled for {namespace} ({way}).")
    }
    /// The way by the command.
    pub const BY_COMMAND: &str = "configureCollectionBalancing";
    /// The way by the document.
    pub const BY_DOCUMENT: &str = "config.collections (noBalance)";
    /// `shop.users is not a sharded collection.`.
    #[must_use]
    pub fn not_sharded(namespace: &str) -> String {
        format!("{namespace} is not a sharded collection.")
    }
    /// The refusal off a mongos.
    pub const UNSUPPORTED: &str = "The balancing of a collection can be set only through a mongos.";
}
