//! Ported from `src/features/home/forget-recent.ts`
//! Feature: home.forget-recent
//!
//! Takes one thing, or everything, out of **Jump back in** and of the recent places of Go to: one app step, `forget
//! shop.orders of Local as a recent place`, or for **Clear** `forget every recent place`. Open tabs, pins, saved
//! queries and the places of **Back** are untouched; opening the thing again makes it a recent place again.

use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use crate::palette::recent::recent_entries;
use crate::tab::types::step_name;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use serde_json::json;

/// The app action that forgets recent places.
pub const FORGET_ACTION: &str = "palette.forget-places";

/// Forgets the recent place `args.key` (as `tab.same-target` writes it), or every one with `args.all`.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if args.get("all") == Some(&Json::Bool(true)) {
        let step = app_step(text::steps::FORGET_ALL, FORGET_ACTION, json!({ "all": true }));
        return Ok(run(app_plan(text::plans::CLEAR, vec![step], Vec::new())));
    }
    let key = args.get("key").and_then(Json::as_str);
    let entries = recent_entries(&context.state);
    let Some(entry) = entries.iter().find(|each| key == Some(each.key.as_str())) else {
        return Ok(run(app_plan(text::plans::FORGET, Vec::new(), Vec::new())));
    };
    let name = step_name(&context.state, &entry.place.shows);
    let step = app_step(&text::steps::forget(&name), FORGET_ACTION, json!({ "keys": [entry.key] }));
    Ok(run(app_plan(text::plans::FORGET, vec![step], Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "home.forget-recent", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::jump_back_in::view as jump_back_in;
    use crate::home::testing::{cards, harness, start};
    use crate::palette::recent::recent_in_go_to_of;
    use crate::palette::testing::{PaletteHarness, collection, orders, users};
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::testing::keys;
    use datardo_shared::feature::Step;

    fn titles(h: &PaletteHarness) -> Vec<String> {
        jump_back_in(&h.tabs.state)
            .map(|part| part.items)
            .unwrap_or_default()
            .into_iter()
            .map(|item| item.title)
            .collect()
    }

    fn keys_shown(h: &PaletteHarness) -> Vec<String> {
        jump_back_in(&h.tabs.state)
            .map(|part| part.items)
            .unwrap_or_default()
            .into_iter()
            .map(|item| item.key)
            .collect()
    }

    fn app_steps(outcome: &Outcome) -> Vec<(String, String)> {
        match outcome {
            Outcome::Run { plan } => plan
                .steps
                .iter()
                .filter_map(|step| match step {
                    Step::App(step) => Some((step.text.clone(), step.action.clone())),
                    _ => None,
                })
                .collect(),
            other => panic!("Expected a plan, got {other:?}"),
        }
    }

    mod home_forget_recent {
        use super::*;

        #[test]
        fn remove_from_jump_back_in_on_orders_removes_it_from_home_and_from_recent_in_go_to_its_tab_stays_open() {
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&users());
            let key = jump_back_in(&h.tabs.state)
                .and_then(|part| part.items.into_iter().find(|item| item.title == "orders"))
                .map(|item| item.key)
                .unwrap_or_default();
            let outcome = start(&mut h, FEATURE, json!({ "key": key }));
            assert_eq!(
                app_steps(&outcome),
                [("forget shop.orders of Local as a recent place".to_owned(), "palette.forget-places".to_owned())]
            );
            assert_eq!(titles(&h), ["users"]);
            assert!(h.tabs.titles().contains(&"orders".to_owned()));
        }

        #[test]
        fn with_9_recent_places_removing_one_of_the_8_shown_brings_the_ninth_into_view() {
            let mut h = harness(cards());
            for index in 1..=9 {
                h.open(&collection(&format!("c{index}"), "shop", None));
            }
            assert!(!titles(&h).contains(&"c1".to_owned()));
            let first = keys_shown(&h).into_iter().next().unwrap_or_default();
            start(&mut h, FEATURE, json!({ "key": first }));
            assert!(titles(&h).contains(&"c1".to_owned()));
        }

        #[test]
        fn clear_removes_the_whole_part_from_home_and_go_to_with_nothing_typed_shows_no_recent() {
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&users());
            let outcome = start(&mut h, FEATURE, json!({ "all": true }));
            assert_eq!(app_steps(&outcome)[0].0, "forget every recent place");
            assert_eq!(jump_back_in(&h.tabs.state), None);
            assert_eq!(recent_in_go_to_of(&h.tabs.state), Vec::new());
        }

        #[test]
        fn making_the_tab_of_orders_active_afterwards_lists_orders_again() {
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&keys(0, None));
            start(&mut h, FEATURE, json!({ "all": true }));
            let tab = h.tabs.on("orders");
            start(&mut h, ACTIVATE, tab);
            assert_eq!(titles(&h), ["orders"]);
        }
    }
}
