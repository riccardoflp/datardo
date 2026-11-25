//! Ported from `src/features/mcp/types.ts`
//! What the features of the MCP area share: how a tool is declared (its name, its title, its description, the schema
//! of its arguments, whether it returns data), how a call of a tool is carried out without a single side effect in this
//! area, and the app actions the main process answers for the tools.
//!
//! A tool is pure: it is called with the replies of the rounds it already asked for, and says what it needs next (`send`
//! requests to an engine, ask the main process an `app` action) or ends (`answer` with its text, `fail` with a sentence
//! for the model). The application calls it again with each round's replies until it ends.

use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::Record;
use serde::{Deserialize, Serialize};

/// The cards whose tools the server offers, one group of tools each.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum ToolGroup {
    #[serde(rename = "mcp.data-tools")]
    DataTools,
    #[serde(rename = "mcp.debugging-tools")]
    DebuggingTools,
    #[serde(rename = "mcp.performance-tools")]
    PerformanceTools,
    #[serde(rename = "mcp.deployment-tools")]
    DeploymentTools,
    #[serde(rename = "mcp.data-model-tools")]
    DataModelTools,
    #[serde(rename = "mcp.redis-key-tools")]
    RedisKeyTools,
    #[serde(rename = "mcp.redis-server-tools")]
    RedisServerTools,
    #[serde(rename = "mcp.tab-tools")]
    TabTools,
}

/// The JSON type of one argument of a tool.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum PropertyType {
    String,
    Integer,
    Number,
    Boolean,
    Array,
}

/// The type of the items of an array argument: always `string`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ItemsType {
    String,
}

/// The schema of the items of an array argument.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ItemsSchema {
    /// Always `string`.
    #[serde(rename = "type")]
    pub kind: ItemsType,
    /// The values allowed.
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Vec<String>>,
}

/// The JSON Schema of one argument of a tool, as `tools/list` gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PropertySchema {
    /// Its type.
    #[serde(rename = "type")]
    pub kind: PropertyType,
    /// What it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The lowest value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<Json>,
    /// The highest value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<Json>,
    /// The value when it is not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Json>,
    /// The values allowed.
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Vec<Json>>,
    /// The schema of its items, for an array.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<ItemsSchema>,
}

/// The type of the arguments of a tool: always `object`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ObjectType {
    Object,
}

/// The JSON Schema of the arguments of a tool: an object, with its required keys.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSchema {
    /// Always `object`.
    #[serde(rename = "type")]
    pub kind: ObjectType,
    /// Its arguments, in their order.
    pub properties: Record<PropertySchema>,
    /// The keys that must be given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<Vec<String>>,
    /// Always false: no other argument is read.
    pub additional_properties: bool,
}

/// A tool as the server declares it (`mcp.protocol`, `tools/list`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    /// Its name: `find_documents`.
    pub name: String,
    /// Its title.
    pub title: String,
    /// What it does, for the model.
    pub description: String,
    /// The schema of its arguments.
    pub input_schema: InputSchema,
    /// Whether it returns documents, field values or values of keys: offered only with `datardo.mcp.readData`.
    pub reads_data: bool,
    /// The card that describes it.
    pub group: ToolGroup,
}

/// The arguments of a call, as the client sent them: anything, checked by `mcp.arguments`.
pub type ToolArguments = JsonObject;

/// A call of a tool, with the replies of the rounds it already asked for, in order.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    /// The name of the tool.
    pub tool: String,
    /// Its arguments.
    pub arguments: ToolArguments,
    /// The replies of each round, in the order of its requests; a failed request is `{ kind: 'error', message }`.
    pub rounds: Vec<Vec<Json>>,
}

/// What a tool needs next, or how it ended.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ToolStep {
    /// Requests to engines.
    Send {
        /// The requests, in order.
        requests: Vec<ConnectionRequest>,
    },
    /// An app action of the main process.
    App {
        /// The action.
        action: String,
        /// Its arguments.
        args: Json,
    },
    /// The text the model reads.
    Answer {
        /// The text.
        text: String,
    },
    /// A sentence the model can act on, as an error.
    Fail {
        /// The sentence.
        message: String,
    },
}

/// How a call ended: the text the model reads, and whether it is an error (`isError: true`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ToolEnd {
    /// The text the model reads.
    Answer {
        /// The text.
        text: String,
    },
    /// A sentence the model can act on, as an error.
    Fail {
        /// The sentence.
        message: String,
    },
}

impl From<ToolEnd> for ToolStep {
    fn from(end: ToolEnd) -> Self {
        match end {
            ToolEnd::Answer { text } => Self::Answer { text },
            ToolEnd::Fail { message } => Self::Fail { message },
        }
    }
}

/// The names of the app actions the main process answers for the tools.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct McpActions {
    /// `{ connection }`: connects it as opening it in the window would, without any dialog; replies `"connected"`,
    /// or `"needs-the-user"` when only the user can answer (an SSH host key, a password not saved).
    pub connect: &'static str,
    /// `{ connection?, database?, collection?, limit }`: the operations of the undo history, newest first.
    pub undo_history: &'static str,
    /// `{ id, limit }`: what one operation kept.
    pub undo_write: &'static str,
    /// `{ intent }`: starts the intent (`tab.open` or a page's feature) and replies `{ hidden }`, true when the window
    /// is hidden in the tray.
    pub open_tab: &'static str,
    /// `{ from }`: the first port from `from`, up to 50 further, that nothing listens on, or `null`.
    pub free_port: &'static str,
}

/// The app actions the main process answers for the tools; `saved-query.list` too, as `saved-query.list` reads them.
pub const MCP_ACTIONS: McpActions = McpActions {
    connect: "mcp.connect",
    undo_history: "mcp.undo-history",
    undo_write: "mcp.undo-write",
    open_tab: "mcp.open-tab",
    free_port: "mcp.free-port",
};

/// The reply of a request that failed, as the main process gives it in place of the reply (`kind: "error"`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "error", rename_all = "camelCase")]
pub struct FailedReply {
    /// The server's message, without secrets.
    pub message: String,
    /// The server's code, when it gave one: MongoDB's `13` (Unauthorized); a number or a text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Json>,
    /// The name of the server's code, `ConversionFailure`: given only by a MongoDB server's own answer to a command, so
    /// that a failure of the network or of a time limit of Datardo's is told from an error of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_name: Option<String>,
}

/// The reply of a request to Redis that got no answer within the time limit (`mcp.output-limits`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "timed-out")]
pub struct TimedOutReply {}

/// Whether a reply is a failure of its request, and not a reply.
#[must_use]
pub fn is_failed(reply: &Json) -> bool {
    reply.as_object().is_some_and(|record| {
        record.get("kind").and_then(Json::as_str) == Some("error") && record.get("message").is_some_and(Json::is_string)
    })
}

/// The failure a reply is, when it is one.
#[must_use]
pub fn failed_reply(reply: &Json) -> Option<FailedReply> {
    let record = reply.as_object()?;
    if !is_failed(reply) {
        return None;
    }
    Some(FailedReply {
        message: record.get("message").and_then(Json::as_str).unwrap_or_default().to_owned(),
        code: record.get("code").filter(|code| code.is_number() || code.is_string()).cloned(),
        code_name: record.get("codeName").and_then(Json::as_str).map(str::to_owned),
    })
}

/// Whether a reply says that Redis did not answer in time.
#[must_use]
pub fn is_timed_out(reply: &Json) -> bool {
    reply.as_object().is_some_and(|record| record.get("kind").and_then(Json::as_str) == Some("timed-out"))
}

/// The settings the area reads, as numbers and switches.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSettings {
    /// `datardo.mcp.enabled`.
    pub enabled: bool,
    /// `datardo.mcp.port`.
    pub port: u32,
    /// `datardo.mcp.readData`.
    pub read_data: bool,
}

/// The default port (Datardo's choice, so that Mongoster's server on 37017 can run beside it).
pub const DEFAULT_PORT: u32 = 37018;

/// The lowest port the server may use.
pub const LOWEST_PORT: u32 = 1024;

/// The highest port.
pub const HIGHEST_PORT: u32 = 65535;

/// The path of the server.
pub const MCP_PATH: &str = "/mcp";

/// The address the AI clients are given: `http://127.0.0.1:37018/mcp`.
#[must_use]
pub fn server_url(port: u32) -> String {
    format!("http://127.0.0.1:{port}{MCP_PATH}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tells_a_failed_reply_and_a_timed_out_one() {
        let failed = json!({ "kind": "error", "message": "no", "code": 13, "codeName": "Unauthorized" });
        assert!(is_failed(&failed));
        assert_eq!(serde_json::to_value(failed_reply(&failed)).unwrap(), failed);
        assert!(!is_failed(&json!({ "kind": "error" })));
        assert!(is_timed_out(&json!({ "kind": "timed-out" })));
        assert_eq!(serde_json::to_value(TimedOutReply {}).unwrap(), json!({ "kind": "timed-out" }));
        assert_eq!(server_url(DEFAULT_PORT), "http://127.0.0.1:37018/mcp");
    }
}
