//! The MCP server's area: the protocol, the Log, the bounds of the tools, the access token, and what the tools share.

pub mod access_token;
pub mod log;
pub mod output_limits;
pub mod protocol;
pub mod read_data;
pub mod text;
pub mod tool;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
