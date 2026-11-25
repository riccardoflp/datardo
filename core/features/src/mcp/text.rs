//! Ported from `src/features/mcp/text.ts`
//! The words of the MCP server's area, as the cards write them: the setup's entries, the dialog of the port, the
//! notifications, the tooltips of the top bar, the server's instructions to the AI.

/// The instructions of `initialize`, naming only the tools offered: `names` writes those of a list that are offered,
/// joined by commas.
pub fn instructions(names: impl Fn(&[&str]) -> String) -> String {
    [
        "Datardo is the database client open on the user's computer. Its tools read the MongoDB and Redis connections the user saved there and never write to a database.".to_owned(),
        "Start with list_connections: each connection says its engine.".to_owned(),
        format!(
            "MongoDB, to explore and read: {}; for quick questions: {}.",
            names(&["list_databases", "list_collections", "describe_collection", "find_documents", "aggregate"]),
            names(&["count_documents", "distinct_values", "describe_relations", "collection_options", "list_saved_queries"])
        ),
        format!(
            "To follow what an application writes: {}. datardo_writes and datardo_write_details are the writes made from Datardo.",
            names(&["watch_changes", "write_history", "datardo_writes", "datardo_write_details", "redis_oplog_status"])
        ),
        format!(
            "To find what makes a database slow: {}. The deployment: {}.",
            names(&["explain_query", "slow_queries", "current_operations", "index_advice", "collection_stats"]),
            names(&["server_status", "database_stats", "replica_set_status", "sharding_status"])
        ),
        format!(
            "Redis: {}; the server: {}.",
            names(&["redis_scan_keys", "redis_key_details", "redis_read_value"]),
            names(&["redis_server_info", "redis_slow_log", "redis_clients", "redis_memory"])
        ),
        "Filters, sorts, projections and pipelines are in mongosh syntax: ObjectId(\"…\"), ISODate(\"…\"), /re/i.".to_owned(),
        format!(
            "The tools whose name starts with open_ or redis_open_ show the results to the user in a tab of Datardo: {}.",
            names(&[
                "open_query",
                "open_aggregation",
                "open_explain",
                "open_search",
                "open_watch",
                "open_monitor",
                "open_history",
                "redis_open_keys",
                "redis_open_key",
                "redis_open_server"
            ])
        ),
    ]
    .join("\n")
}

/// The words of the server's start and stop.
pub mod server {
    /// The title of the plan that starts the server.
    #[must_use]
    pub fn start_title(url: &str) -> String {
        format!("start the MCP server on {url}")
    }
    /// The title of the plan that stops it.
    pub const STOP_TITLE: &str = "stop the MCP server";
    /// Why it cannot be undone.
    pub const NOTHING_TO_UNDO: &str = "Nothing to undo: turning datardo.mcp.enabled off stops the server.";
    /// The port is taken.
    #[must_use]
    pub fn taken(port: u32) -> String {
        format!("Port {port} is used by another program.")
    }
    /// The warning of a server that does not run.
    #[must_use]
    pub fn warning(why: &str) -> String {
        format!("Datardo's MCP server is not running. {why}")
    }
    /// The button of the warning.
    pub const CHANGE_PORT: &str = "Change port";
}

/// The words of a new access token.
pub mod token {
    /// The title of the plan.
    pub const TITLE: &str = "store a new access token of the MCP server";
    /// Why it cannot be undone.
    pub const CANNOT: &str =
        "Cannot be undone: the old token is gone. The clients work again once the configuration is copied again.";
    /// The notification.
    pub const NOTIFICATION: &str = "Datardo's MCP server has a new access token: copy the configuration again.";
}

/// The words of the setup (`mcp.setup`).
pub mod setup {
    /// The title: `Datardo MCP server · Off`.
    #[must_use]
    pub fn title(status: &str) -> String {
        format!("Datardo MCP server · {status}")
    }
    /// The line under it.
    pub const LINE: &str = "Copy the configuration for your AI assistant.";
    /// Its button.
    pub const BUTTON: &str = "Choose";
    /// The status of a running server.
    #[must_use]
    pub fn running(url: &str) -> String {
        format!("Running on {url}")
    }
    /// The status of a server turned off.
    pub const OFF: &str = "Off";
    /// The status of a server that does not run.
    #[must_use]
    pub fn not_running(why: &str) -> String {
        format!("Not running: {why}")
    }
    /// The status of a server starting.
    pub const STARTING: &str = "starting";
    /// The entry that turns it on.
    pub const TURN_ON: &str = "Turn the server on";
    /// The entry that turns it off.
    pub const TURN_OFF: &str = "Turn the server off";
    /// The entry of Claude Code.
    pub const CLAUDE: &str = "Copy the command for Claude Code";
    /// The entry of the JSON configuration.
    pub const JSON: &str = "Copy the JSON configuration";
    /// The line under it.
    pub const JSON_LINE: &str =
        "For the mcpServers of .mcp.json, Cursor, Windsurf and other clients that support HTTP servers";
    /// The entry of the log.
    pub const LOG: &str = "Show the log";
    /// The line under it.
    pub const LOG_LINE: &str = "The tools the AI called";
    /// The entry of the port.
    pub const PORT: &str = "Change the port…";
    /// The line under it.
    #[must_use]
    pub fn port_line(port: u32) -> String {
        format!("Now {port}. The configured clients need the new address")
    }
    /// The entry of a new token.
    pub const TOKEN: &str = "Generate a new access token";
    /// The line under it.
    pub const TOKEN_LINE: &str = "The configured clients stop working until they get the new one";
    /// The step that copies.
    pub const COPY_STEP: &str = "copy to the clipboard";
    /// The notification of a copy.
    pub const COPIED: &str = "Copied. It contains the access token of the MCP server: keep it private.";
    /// What stands for the token where it is hidden.
    pub const HIDDEN_TOKEN: &str = "…";
    /// Why it cannot be undone.
    pub const NOTHING_TO_UNDO: &str = "Nothing to undo.";
}

/// The words of the dialog of the port (`mcp.change-port`).
pub mod port {
    /// Its title.
    pub const TITLE: &str = "Port of Datardo's MCP server";
    /// The line under it.
    #[must_use]
    pub fn line(now: &str) -> String {
        format!("On 127.0.0.1, now {now}. The AI clients you configured need the new address afterwards.")
    }
    /// A port that is taken.
    #[must_use]
    pub fn taken(port: u32) -> String {
        format!("{port} (taken)")
    }
    /// The label of the field.
    pub const LABEL: &str = "Port";
    /// The button.
    pub const BUTTON: &str = "Change port";
    /// The rule of the field.
    pub const RULE: &str = "A number from 1024 to 65535";
    /// The notification once the port moved.
    #[must_use]
    pub fn moved(to: u32, from: u32) -> String {
        format!(
            "Datardo's MCP server now listens on port {to}. Give the new address to the AI clients configured with port {from}."
        )
    }
    /// The button of the notification.
    pub const COPY: &str = "Copy configuration…";
    /// Why it cannot be undone.
    pub const CANNOT: &str = "Run it again with the old port.";
}

/// The words of the top bar (`mcp.status`).
pub mod status {
    /// The label.
    pub const LABEL: &str = "MCP";
    /// The tooltip of a server turned off.
    pub const OFF: &str = "MCP server: off. Click to set it up.";
    /// The tooltip of a running server.
    #[must_use]
    pub fn running(url: &str) -> String {
        format!("MCP server: running on {url}")
    }
    /// The tooltip of a server starting.
    pub const STARTING: &str = "MCP server: starting";
    /// The tooltip of a server that does not run.
    #[must_use]
    pub fn not_running(why: &str) -> String {
        format!("MCP server: not running. {why}")
    }
}

/// The commands of the area.
pub mod commands {
    /// `mcp.setup`.
    pub const SETUP: &str = "Set up the MCP server for AI assistants…";
    /// `mcp.access-token`.
    pub const TOKEN: &str = "Generate a new MCP access token";
    /// `mcp.change-port`.
    pub const PORT: &str = "Change MCP server port…";
}
