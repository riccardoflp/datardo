//! Ported from `src/features/tab/reopen.ts`
//! Feature: tab.reopen. Brings back the tab that was just closed, with the section and the query it had, in its group
//! at the place it had. The last 20 tabs closed in this run are offered, the last closed first; one whose target has
//! a tab again is skipped.

use super::same_target::target_key;
use super::text;
use super::types::{is_saved, step_name};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Step, run};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{ClosedTab, connection_of_shows};
use std::collections::HashSet;

/// The closed tab that would be reopened now: the last closed among the last 20 whose target has no tab.
#[must_use]
pub fn next_to_reopen(state: &AppState) -> Option<&ClosedTab> {
    let open: HashSet<String> = state.tabs.tabs.iter().map(|tab| target_key(&tab.shows, state.app.platform)).collect();
    state.tabs.closed.iter().find(|closed| {
        closed.reopenable
            && !open.contains(&closed.key)
            && connection_of_shows(&closed.shows).is_none_or(|connection| is_saved(state, connection))
    })
}

/// Whether a closed tab can be reopened.
#[must_use]
pub fn is_offered(state: &AppState) -> bool {
    next_to_reopen(state).is_some()
}

/// The step that opens a closed tab again, as `tab.open` writes it.
#[must_use]
pub fn reopen_step(state: &AppState, closed: &ClosedTab) -> Step {
    let mut args = JsonObject::new();
    args.insert("shows".to_owned(), to_json(&closed.shows));
    args.insert("background".to_owned(), Json::Bool(false));
    args.insert("place".to_owned(), Json::from(closed.place));
    if let Some(section) = &closed.section {
        args.insert("section".to_owned(), Json::from(section.as_str()));
    }
    if let Some(memory) = &closed.memory {
        args.insert("memory".to_owned(), to_json(memory));
    }
    app_step(&text::steps::open(&step_name(state, &closed.shows)), "tab.open", Json::Object(args))
}

/// Reopens the last closed tab; nothing when none can be.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let steps = next_to_reopen(&context.state).map(|closed| reopen_step(&context.state, closed)).into_iter().collect();
    Ok(run(app_plan(text::plans::REOPEN, steps, Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.reopen", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::close::FEATURE as CLOSE;
    use crate::tab::testing::{Harness, collection, document, orders};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::tabs::{Draft, TabsEvent};
    use serde_json::json;

    mod tab_reopen {
        use super::*;

        #[test]
        fn closing_orders_on_indexes_and_then_users_ctrl_shift_t_opens_users_and_again_orders_on_indexes() {
            let mut h = Harness::four_tabs();
            let orders = h.tab("orders").id.clone();
            let section = Some("Indexes".to_owned());
            h.dispatch(TabsEvent::Changed { tab: orders, section, memory: None, unsaved: None, draft: None });
            h.start(CLOSE, h.on("orders"));
            h.start(CLOSE, h.on("users"));
            h.start(FEATURE, Json::Null);
            assert_eq!(h.active().as_deref(), Some("users"));
            h.start(FEATURE, Json::Null);
            assert_eq!(h.active().as_deref(), Some("orders"));
            assert_eq!(h.tab("orders").section.as_deref(), Some("Indexes"));
        }

        #[test]
        fn a_tab_closed_from_the_middle_of_its_group_comes_back_in_the_middle() {
            let mut h = Harness::four_tabs();
            h.open(&collection("products", "shop", None), false);
            h.start(CLOSE, h.on("users"));
            h.start(FEATURE, Json::Null);
            assert_eq!(h.titles(), ["Home", "orders", "users", "products", "Keys"]);
        }

        #[test]
        fn after_closing_orders_and_opening_it_again_ctrl_shift_t_opens_the_tab_closed_before_it_or_nothing() {
            let mut h = Harness::four_tabs();
            h.start(CLOSE, h.on("Keys"));
            h.start(CLOSE, h.on("orders"));
            h.open(&orders(), false);
            h.start(FEATURE, Json::Null);
            assert_eq!(h.titles(), ["Home", "users", "orders", "Keys"]);
            assert!(Harness::step_texts(&h.start(FEATURE, Json::Null)).is_empty());
        }

        #[test]
        fn a_document_tab_closed_with_don_t_save_comes_back_without_the_changes() {
            let mut h = Harness::new();
            h.open(&document("7", None), false);
            let tab = h.tab("orders · 7").id.clone();
            let draft = Some(Some(Draft { text: "{ _id: 7, a: 2 }".to_owned(), original: None }));
            h.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved: Some(true), draft });
            let mut answers = first_answers(Json::Null);
            answers.insert("changes".to_owned(), json!("discard"));
            h.start_with(CLOSE, answers);
            h.start(FEATURE, Json::Null);
            assert_eq!(h.tab("orders · 7").draft, None);
            assert_ne!(h.tab("orders · 7").unsaved, Some(true));
        }

        #[test]
        fn right_after_datardo_starts_reopen_closed_tab_is_disabled() {
            assert!(!is_offered(&Harness::new().state));
        }

        #[test]
        fn the_21st_tab_closed_makes_the_first_one_unreachable() {
            let mut h = Harness::new();
            for index in 1..=21 {
                h.open(&collection(&format!("c{index}"), "shop", None), false);
                h.start(CLOSE, Json::Null);
            }
            for _ in 0..21 {
                h.start(FEATURE, Json::Null);
            }
            // Home came back each time the last tab closed; it is not a closed tab to reopen.
            let titles = h.titles();
            assert_eq!(titles.iter().filter(|title| *title != "Home").count(), 20);
            assert!(!titles.contains(&"c1".to_owned()));
        }

        #[test]
        fn a_tab_closed_because_what_it_showed_was_dropped_is_not_offered_again() {
            let mut h = Harness::four_tabs();
            let tab = h.tab("orders").id.clone();
            h.carry_out("tab.close", &json!({ "tab": tab.as_str(), "forget": true }));
            assert!(!is_offered(&h.state));
        }
    }
}
