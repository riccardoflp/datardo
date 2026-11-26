//! Ported from `src/features/key/commands.ts`
//! The commands of the keys area, each on the Commands line of its card (R2.3), with the title Go to shows.

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("key.show", "Open keys", None),
        command("key.refresh", "Refresh keys", Some("F5")),
        command("key.open", "Open key…", None),
        command("key.new", "New key…", None),
        command("key.rename", "Rename key…", None),
        command("key.copy", "Copy key to…", None),
        command("key.set-expiry", "Set expiry…", None),
        command("key.persist", "Make key persistent", None),
        command("key.copy-name", "Copy key name", None),
        command("key.delete", "Delete key…", None),
        command("key.delete-selected", "Delete selected keys…", None),
        command("key.delete-by-pattern", "Delete keys by pattern…", None),
        command("key.export", "Export keys…", None),
        command("key.import", "Import keys…", None),
        command("key.switch-database", "Switch database…", None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn lists_the_commands_of_the_keys_area_with_refresh_on_f5() {
        let listed = to_json(&commands());
        assert_eq!(listed.as_array().map(Vec::len), Some(15));
        assert_eq!(listed[1], json!({ "id": "key.refresh", "title": "Refresh keys", "key": "F5" }));
    }
}
