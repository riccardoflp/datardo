//! Ported from `src/features/advisor/commands.ts`
//! The commands of the Index advisor, each on the Commands line of its card (R2.3), with the title Go to shows.

use super::show::ADVISOR_PAGE;
use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("advisor.show", text::commands::SHOW, None),
        command("advisor.turn-on-profiler", text::commands::TURN_ON_PROFILER, None),
    ]
}

/// Whether a command of the advisor is offered now. **Index advisor** opens the page of the current connection, which
/// the engine of the area already makes a MongoDB one. **Turn on the profiler** acts on the database of the active
/// Index advisor tab, on a connection that is not read-only (`advisor.turn-on-profiler`, "Offered when").
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    if id == "advisor.show" {
        return state.nav.current.is_some();
    }
    let Some(TabShows::Page { connection, page, database: Some(_), .. }) =
        active_tab_of(&state.tabs).map(|tab| &tab.shows)
    else {
        return false;
    };
    page == ADVISOR_PAGE && saved_connection(&state.connections, connection).is_some_and(|saved| !saved.saved.read_only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::from_json;
    use crate::monitor::testing::{local, monitor_state, production};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;

    fn with_advisor_tab(connection: &ConnectionView, database: Option<&str>) -> AppState {
        let mut state = monitor_state();
        let mut shows = json!({
            "kind": "page",
            "connection": connection.saved.id,
            "page": "advisor",
            "title": "Index advisor · shop",
        });
        if let (Some(database), Some(fields)) = (database, shows.as_object_mut()) {
            fields.insert("database".to_owned(), json!(database));
        }
        let tab: Tab = from_json(json!({ "id": "t-advisor", "shows": shows, "lastActive": 0, "loaded": true }));
        state.tabs.active = Some(tab.id.clone());
        state.tabs.tabs = vec![tab];
        state
    }

    mod advisor_turn_on_profiler {
        use super::*;

        #[test]
        fn go_to_offers_turn_on_the_profiler_on_an_index_advisor_tab_of_a_database_not_on_a_read_only_connection() {
            assert!(is_offered(&with_advisor_tab(&local(), Some("shop")), "advisor.turn-on-profiler"));
            assert!(!is_offered(&with_advisor_tab(&local(), None), "advisor.turn-on-profiler"));
            assert!(!is_offered(&with_advisor_tab(&production(), Some("shop")), "advisor.turn-on-profiler"));
            assert!(!is_offered(&monitor_state(), "advisor.turn-on-profiler"));
        }
    }

    mod advisor_show {
        use super::*;

        // Of this test, `palette.run-command`'s `intentOf` is not ported yet; whether it is offered is.
        #[test]
        fn go_to_opens_the_index_advisor_of_the_current_connection() {
            assert!(is_offered(&monitor_state(), "advisor.show"));
        }

        #[test]
        fn go_to_has_index_advisor() {
            assert!(commands().iter().any(|each| each.id == "advisor.show" && each.title == "Index advisor"));
        }
    }
}
