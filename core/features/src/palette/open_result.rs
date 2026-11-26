//! Ported from `src/features/palette/open-result.ts`
//! Feature: palette.open-result
//!
//! Opens what is selected in Go to's list. It has no plan of its own: it plans what the feature of the row plans, with
//! what the row names: `tab.activate` for an open tab, `tab.open` for what a tab shows (a collection, a view, a bucket, a
//! key, a page, a recent place), `nav.switch-connection` for a connection, `palette.run-command` for a command,
//! `saved-query.run` for a saved query. Opened in the background (`Ctrl+Enter`, a click with `Ctrl` or with the middle
//! button), a row that opens a tab leaves the active tab active and Go to open.

use super::run_command;
use super::text;
use super::types::OpenTarget;
use crate::nav::types::{app_plan, start_args};
use crate::tab::open::{OpenRequest, plan_of as open_tab};
use crate::tab::types::read_tab_shows;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How a row is opened: `Enter` or a click; or `Ctrl+Enter`, a click with `Ctrl` or with the middle button.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Opening {
    /// `Enter` or a click.
    Foreground,
    /// `Ctrl+Enter`, a click with `Ctrl` or with the middle button.
    Background,
}

/// Whether opening a row leaves Go to open: only a row that opens a tab, opened in the background.
#[must_use]
pub fn stays_open(opens: &OpenTarget, opening: Opening) -> bool {
    opening == Opening::Background && matches!(opens, OpenTarget::Show { .. })
}

/// The arguments to start this feature with, for a row.
#[must_use]
pub fn open_args(opens: &OpenTarget, opening: Opening) -> Json {
    json!({ "opens": to_json(opens), "background": opening == Opening::Background })
}

fn read_target(value: Option<&Json>) -> Option<OpenTarget> {
    let object = value?.as_object()?;
    match object.get("kind").and_then(Json::as_str)? {
        "tab" => object.get("tab").and_then(Json::as_str).map(|tab| OpenTarget::Tab { tab: TabId::from(tab) }),
        "show" => {
            let shows = read_tab_shows(object.get("shows")?)?;
            let section = object.get("section").and_then(Json::as_str).map(str::to_owned);
            Some(OpenTarget::Show { shows, section })
        }
        "connection" | "command" => read_named(object),
        "saved-query" => object.get("args").map(|args| OpenTarget::SavedQuery { args: args.clone() }),
        _ => None,
    }
}

fn read_named(object: &JsonObject) -> Option<OpenTarget> {
    if object.get("kind").and_then(Json::as_str) == Some("connection") {
        return object
            .get("connection")
            .and_then(Json::as_str)
            .map(|connection| OpenTarget::Connection { connection: ConnectionId::from(connection) });
    }
    object.get("command").and_then(Json::as_str).map(|command| OpenTarget::Command { command: command.to_owned() })
}

/// Opens the row `args.opens`, in the background when `args.background`: what the feature of the row plans.
///
/// # Errors
///
/// What the feature of the row returns.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let background = args.get("background") == Some(&Json::Bool(true));
    let Some(opens) = read_target(args.get("opens")) else {
        return Ok(run(app_plan(text::plans::OPEN_RESULT, vec![], vec![])));
    };
    let given = |more: Json| -> Answers {
        let mut answers = answers.clone();
        answers.insert("args".to_owned(), more);
        answers
    };
    match opens {
        OpenTarget::Tab { tab } => crate::tab::activate::plan(context, &given(json!({ "tab": tab.as_str() }))),
        OpenTarget::Show { shows, section } => {
            Ok(open_tab(&context.state, &OpenRequest { shows, background, section, memory: None, draft: None }))
        }
        OpenTarget::Connection { connection } => {
            crate::nav::switch_connection::plan(context, &given(json!({ "connection": connection.as_str() })))
        }
        OpenTarget::Command { command } => run_command::plan(context, &given(json!({ "command": command }))),
        OpenTarget::SavedQuery { args } => crate::saved_query::run::plan(context, &given(args)),
    }
}

/// The feature, as the runner starts it.
pub const OPEN_RESULT: OperationFeature = OperationFeature { id: "palette.open-result", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::palette::testing::{PaletteHarness, collection, local, orders, staging, users};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::tabs::{TabShows, TabsEvent};

    /// The arguments of a row that shows this, opened in the foreground or in the background.
    fn show_args(shows: &TabShows, background: bool) -> Json {
        json!({ "opens": { "kind": "show", "shows": to_json(shows) }, "background": background })
    }

    mod palette_open_result {
        use super::*;

        #[test]
        fn enter_on_the_collection_users_of_local_makes_its_collection_tab_active_opening_it_if_needed() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            h.start(OPEN_RESULT, show_args(&users(), false));
            assert_eq!(h.tabs.active().as_deref(), Some("users"));
            h.open(&orders());
            h.start(OPEN_RESULT, show_args(&users(), false));
            assert_eq!(h.tabs.titles().iter().filter(|title| *title == "users").count(), 1);
            assert_eq!(h.tabs.active().as_deref(), Some("users"));
        }

        #[test]
        fn ctrl_enter_on_users_and_then_on_order_items_adds_both_tabs_and_leaves_the_active_tab_active_and_go_to_open()
        {
            let mut h = PaletteHarness::new();
            h.open(&orders());
            let items = collection("order_items", "shop", None);
            for shows in [users(), items] {
                h.start(OPEN_RESULT, show_args(&shows, true));
                assert!(stays_open(&OpenTarget::Show { shows, section: None }, Opening::Background));
            }
            assert_eq!(h.tabs.titles(), ["orders", "users", "order_items"]);
            assert_eq!(h.tabs.active().as_deref(), Some("orders"));
        }

        #[test]
        fn enter_on_the_connection_staging_plans_what_choosing_it_in_the_connection_switcher_plans() {
            let h = PaletteHarness::new();
            let args = json!({ "opens": { "kind": "connection", "connection": "staging" }, "background": false });
            let outcome = plan(&h.tabs.context("palette.open-result"), &first_answers(args)).unwrap();
            assert!(!matches!(outcome, Outcome::Refuse { .. }));
            assert!(to_json(&outcome).to_string().contains(staging().saved.id.as_str()));
        }

        #[test]
        fn enter_on_zoom_in_runs_the_command_as_its_key_does() {
            let h = PaletteHarness::new();
            let args = json!({ "opens": { "kind": "command", "command": "window.zoom:in" }, "background": false });
            let outcome = plan(&h.tabs.context("palette.open-result"), &first_answers(args)).unwrap();
            assert_match(
                &outcome,
                &json!({
                    "kind": "run",
                    "plan": {
                        "title": "Zoom in",
                        "steps": [{ "action": "palette.run-command", "args": { "feature": "window.zoom", "args": "in" } }],
                    },
                }),
            );
            let command = OpenTarget::Command { command: "window.zoom:in".to_owned() };
            assert!(!stays_open(&command, Opening::Background));
        }

        #[test]
        fn enter_on_a_row_of_an_open_tab_of_a_collapsed_group_expands_the_group_and_makes_the_tab_active() {
            let mut h = PaletteHarness::new();
            h.open(&orders());
            h.open(&collection("orders", "shop", Some(staging().saved.id)));
            h.tabs.dispatch(TabsEvent::Collapsed { connection: local().saved.id, collapsed: true });
            let tab = h
                .tabs
                .state
                .tabs
                .tabs
                .iter()
                .find(|each| matches!(&each.shows, TabShows::Collection { connection, .. } if *connection == local().saved.id))
                .map(|each| each.id.clone())
                .unwrap();
            let args = json!({ "opens": { "kind": "tab", "tab": tab.as_str() }, "background": false });
            h.start(OPEN_RESULT, args);
            assert_eq!(h.tabs.state.tabs.active.as_ref(), Some(&tab));
            assert!(!h.tabs.state.tabs.collapsed.contains(&local().saved.id));
        }
    }
}
