//! Ported from `src/features/command.ts`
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
