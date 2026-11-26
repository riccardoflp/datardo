//! Ported from `src/features/server/commands.ts`
//! The commands of the Server area, each on the Commands line of its card (R2.3), with the title Go to shows.
//! `server.slow-log` and `server.show:slow-log` both open the page on its Slow log section, as their cards say; both
//! cards title it **Server: Slow log**, and Go to lists no two commands with one title, so `server.slow-log` is titled
//! **Slow log** (Q73).

use super::text;
use super::types::ServerSection;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    let section = |section: ServerSection| text::commands::section(text::section(section));
    vec![
        command("server.show", text::commands::SHOW, None),
        command("server.show:overview", &section(ServerSection::Overview), None),
        command("server.show:clients", &section(ServerSection::Clients), None),
        command("server.show:slow-log", &section(ServerSection::SlowLog), None),
        command("server.show:memory", &section(ServerSection::Memory), None),
        command("server.show:replication", &section(ServerSection::Replication), None),
        command("server.show:configuration", &section(ServerSection::Configuration), None),
        command("server.slow-log", text::section(ServerSection::SlowLog), None),
        command("server.slow-log-reset", text::commands::SLOW_LOG_RESET, None),
        command("server.largest-keys", text::commands::LARGEST_KEYS, None),
    ]
}
