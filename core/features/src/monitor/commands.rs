//! Ported from `src/features/monitor/commands.ts`
//! The commands of the Monitor page, each on the Commands line of its card (R2.3), with the title Go to shows:
//! **Monitor**, and **Monitor: Operations**, **Monitor: Slow queries**, … for each section.

use super::text;
use super::types::MonitorSection;
use crate::command::{Command, command};
use datardo_shared::state::AppState;

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    let section = |section: MonitorSection| text::commands::section(text::section(section));
    vec![
        command("monitor.show", text::commands::SHOW, None),
        command("monitor.show:operations", &section(MonitorSection::Operations), None),
        command("monitor.show:slow-queries", &section(MonitorSection::SlowQueries), None),
        command("monitor.show:stats", &section(MonitorSection::Stats), None),
        command("monitor.show:replication", &section(MonitorSection::Replication), None),
        command("monitor.show:sharding", &section(MonitorSection::Sharding), None),
    ]
}

/// Whether a command of the page is offered now: the page of the current connection, which the engine of the area
/// already makes a MongoDB one (`monitor.show`, "Offered when").
#[must_use]
pub fn is_offered(state: &AppState, _id: &str) -> bool {
    state.nav.current.is_some()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_show {
        use super::super::*;
        use crate::monitor::testing::monitor_state;

        #[test]
        fn has_monitor_and_a_command_per_section_in_go_to() {
            let listed: Vec<(String, String)> =
                commands().into_iter().map(|command| (command.id, command.title)).collect();
            let expected = [
                ("monitor.show", "Monitor"),
                ("monitor.show:operations", "Monitor: Operations"),
                ("monitor.show:slow-queries", "Monitor: Slow queries"),
                ("monitor.show:stats", "Monitor: Stats"),
                ("monitor.show:replication", "Monitor: Replication"),
                ("monitor.show:sharding", "Monitor: Sharding"),
            ]
            .map(|(id, title)| (id.to_owned(), title.to_owned()));
            assert_eq!(listed, expected);
        }

        // Only the offering of the commands: the sections built are those of `monitor.show`'s choices, not ported.
        #[test]
        fn offers_monitor_and_its_five_sections_on_a_connection_and_nothing_without_one() {
            let mut state = monitor_state();
            let ids = [
                "monitor.show",
                "monitor.show:operations",
                "monitor.show:slow-queries",
                "monitor.show:stats",
                "monitor.show:replication",
                "monitor.show:sharding",
            ];
            assert!(ids.iter().all(|id| is_offered(&state, id)));
            state.nav.current = None;
            assert!(!is_offered(&state, "monitor.show"));
        }
    }
}
