//! Ported from `src/features/user/commands.ts`
//! The commands of the user area, each on the Commands line of its card (R2.3), which `src/features/commands.ts`
//! gathers, and whether each is offered now. Those that act on a user or a role act on the selected row of the Users
//! and roles page, or on what the inspector shows: they are offered while that page is the active tab.

use crate::command::{Command, command};
use crate::user::text;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabShows, active_tab_of, tab_connection_of};

/// The commands of the user area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("user.show", text::commands::SHOW, None),
        command("user.create", text::commands::CREATE, None),
        command("user.change-password", text::commands::CHANGE_PASSWORD, None),
        command("user.grant-role", text::commands::GRANT_ROLE, None),
        command("user.revoke-role", text::commands::REVOKE_ROLE, None),
        command("user.delete", text::commands::DELETE, None),
        command("user.create-role", text::commands::CREATE_ROLE, None),
        command("user.edit-role", text::commands::EDIT_ROLE, None),
        command("user.delete-role", text::commands::DELETE_ROLE, None),
    ]
}

/// The connection of the active tab, or the current one, as saved.
fn connection_now(state: &AppState) -> Option<&ConnectionView> {
    let id = active_tab_of(&state.tabs).and_then(tab_connection_of).or(state.nav.current.as_ref())?;
    saved_connection(&state.connections, id)
}

/// Whether the active tab is the Users and roles page (`user.show`), whose page is named `users`.
#[must_use]
pub fn is_users_page_active(state: &AppState) -> bool {
    matches!(active_tab_of(&state.tabs).map(|tab| &tab.shows), Some(TabShows::Page { page, .. }) if page == "users")
}

/// Whether a command of this area is offered now, as the **Offered when** of its card says, for Go to and its key: the
/// page on a MongoDB connection; a write on a connection that is not read-only, and on the page's selection for those
/// that act on a user or a role.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let connection = connection_now(state);
    let mongodb = connection.is_some_and(|connection| connection.saved.engine == EngineName::Mongodb);
    let writable = mongodb && connection.is_some_and(|connection| !connection.saved.read_only);
    match id {
        "user.show" => mongodb,
        "user.create" | "user.create-role" => writable,
        "user.change-password"
        | "user.grant-role"
        | "user.revoke-role"
        | "user.delete"
        | "user.edit-role"
        | "user.delete-role" => writable && is_users_page_active(state),
        _ => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::connection::testing::{redis_connection, state_of};
    use crate::user::testing::{local, production};
    use datardo_shared::ids::TabId;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;

    /// The state with the connection current and, when `page` is given, a tab of that page active.
    fn state_on(connection: ConnectionView, page: Option<&str>) -> AppState {
        let id = connection.saved.id.clone();
        let mut state = state_of(&[connection]);
        state.nav.current = Some(id.clone());
        if let Some(page) = page {
            state.tabs.tabs = vec![Tab {
                id: TabId::from("t1"),
                shows: TabShows::Page {
                    connection: id,
                    title: page.to_owned(),
                    page: page.to_owned(),
                    database: None,
                    of: None,
                },
                section: None,
                memory: None,
                last_active: 1.0,
                loaded: true,
                unsaved: None,
                draft: None,
            }];
            state.tabs.active = Some(TabId::from("t1"));
        }
        state
    }

    const ON_ACTIONS: [&str; 4] = ["user.change-password", "user.grant-role", "user.revoke-role", "user.delete"];
    const ON_ROLES: [&str; 2] = ["user.edit-role", "user.delete-role"];

    mod user_show {
        use super::*;

        #[test]
        fn is_offered_by_go_to_on_a_mongodb_connection_read_only_or_not_and_not_on_redis() {
            assert!(is_offered(&state_on(local(), None), "user.show"));
            assert!(is_offered(&state_on(production(), None), "user.show"));
            assert!(!is_offered(&state_on(redis_connection(&json!({})), None), "user.show"));
        }

        #[test]
        fn offers_the_commands_on_a_user_or_a_role_while_the_page_is_the_active_tab_and_none_on_a_read_only_connection()
        {
            for id in ON_ACTIONS.into_iter().chain(ON_ROLES) {
                assert!(is_offered(&state_on(local(), Some("users")), id), "{id}");
                assert!(!is_offered(&state_on(local(), None), id), "{id}");
                assert!(!is_offered(&state_on(local(), Some("server")), id), "{id}");
                assert!(!is_offered(&state_on(production(), Some("users")), id), "{id}");
            }
        }
    }

    mod user_create {
        use super::*;

        #[test]
        fn is_offered_by_go_to_on_a_connection_that_is_not_read_only() {
            assert!(is_offered(&state_on(local(), None), "user.create"));
            assert!(!is_offered(&state_on(production(), None), "user.create"));
            assert!(!is_offered(&state_on(redis_connection(&json!({})), None), "user.create"));
        }
    }
}
