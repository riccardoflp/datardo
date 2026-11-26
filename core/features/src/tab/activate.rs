//! Ported from `src/features/tab/activate.ts`
//! Feature: tab.activate. Shows a tab, and makes the rest of the window follow it: its connection becomes the current
//! one, the scope bar and the inspector island are its own, and a place is added for **Back**. Started on a tab
//! (`args.tab`), or by a command with its variant: `next`, `previous`, `1` to `8`, `last`.

use super::text;
use super::types::{StartedWith, shown_tabs, started_with, step_name, tab_of_args};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Step, run};
use datardo_shared::js::{is_integer, string_to_number};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, TabShows, TabsState};
use serde_json::json;

/// The tab a command makes active. **Next** and **previous** follow the shown tabs of the strip and go round at the
/// ends; a number (`1` to `8`) counts the shown tabs from the left; `last` is the last one. `None` when there is no
/// such tab.
#[must_use]
pub fn tab_of_variant<'a>(tabs: &'a TabsState, variant: &str) -> Option<&'a Tab> {
    let shown = shown_tabs(tabs);
    if variant == "next" || variant == "previous" {
        let Some(index) = shown.iter().position(|tab| Some(&tab.id) == tabs.active.as_ref()) else {
            return if variant == "next" { shown.first().copied() } else { shown.last().copied() };
        };
        let at = if variant == "next" { (index + 1) % shown.len() } else { (index + shown.len() - 1) % shown.len() };
        return shown.get(at).copied();
    }
    if variant == "last" {
        return shown.last().copied();
    }
    let number = string_to_number(variant);
    if is_integer(number) && (1.0..=8.0).contains(&number) {
        // A whole number from 1 to 8 converts exactly.
        return shown.get(number as usize - 1).copied();
    }
    None
}

/// The steps that make a tab active: the tab, and for a tab of a connection the recent place (`palette.recent`).
#[must_use]
pub fn activation_steps(state: &AppState, tab: &Tab) -> Vec<Step> {
    let name = step_name(state, &tab.shows);
    let made = app_step(&text::steps::activate(&name), "tab.activate", json!({ "tab": tab.id.as_str() }));
    if matches!(tab.shows, TabShows::App { .. }) {
        return vec![made];
    }
    let remember =
        app_step(&text::steps::remember_place(&name), "palette.remember-place", json!({ "tab": tab.id.as_str() }));
    vec![made, remember]
}

/// The tab asked for: by its identifier, or by the variant of a command.
fn asked_tab<'a>(state: &'a AppState, answers: &Answers) -> Option<&'a Tab> {
    match started_with(answers) {
        StartedWith::Variant(variant) => tab_of_variant(&state.tabs, variant),
        StartedWith::Object(_) => tab_of_args(&state.tabs, answers),
        StartedWith::None => None,
    }
}

/// Makes a tab active; nothing when there is no such tab, or when it is the active one already.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    let steps = match asked_tab(state, answers) {
        Some(tab) if Some(&tab.id) != state.tabs.active.as_ref() => activation_steps(state, tab),
        _ => Vec::new(),
    };
    Ok(run(app_plan(text::plans::ACTIVATE, steps, Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.activate", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::collapse_group::FEATURE as COLLAPSE_GROUP;
    use crate::tab::testing::{Harness, cache_local, local};
    use datardo_shared::json::to_json;

    mod tab_activate {
        use super::*;

        #[test]
        fn ctrl_tab_from_users_makes_keys_active_and_cache_local_current_again_makes_home_active_and_leaves_it_current()
        {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, json!("next"));
            assert_eq!(h.active().as_deref(), Some("Keys"));
            assert_eq!(h.state.nav.current, Some(cache_local().saved.id));
            h.start(FEATURE, json!("next"));
            assert_eq!(h.active().as_deref(), Some("Home"));
            assert_eq!(h.state.nav.current, Some(cache_local().saved.id));
        }

        #[test]
        fn ctrl_shift_tab_from_home_makes_keys_active() {
            let mut h = Harness::four_tabs();
            let home = h.tab("Home").id.clone();
            h.start(FEATURE, json!({ "tab": home.as_str() }));
            h.start(FEATURE, json!("previous"));
            assert_eq!(h.active().as_deref(), Some("Keys"));
        }

        #[test]
        fn ctrl_2_makes_orders_active_ctrl_9_keys_and_ctrl_7_does_nothing() {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, json!("2"));
            assert_eq!(h.active().as_deref(), Some("orders"));
            h.start(FEATURE, json!("last"));
            assert_eq!(h.active().as_deref(), Some("Keys"));
            let outcome = h.start(FEATURE, json!("7"));
            assert!(Harness::step_texts(&outcome).is_empty());
            assert_eq!(h.active().as_deref(), Some("Keys"));
        }

        #[test]
        fn with_the_group_of_local_collapsed_and_home_active_ctrl_tab_makes_keys_active() {
            let mut h = Harness::four_tabs();
            let home = h.tab("Home").id.clone();
            h.start(FEATURE, json!({ "tab": home.as_str() }));
            h.start(COLLAPSE_GROUP, json!({ "connection": local().saved.id.as_str() }));
            h.start(FEATURE, json!("next"));
            assert_eq!(h.active().as_deref(), Some("Keys"));
        }

        #[test]
        fn making_active_a_tab_of_a_connection_that_is_not_connected_does_not_connect_it() {
            let mut h = Harness::four_tabs();
            let orders = h.tab("orders").id.clone();
            let outcome = to_json(&h.start(FEATURE, json!({ "tab": orders.as_str() })));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["after"], json!([]));
        }

        #[test]
        fn plans_make_the_tab_active_and_remember_it_as_a_recent_place_a_place_is_added_for_back() {
            let mut h = Harness::four_tabs();
            let orders = h.tab("orders").id.clone();
            let outcome = to_json(&h.start(FEATURE, json!({ "tab": orders.as_str() })));
            assert_eq!(
                outcome["plan"]["steps"],
                json!([
                    {
                        "kind": "app",
                        "text": "make the tab shop.orders of Local active",
                        "action": "tab.activate",
                        "args": { "tab": orders.as_str() },
                    },
                    {
                        "kind": "app",
                        "text": "remember shop.orders of Local as a recent place",
                        "action": "palette.remember-place",
                        "args": { "tab": orders.as_str() },
                    },
                ])
            );
            let history = &h.state.nav.history;
            let place = usize::try_from(history.index).ok().and_then(|index| history.places.get(index));
            assert_eq!(place.map(|place| place.path.as_str()), Some("Local / shop / orders"));
        }
    }
}
