//! Ported from `src/features/value/commands.ts`
//! The commands of the value area, each on the Commands line of its card (R2.3), with the title Go to shows. The cards
//! that name no title in Go to have the title of their action. Their keys belong to the key tab and to the editor that
//! has the focus, which bind them: `F5` is the key of **Refresh keys** (`key.refresh`), which a key tab carries out as
//! `value.refresh`, and `Ctrl+S` is the string editor's.

use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("value.refresh", "Refresh value", None),
        // `table.copy-value` is **Copy value** in Go to too, and no two commands have one title (palette.commands; Q75).
        command("value.copy", "Copy Redis value", None),
        command("value.save-string", "Save value", None),
        command("value.add-field", "Add field…", None),
        command("value.edit-field", "Edit field", None),
        command("value.rename-field", "Rename hash field…", None),
        command("value.remove-fields", "Remove fields…", None),
        command("value.push-element", "Push element…", None),
        command("value.edit-element", "Edit element", None),
        command("value.remove-elements", "Remove elements…", None),
        command("value.trim-list", "Trim list…", None),
        command("value.add-member", "Add member…", None),
        command("value.remove-members", "Remove members…", None),
        // The cards of sorted sets name their commands as those of sets, and Go to keeps one row a title (Q89).
        command("value.add-scored-member", "Add scored member…", None),
        command("value.change-score", "Change score", None),
        command("value.remove-scored-members", "Remove scored members…", None),
        command("value.add-entry", "Add entry…", None),
        command("value.delete-entries", "Delete entries…", None),
        command("value.trim-stream", "Trim stream…", None),
    ]
}
