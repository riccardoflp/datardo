//! Ported from `src/features/backup/commands.ts`
//! The commands of the backup area, each on the Commands line of its card (R2.3).

use super::text::{create_text, restore_text};
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("backup.create", create_text::COMMAND, None), command("backup.restore", restore_text::COMMAND, None)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_back_up_and_restore_from_backup() {
        let listed: Vec<(String, String)> = commands().into_iter().map(|each| (each.id, each.title)).collect();
        assert_eq!(
            listed,
            vec![
                ("backup.create".to_owned(), "Back up…".to_owned()),
                ("backup.restore".to_owned(), "Restore from backup…".to_owned()),
            ]
        );
    }
}
