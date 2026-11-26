//! Ported from `src/features/chart/commands.ts`
//! The commands of the chart area, each on the Commands line of its card (R2.3), and whether each is offered now.

use super::show::CHART_SECTION;
use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("chart.show", text::commands::SHOW, None),
        command("chart.draw", text::commands::DRAW, None),
        command("chart.save-picture", text::commands::SAVE_PICTURE, None),
    ]
}

/// Whether a command of this area is offered now, as the **Offered when** of its card says: **Chart** on a collection
/// tab, of a collection or of a view; **Draw** and **Save chart as picture…** while its Chart section is shown (the
/// window also asks for a chart drawn before it offers the picture).
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let Some(active) = active_tab_of(&state.tabs) else {
        return false;
    };
    if !matches!(active.shows, TabShows::Collection { .. }) {
        return false;
    }
    id == "chart.show" || active.section.as_deref() == Some(CHART_SECTION)
}

#[cfg(test)]
mod tests {
    mod chart_show {
        use super::super::*;
        use datardo_shared::state::initial_state;
        use datardo_shared::state::tabs::Tab;
        use serde_json::json;

        fn state_with(section: Option<&str>, collection: bool) -> AppState {
            let shows = if collection {
                json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" })
            } else {
                // The TypeScript's `{ kind: 'connection' }` is no kind of tab; a page of the connection is a tab that
                // is not a collection's.
                json!({ "kind": "page", "connection": "c-local", "title": "Local", "page": "server" })
            };
            let mut tab = json!({ "id": "t1", "shows": shows, "lastActive": 0, "loaded": true });
            if let Some(section) = section {
                tab["section"] = json!(section);
            }
            let tab: Tab = serde_json::from_value(tab).unwrap();
            let mut state = initial_state();
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        #[test]
        fn offers_chart_on_a_collection_tab_and_draw_and_save_chart_as_picture_while_its_chart_section_is_shown() {
            let ids: Vec<String> = commands().into_iter().map(|each| each.id).collect();
            assert_eq!(ids, ["chart.show", "chart.draw", "chart.save-picture"]);
            assert!(is_offered(&state_with(None, true), "chart.show"));
            assert!(!is_offered(&state_with(None, true), "chart.draw"));
            assert!(is_offered(&state_with(Some("chart"), true), "chart.draw"));
            assert!(is_offered(&state_with(Some("chart"), true), "chart.save-picture"));
            assert!(!is_offered(&state_with(None, false), "chart.show"));
            assert!(!is_offered(&initial_state(), "chart.show"));
        }
    }
}
