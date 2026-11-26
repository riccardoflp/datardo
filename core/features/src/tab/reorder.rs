//! Ported from `src/features/tab/reorder.ts`
//! Feature: tab.reorder. Moves a tab to another place among the tabs of its connection: by a drag along the strip
//! (`args.tab` and `args.to`, its new place in its group from 0), or the active tab one place left or right (the
//! variants `left` and `right`). A tab never leaves its group; the keys stop at the ends of the group.

use super::text;
use super::types::{StartedWith, find_tab, started_with, step_name, tab_of_args};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::js::is_integer;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, tab_connection_of, tabs_of_group};
use serde_json::json;

/// The tab to move and its place now and after, in its group, from 0.
struct Move<'a> {
    tab: &'a Tab,
    from: usize,
    to: usize,
}

/// Whether a tab can be moved: its group has more than one tab.
#[must_use]
pub fn is_offered(state: &AppState, tab: &Tab) -> bool {
    tabs_of_group(&state.tabs.tabs, tab_connection_of(tab)).len() > 1
}

fn asked<'a>(state: &'a AppState, answers: &Answers) -> Option<Move<'a>> {
    let started = started_with(answers);
    let tab = match started {
        StartedWith::Variant(_) => find_tab(&state.tabs, state.tabs.active.as_ref()),
        _ => tab_of_args(&state.tabs, answers),
    }?;
    let group = tabs_of_group(&state.tabs.tabs, tab_connection_of(tab));
    let from = group.iter().position(|each| each.id == tab.id)?;
    // The place asked for, as JavaScript computes it before it is kept within the group.
    let to = match started {
        StartedWith::Variant(variant) => from as f64 + if variant == "left" { -1.0 } else { 1.0 },
        StartedWith::Object(args) => args
            .get("to")
            .and_then(serde_json::Value::as_f64)
            .filter(|wanted| is_integer(*wanted))
            .unwrap_or(from as f64),
        StartedWith::None => from as f64,
    };
    let last = group.len().saturating_sub(1);
    // `Math.max(0, Math.min(to, group.length - 1))`: a whole number within the group converts exactly.
    let to = to.min(last as f64).max(0.0) as usize;
    Some(Move { tab, from, to })
}

/// Moves a tab in its group; nothing when it stays where it is.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    let Some(change) = asked(state, answers).filter(|change| change.from != change.to) else {
        return Ok(run(app_plan(text::plans::MOVE, Vec::new(), Vec::new())));
    };
    let step = app_step(
        &text::steps::move_(&step_name(state, &change.tab.shows), (change.to + 1) as f64),
        "tab.move",
        json!({ "tab": change.tab.id.as_str(), "to": change.to }),
    );
    Ok(run(app_plan(text::plans::MOVE, vec![step], Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.reorder", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::testing::Harness;

    mod tab_reorder {
        use super::*;

        #[test]
        fn dragging_users_before_orders_makes_the_group_users_orders_and_leaves_users_active() {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("Keys"));
            let users = h.tab("users").id.clone();
            let outcome = h.start(FEATURE, json!({ "tab": users.as_str(), "to": 0 }));
            assert_eq!(Harness::step_texts(&outcome), ["move the tab shop.users of Local to place 1"]);
            assert_eq!(h.titles(), ["Home", "users", "orders", "Keys"]);
            assert_eq!(h.active().as_deref(), Some("Keys"));
        }

        #[test]
        fn a_tab_moved_past_the_end_of_its_group_stays_in_its_group() {
            let mut h = Harness::four_tabs();
            let orders = h.tab("orders").id.clone();
            h.start(FEATURE, json!({ "tab": orders.as_str(), "to": 9 }));
            assert_eq!(h.titles(), ["Home", "users", "orders", "Keys"]);
        }

        #[test]
        fn ctrl_shift_page_up_on_the_first_tab_of_its_group_changes_nothing() {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("orders"));
            let outcome = h.start(FEATURE, json!("left"));
            assert!(Harness::step_texts(&outcome).is_empty());
            h.start(FEATURE, json!("right"));
            assert_eq!(h.titles(), ["Home", "users", "orders", "Keys"]);
        }
    }
}
