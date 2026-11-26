//! Redis's console: its sessions, the lines typed, the replies, and the server's commands.

pub mod classify;
pub mod clear;
pub mod clear_history;
pub mod command_docs;
pub mod command_flags;
pub mod connect;
pub mod copy_reply;
pub mod history;
pub mod output;
pub mod parse_line;
pub mod reply;
pub mod run;
pub mod secret_arguments;
pub mod session;
pub mod show;
pub mod stop;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;
