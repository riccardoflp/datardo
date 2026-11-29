//! Ported from `src/features/connection/commands.ts`
//! The commands of the connection area, each on the Commands line of its card (R2.3), with the title Go to shows.

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("connection.add", "Add connection", None),
        command("connection.add:mongodb", "Add MongoDB connection", None),
        command("connection.add:redis", "Add Redis connection", None),
        command("connection.edit", "Edit connection…", None),
        command("connection.duplicate", "Duplicate connection", None),
        command("connection.copy", "Copy a connection", None),
        command("connection.cut", "Cut a connection", None),
        command("connection.paste", "Paste a connection as a second connection", None),
        command("connection.copy-string", "Copy connection string", None),
        command("connection.connect", "Connect", None),
        command("connection.disconnect", "Disconnect", None),
        command("connection.reconnect", "Reconnect", None),
        command("connection.overview", "Overview", None),
        command("connection.read-only", "Make read-only", None),
        command("connection.allow-changes", "Allow changes", None),
        command("connection.move-to-folder", "Move to folder…", None),
        command("connection.set-color", "Set color…", None),
        command("connection.link-redis", "Link a Redis connection…", None),
        command("connection.unlink-redis", "Unlink the Redis connection", None),
        command("connection.import", "Import connections…", None),
        command("connection.export", "Export connections…", None),
        command("connection.remove", "Remove connection", None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_twenty_two_commands_with_add_first_and_remove_last() {
        let listed = commands();
        assert_eq!(listed.len(), 22);
        assert_eq!(listed.first().map(|each| each.title.as_str()), Some("Add connection"));
        assert_eq!(listed.last().map(|each| each.id.as_str()), Some("connection.remove"));
        assert!(listed.iter().all(|each| each.key.is_none()));
    }
}
