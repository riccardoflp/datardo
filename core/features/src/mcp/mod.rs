//! The MCP server's area: the protocol, the Log, the bounds of the tools, the access token, and what the tools share.

pub mod access_token;
pub mod arguments;
pub mod change_port;
pub mod commands;
pub mod data_model_tools;
pub mod data_tools;
pub mod debugging_tools;
pub mod deployment_tools;
pub mod log;
pub mod output_limits;
pub mod performance_tools;
pub mod protocol;
pub mod read_data;
pub mod redis_key_tools;
pub mod refuse_write_stages;
pub mod server;
pub mod setup;
pub mod text;
pub mod tool;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
