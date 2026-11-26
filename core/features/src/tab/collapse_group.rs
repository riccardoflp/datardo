//! Ported from `src/features/tab/collapse-group.ts`
//! Feature: tab.collapse-group. Puts away the tabs of a connection that is not being worked on, without closing them:
//! a click on the label of a group (`args.connection`), its context menu, or Go to for the group of the active tab.
//! `args.collapsed` says which way; without it the group changes to the other. The app's group cannot be collapsed.

use super::text;
use super::types::{StartedWith, connection_name, started_with};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{active_tab_of, tab_connection_of};
use serde_json::json;

/// Whether a group is collapsed.
#[must_use]
pub fn is_collapsed(state: &AppState, connection: &ConnectionId) -> bool {
    state.tabs.collapsed.contains(connection)
}

fn asked_connection(state: &AppState, answers: &Answers) -> Option<ConnectionId> {
    if let StartedWith::Object(args) = started_with(answers)
        && let Some(named) = args.get("connection").and_then(Json::as_str)
    {
        return Some(ConnectionId::from(named));
    }
    active_tab_of(&state.tabs).and_then(tab_connection_of).cloned()
}

/// Collapses or expands the group of a connection; nothing for the app's group or a connection with no tab.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    let Some(connection) = asked_connection(state, answers)
        .filter(|connection| state.tabs.tabs.iter().any(|tab| tab_connection_of(tab) == Some(connection)))
    else {
        return Ok(run(app_plan(text::plans::COLLAPSE, Vec::new(), Vec::new())));
    };
    let asked = match started_with(answers) {
        StartedWith::Object(args) => args.get("collapsed").and_then(Json::as_bool),
        _ => None,
    };
    let collapsed = asked.unwrap_or_else(|| !is_collapsed(state, &connection));
    let name = connection_name(state, &connection);
    let step_text = if collapsed { text::steps::collapse(&name) } else { text::steps::expand(&name) };
    let step =
        app_step(&step_text, "tab.collapse", json!({ "connection": connection.as_str(), "collapsed": collapsed }));
    let title = if collapsed { text::plans::COLLAPSE } else { text::plans::EXPAND };
    Ok(run(app_plan(title, vec![step], Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.collapse-group", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::strip::view as strip;
    use crate::tab::testing::{Harness, collection, keys, local};
    use datardo_shared::json::to_json;

    fn local_args() -> Json {
        json!({ "connection": local().saved.id.as_str() })
    }

    mod tab_collapse_group {
        use super::*;

        #[test]
        fn a_click_on_the_label_of_local_with_four_tabs_none_active_leaves_local_4_a_second_click_shows_them_in_order()
        {
            let mut h = Harness::new();
            h.open(&keys(0, None), false);
            for name in ["a", "b", "c", "d"] {
                h.open(&collection(name, "shop", None), true);
            }
            h.start(FEATURE, local_args());
            let view = to_json(&strip(&h.state));
            let collapsed = view["groups"].as_array().unwrap().iter().find(|group| group["connection"] == "local");
            let collapsed = collapsed.unwrap();
            assert_eq!(collapsed["collapsed"], true);
            assert_eq!(collapsed["count"], 4);
            assert_eq!(collapsed["tabs"], json!([]));
            h.start(FEATURE, local_args());
            let titles: Vec<String> = strip(&h.state).groups[1].tabs.iter().map(|tab| tab.title.clone()).collect();
            assert_eq!(titles, ["a", "b", "c", "d"]);
        }

        #[test]
        fn collapsing_the_group_of_the_active_tab_leaves_that_tab_shown_and_active() {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, local_args());
            let shown: Vec<(String, bool)> =
                strip(&h.state).groups[1].tabs.iter().map(|tab| (tab.title.clone(), tab.active)).collect();
            assert_eq!(shown, [("users".to_owned(), true)]);
        }

        #[test]
        fn making_a_tab_of_a_collapsed_group_active_in_any_way_expands_its_group() {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("Keys"));
            h.start(FEATURE, local_args());
            h.start(ACTIVATE, h.on("orders"));
            assert!(h.state.tabs.collapsed.is_empty());
        }

        #[test]
        fn the_app_group_has_no_label_and_cannot_be_collapsed() {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("Home"));
            let outcome = h.start(FEATURE, Json::Null);
            assert_eq!(to_json(&outcome)["kind"], "run");
            assert!(Harness::step_texts(&outcome).is_empty());
        }

        #[test]
        fn plans_collapse_the_group_of_local() {
            let mut h = Harness::four_tabs();
            let outcome = h.start(FEATURE, local_args());
            assert_eq!(Harness::step_texts(&outcome), ["collapse the group of Local"]);
        }
    }
}
