//! Ported from `src/features/tab/close-many.ts`
//! Feature: tab.close-many. Closes several tabs at once: **Close others** (every tab but the one it was started on),
//! **Close tabs of \<connection\>** (every tab of a group) and **Close all**. Started with the variant of a command
//! (`others`, `connection`, `all`) on the active tab, or with `args.which` and `args.tab` or `args.connection` from a
//! menu. Every question about unsaved changes comes before anything is closed.

use super::close::{changes_answer, changes_question, close_steps, steps_when_none_left, title_of};
use super::text;
use super::types::{StartedWith, connection_name, started_with, tab_of_args};
use crate::nav::types::app_plan;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, tab_connection_of};

/// Which tabs are closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CloseMany {
    /// `others`: every tab but the one it was started on.
    Others,
    /// `connection`: every tab of a group.
    Connection,
    /// `all`: every tab.
    All,
}

/// What the plan closes, and its title.
#[derive(Clone, PartialEq, Debug)]
pub struct Closing<'a> {
    /// The plan's title.
    pub title: String,
    /// The tabs, in the order of the strip.
    pub tabs: Vec<&'a Tab>,
}

fn which(answers: &Answers) -> Option<CloseMany> {
    let asked = match started_with(answers) {
        StartedWith::Variant(variant) => Some(variant),
        StartedWith::Object(args) => args.get("which").and_then(Json::as_str),
        StartedWith::None => None,
    };
    match asked {
        Some("others") => Some(CloseMany::Others),
        Some("connection") => Some(CloseMany::Connection),
        Some("all") => Some(CloseMany::All),
        _ => None,
    }
}

fn connection_asked(state: &AppState, answers: &Answers) -> Option<ConnectionId> {
    if let StartedWith::Object(args) = started_with(answers)
        && let Some(named) = args.get("connection").and_then(Json::as_str)
    {
        return Some(ConnectionId::from(named));
    }
    tab_of_args(&state.tabs, answers).and_then(tab_connection_of).cloned()
}

/// The tabs a variant closes, in the order of the strip; `None` when it is not offered.
#[must_use]
pub fn closing<'a>(state: &'a AppState, answers: &Answers) -> Option<Closing<'a>> {
    let tabs = &state.tabs.tabs;
    match which(answers)? {
        CloseMany::All => Some(Closing { title: text::plans::CLOSE_ALL.to_owned(), tabs: tabs.iter().collect() }),
        CloseMany::Others => {
            let tab = tab_of_args(&state.tabs, answers)?;
            Some(Closing {
                title: text::plans::CLOSE_OTHERS.to_owned(),
                tabs: tabs.iter().filter(|each| each.id != tab.id).collect(),
            })
        }
        CloseMany::Connection => {
            let connection = connection_asked(state, answers)?;
            Some(Closing {
                title: text::plans::close_tabs_of(&connection_name(state, &connection)),
                tabs: tabs.iter().filter(|tab| tab_connection_of(tab) == Some(&connection)).collect(),
            })
        }
    }
}

/// The key of the answer about one tab's unsaved changes.
#[must_use]
pub fn changes_key(tab: &Tab) -> String {
    format!("changes:{}", tab.id)
}

/// Closes the tabs, asking first about each that has unsaved changes, in the order of the strip.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    let Some(asked) = closing(state, answers).filter(|asked| !asked.tabs.is_empty()) else {
        return Ok(run(app_plan(text::plans::CLOSE_ALL, Vec::new(), Vec::new())));
    };
    let unanswered =
        asked.tabs.iter().find(|tab| tab.unsaved == Some(true) && changes_answer(answers, &changes_key(tab)).is_none());
    if let Some(tab) = unanswered {
        return Ok(changes_question(&title_of(state, tab), &changes_key(tab)));
    }
    let mut steps: Vec<_> =
        asked.tabs.iter().flat_map(|tab| close_steps(state, tab, changes_answer(answers, &changes_key(tab)))).collect();
    steps.extend(steps_when_none_left(state, asked.tabs.len()));
    Ok(run(app_plan(&asked.title, steps, Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.close-many", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::reopen::FEATURE as REOPEN;
    use crate::tab::strip::view as strip;
    use crate::tab::testing::{Harness, collection, document, local};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::TabsEvent;
    use serde_json::json;

    mod tab_close_many {
        use super::*;

        #[test]
        fn close_others_on_orders_leaves_orders_alone_in_the_strip_active() {
            let mut h = Harness::four_tabs();
            let orders = h.tab("orders").id.clone();
            h.start(FEATURE, json!({ "which": "others", "tab": orders.as_str() }));
            assert_eq!(h.titles(), ["orders"]);
            assert_eq!(h.active().as_deref(), Some("orders"));
        }

        #[test]
        fn close_tabs_of_local_closes_orders_and_users_removes_the_group_and_leaves_home_and_keys() {
            let mut h = Harness::four_tabs();
            let outcome = to_json(&h.start(FEATURE, json!({ "which": "connection", "connection": "local" })));
            assert_eq!(outcome["plan"]["title"], "Close tabs of Local");
            assert_eq!(h.titles(), ["Home", "Keys"]);
            let names: Vec<Option<String>> =
                strip(&h.state).groups.into_iter().map(|group| group.label.map(|label| label.label.name)).collect();
            assert_eq!(names, [None, Some("Cache local".to_owned())]);
        }

        #[test]
        fn close_all_leaves_home_alone() {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, json!("all"));
            assert_eq!(h.titles(), ["Home"]);
        }

        #[test]
        fn with_two_document_tabs_with_unsaved_changes_both_questions_come_before_any_tab_closes() {
            let mut h = Harness::new();
            h.open(&document("7", None), false);
            h.open(&document("8", None), false);
            for title in ["orders · 7", "orders · 8"] {
                let tab = h.tab(title).id.clone();
                h.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved: Some(true), draft: None });
            }
            let first = to_json(&h.start(FEATURE, json!("all")));
            assert_eq!(first["kind"], "ask");
            assert_eq!(first["question"]["title"], "Do you want to save the changes you made to orders · 7?");
            let key = changes_key(h.tab("orders · 7"));
            let mut answers = datardo_shared::feature::first_answers(json!("all"));
            answers.insert(key, json!("save"));
            let second = to_json(&h.start_with(FEATURE, answers));
            assert_eq!(second["kind"], "ask");
            assert_eq!(second["question"]["title"], "Do you want to save the changes you made to orders · 8?");
            assert_eq!(h.titles(), ["orders · 7", "orders · 8"]);
        }

        #[test]
        fn after_close_tabs_of_local_closed_three_tabs_ctrl_shift_t_three_times_brings_the_three_back() {
            let mut h = Harness::four_tabs();
            h.open(&collection("products", "shop", None), false);
            h.start(FEATURE, json!({ "which": "connection", "connection": local().saved.id.as_str() }));
            for _ in 0..3 {
                h.start(REOPEN, Json::Null);
            }
            assert_eq!(h.titles(), ["Home", "Keys", "orders", "users", "products"]);
        }

        #[test]
        fn the_menu_of_home_does_not_offer_close_tabs_of() {
            let mut h = Harness::four_tabs();
            let home = h.tab("Home").id.clone();
            let outcome = h.start(FEATURE, json!({ "which": "connection", "tab": home.as_str() }));
            assert!(Harness::step_texts(&outcome).is_empty());
            assert_eq!(h.titles().len(), 4);
        }
    }
}
