//! Ported from `src/features/command.ts`
//! Ported from `src/features/commands.ts`
//! What a command is, and how one is declared: each area declares its own in its `commands` module, and the list of
//! every command gathers them.

use serde::{Deserialize, Serialize};

/// A command as Go to shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Command {
    /// The identifier of the command: its card's, or `area.action:variant`.
    pub id: String,
    /// Its title.
    pub title: String,
    /// The key that starts it, as the cards write it (`Ctrl+K`); `Ctrl` is `Cmd` on macOS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// Declares a command. The identifier is written whole at each call, so that the checks and a search find it.
#[must_use]
pub fn command(id: &str, title: &str, key: Option<&str>) -> Command {
    Command { id: id.to_owned(), title: title.to_owned(), key: key.map(str::to_owned) }
}

/// The commands of every area, in the order Go to lists them when nothing is typed. Each is on the Commands line of
/// exactly one card (R2.3), and is declared by a call to [`command`] with its identifier written whole.
#[must_use]
pub fn commands() -> Vec<Command> {
    [
        crate::window::commands::commands(),
        crate::nav::commands::commands(),
        crate::connection::commands::commands(),
        crate::runner::commands::commands(),
        crate::settings::commands::commands(),
        crate::tab::commands::commands(),
        crate::palette::commands::area_commands(),
        crate::home::commands::commands(),
        crate::tree::commands::commands(),
        crate::undo::commands::commands(),
        crate::query::commands::commands(),
        crate::table::commands::commands(),
        crate::key::commands::commands(),
        crate::aggregate::commands::area_commands(),
        crate::playground::commands::commands(),
        crate::document::commands::commands(),
        crate::server::commands::commands(),
        crate::value::commands::commands(),
        crate::console::commands::commands(),
        crate::saved_query::commands::commands(),
        crate::manage::commands::commands(),
        crate::field::commands::commands(),
        crate::gridfs::commands::area_commands(),
        crate::mcp::commands::commands(),
        crate::transfer::commands::commands(),
        crate::backup::commands::commands(),
        crate::history::commands::commands(),
        crate::watch::commands::commands(),
        crate::pubsub::commands::commands(),
        crate::user::commands::area_commands(),
        crate::index::commands::area_commands(),
        crate::search::commands::area_commands(),
        crate::relation::commands::area_commands(),
        crate::compare::commands::area_commands(),
        crate::structure::commands::area_commands(),
        crate::task::commands::commands(),
        crate::schema::commands::commands(),
        crate::explain::commands::commands(),
        crate::chart::commands::commands(),
        crate::codegen::commands::commands(),
        crate::monitor::commands::commands(),
        crate::advisor::commands::commands(),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn a_command_without_a_key_leaves_it_out() {
        assert_eq!(
            to_json(&command("settings.reset", "Reset all settings…", None)),
            json!({ "id": "settings.reset", "title": "Reset all settings…" })
        );
        assert_eq!(
            to_json(&command("settings.page", "Settings", Some("Ctrl+,"))),
            json!({ "id": "settings.page", "title": "Settings", "key": "Ctrl+," })
        );
    }
}
