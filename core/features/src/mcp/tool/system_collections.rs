//! Ported from `src/features/mcp/tool/system-collections.ts`
//! The collections MongoDB keeps for itself, whose name starts with `system.` (users with their credentials, the
//! profiler's queries with their values, the definitions of views): no tool reads one the assistant names, as its
//! `collection` (`mcp.arguments`) or as the collection a pipeline joins (`mcp.refuse-write-stages`), whatever
//! `datardo.mcp.readData` says. The tools that need one read it by themselves (`slow_queries` the profiler).

/// What the refusals say Datardo's MCP server does not read.
pub const SYSTEM_COLLECTIONS_WORDS: &str = "the system.* collections (users, profiler, views…)";

/// Whether a collection is one the server keeps for itself.
#[must_use]
pub fn is_system_collection(collection: &str) -> bool {
    collection.starts_with("system.")
}

/// The sentence of a `system.*` collection given as a tool's `collection`.
#[must_use]
pub fn system_collection_sentence(database: &str, collection: &str) -> String {
    format!(
        "{database}.{collection} is a system collection: Datardo's MCP server doesn't read {SYSTEM_COLLECTIONS_WORDS}."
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
}
