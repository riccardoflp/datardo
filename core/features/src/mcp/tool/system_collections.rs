//! Ported from `src/features/mcp/tool/system-collections.ts`
//! The collections MongoDB keeps for itself, whose name starts with `system.` (users with their credentials, the
//! profiler's queries with their values, the definitions of views), and the oplog (`oplog.rs`, `oplog.$main` of
//! `local`), which holds every write, those to the `system.*` collections too: no tool reads one the assistant names,
//! as its `collection` (`mcp.arguments`) or as the collection a pipeline joins (`mcp.refuse-write-stages`), whatever
//! `datardo.mcp.readData` says. The tools that need one read it by themselves (`slow_queries` the profiler,
//! `write_history` the oplog). The oplog from Mongoster 0.11.0 (`src/mcp/context.ts › isOplogCollection`).

/// What the refusals say Datardo's MCP server does not read.
pub const SYSTEM_COLLECTIONS_WORDS: &str = "the system.* collections (users, profiler, views…)";

/// Where the refusals of the oplog send the assistant.
pub const OPLOG_TOOLS_WORDS: &str = "write_history and watch_changes give the writes";

/// Whether a collection is one the server keeps for itself.
#[must_use]
pub fn is_system_collection(collection: &str) -> bool {
    collection.starts_with("system.")
}

/// Whether a collection has a name of the oplog in `local`: a replica set's (`oplog.rs`), or the one of the old master
/// and slave setup (`oplog.$main`).
#[must_use]
pub fn is_oplog_collection(collection: &str) -> bool {
    collection == "oplog.rs" || collection == "oplog.$main"
}

/// The sentence of a `system.*` collection given as a tool's `collection`.
#[must_use]
pub fn system_collection_sentence(database: &str, collection: &str) -> String {
    format!(
        "{database}.{collection} is a system collection: Datardo's MCP server doesn't read {SYSTEM_COLLECTIONS_WORDS}."
    )
}

/// The sentence of the oplog given as a tool's `collection`.
#[must_use]
pub fn oplog_sentence(database: &str, collection: &str) -> String {
    format!(
        "{database}.{collection} is the oplog: Datardo's MCP server doesn't read it as a collection ({OPLOG_TOOLS_WORDS})."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_system_collection_and_says_so() {
        assert!(is_system_collection("system.profile"));
        assert!(!is_system_collection("orders"));
        assert_eq!(
            system_collection_sentence("admin", "system.users"),
            "admin.system.users is a system collection: Datardo's MCP server doesn't read the system.* collections (users, profiler, views…)."
        );
    }

    #[test]
    fn tells_the_oplog_and_says_so() {
        assert!(is_oplog_collection("oplog.rs"));
        assert!(is_oplog_collection("oplog.$main"));
        assert!(!is_oplog_collection("oplog"));
        assert!(!is_oplog_collection("oplog.rs.copy"));
        assert_eq!(
            oplog_sentence("local", "oplog.rs"),
            "local.oplog.rs is the oplog: Datardo's MCP server doesn't read it as a collection (write_history and watch_changes give the writes)."
        );
    }
}
