//! Ported from `src/features/codegen/commands.ts`
//! The commands of the codegen area, each on the Commands line of its card (R2.3), and whether each is offered now.

use super::show::CODE_SECTION;
use super::text;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![command("codegen.show", text::commands::SHOW, None), command("codegen.copy", text::commands::COPY, None)]
}

/// Whether a command of this area is offered now, as the **Offered when** of its card says: **Code** on a collection
/// tab, of a collection or of a view; **Copy code** while its Code section is shown (the window also asks for code
/// shown, not *Invalid query:*, before it offers it).
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let Some(active) = active_tab_of(&state.tabs) else {
        return false;
    };
    if !matches!(active.shows, TabShows::Collection { .. }) {
        return false;
    }
    id == "codegen.show" || active.section.as_deref() == Some(CODE_SECTION)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::ids::{ConnectionId, TabId};
    use datardo_shared::json::to_json;
    use datardo_shared::state::initial_state;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;

    fn state_on(shows: TabShows, section: Option<&str>) -> AppState {
        let tab = Tab {
            id: TabId::from("t1"),
            shows,
            section: section.map(str::to_owned),
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        };
        let mut state = initial_state();
        state.tabs.active = Some(tab.id.clone());
        state.tabs.tabs = vec![tab];
        state
    }

    fn orders() -> TabShows {
        TabShows::Collection {
            connection: ConnectionId::from("c-local"),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            view: None,
        }
    }

    #[test]
    fn lists_code_and_copy_code() {
        assert_eq!(
            to_json(&commands()),
            json!([{ "id": "codegen.show", "title": "Code" }, { "id": "codegen.copy", "title": "Copy code" }])
        );
    }

    #[test]
    fn offers_code_on_a_collection_tab_and_copy_code_while_its_code_section_is_shown() {
        assert!(!is_offered(&initial_state(), "codegen.show"));
        let documents = state_on(orders(), Some("documents"));
        assert!(is_offered(&documents, "codegen.show"));
        assert!(!is_offered(&documents, "codegen.copy"));
        assert!(is_offered(&state_on(orders(), Some("code")), "codegen.copy"));
        let console = state_on(TabShows::Console { connection: ConnectionId::from("c-cache") }, Some("code"));
        assert!(!is_offered(&console, "codegen.show"));
    }
}
