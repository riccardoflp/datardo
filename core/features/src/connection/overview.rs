//! Ported from `src/features/connection/overview.ts`
//! Feature: connection.overview — the page of a connection: what it is, how it is reached, and what the server is. It
//! is a page tab of the connection, one per connection. Not connected, it shows the header and **Connection** only, and
//! opening it reads nothing and does not connect. **Databases** joins it with the reads of the tree area (M8).

use super::text::{overview_text as text, plan_text};
use super::types::{app_step, nothing_to_do, target_or_current};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{math_round, to_fixed};
use datardo_shared::state::tabs::TabShows;
use serde_json::json;

/// The page of a connection that is its Overview.
pub const OVERVIEW_PAGE: &str = "overview";

/// What the Overview tab of a connection shows (`tab.same-target`).
#[must_use]
pub fn overview_shows(connection: &ConnectionId) -> TabShows {
    TabShows::Page {
        connection: connection.clone(),
        title: text::TITLE.to_owned(),
        page: OVERVIEW_PAGE.to_owned(),
        database: None,
        of: None,
    }
}

const SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// A number of bytes as the tree writes it: `512 B`, `1.5 KB`, `1.0 GB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < SIZE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", datardo_shared::js::js_number_text(math_round(value)))
    } else {
        format!("{} {}", to_fixed(value, 1), SIZE_UNITS.get(unit).copied().unwrap_or_default())
    }
}

/// Feature: connection.overview — **Open overview** and Go to (**Overview**): `open Overview of <name>`, the tab of the
/// page, or the open one made active. Opening it does not connect.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do(text::TITLE, plan_text::NOTHING_TO_UNDO));
    };
    Ok(run(Plan {
        title: text::TITLE.to_owned(),
        steps: vec![Step::App(app_step(
            "connection.overview",
            json!({ "connection": connection.saved.id }),
            plan_text::open_overview(&connection.saved.name),
        ))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    mod connection_overview {
        use super::super::*;
        use crate::connection::testing::{assert_json, context_of, mongo_connection, on, state_with};
        use datardo_shared::connection::ConnectionView;

        fn local() -> ConnectionView {
            mongo_connection(
                &json!({ "ssh": { "host": "bastion", "port": 22, "username": "ops", "authentication": "agent" } }),
            )
        }

        #[test]
        fn writes_sizes_as_the_tree_does() {
            assert_eq!(size_text(512.0), "512 B");
            assert_eq!(size_text(1536.0), "1.5 KB");
            assert_eq!(size_text(1_073_741_824.0), "1.0 GB");
        }

        #[test]
        fn is_a_page_tab_of_the_connection_opened_by_its_app_step_without_connecting() {
            assert_json(
                &overview_shows(&local().saved.id),
                &json!({ "kind": "page", "connection": "c-local", "page": "overview", "title": "Overview" }),
            );
            let state = state_with(&[local()], &[], true);
            let outcome = plan(&context_of("connection.overview", state, on(&local())), &Answers::new()).unwrap();
            let steps = match outcome {
                Outcome::Run { plan } => plan.steps,
                _ => vec![],
            };
            assert_json(
                &steps,
                &json!([{
                    "kind": "app",
                    "action": "connection.overview",
                    "args": { "connection": "c-local" },
                    "text": "open Overview of Local",
                }]),
            );
        }
    }
}
