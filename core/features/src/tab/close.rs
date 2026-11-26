//! Ported from `src/features/tab/close.ts`
//! Feature: tab.close. Closes one tab: `args.tab`, or the active tab. A tab with unsaved changes asks first whether to
//! save them (D33). The tab is remembered for **Reopen closed tab**, and the tab that was active before it becomes
//! active.

use super::text;
use super::title::titled_tabs;
use super::types::{connection_name, step_name, tab_of_args, tab_when_none_left};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Step, ask, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{Tab, TabShows};
use serde_json::json;

/// The answers to the question of a tab with unsaved changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChangesAnswer {
    /// `save`: the tab is saved, then closed.
    Save,
    /// `discard`: the tab is closed, its changes lost.
    Discard,
}

/// Whether a tab can be closed: always, except Home while it is the only tab.
#[must_use]
pub fn is_offered(state: &AppState, tab: &Tab) -> bool {
    let alone = state.tabs.tabs.len() == 1;
    !(alone && matches!(&tab.shows, TabShows::App { page, .. } if page == "home"))
}

/// The title of a tab as the strip writes it.
#[must_use]
pub fn title_of(state: &AppState, tab: &Tab) -> String {
    let names = |id: &ConnectionId| Some(connection_name(state, id));
    titled_tabs(&state.tabs.tabs, &names)
        .into_iter()
        .find(|(id, _)| id == &tab.id)
        .map(|(_, title)| title)
        .unwrap_or_default()
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The question of a tab with unsaved changes: *Do you want to save the changes you made to orders · 7?*, answered
/// under `key` with `save` or `discard`; **Cancel** keeps the tab.
#[must_use]
pub fn changes_question(title: &str, key: &str) -> Outcome {
    ask(Question {
        title: text::question::title(title),
        text: Some(text::question::LINE.to_owned()),
        button: text::question::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: key.to_owned(),
            label: text::question::FIELD.to_owned(),
            choices: vec![choice("save", text::question::SAVE), choice("discard", text::question::DONT_SAVE)],
            default: Some("save".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The steps that close a tab: its save first when the answer was **Save**, then closing it.
#[must_use]
pub fn close_steps(state: &AppState, tab: &Tab, answer: Option<ChangesAnswer>) -> Vec<Step> {
    let name = step_name(state, &tab.shows);
    let close = app_step(&text::steps::close(&name), "tab.close", json!({ "tab": tab.id.as_str() }));
    if answer == Some(ChangesAnswer::Save) {
        return vec![app_step(&text::steps::save(&name), "tab.save", json!({ "tab": tab.id.as_str() })), close];
    }
    vec![close]
}

/// The step that opens what the strip shows once its last tab is closed, when there is one (M5: Home).
#[must_use]
pub fn steps_when_none_left(state: &AppState, closing: usize) -> Vec<Step> {
    let Some(shown) = tab_when_none_left() else {
        return Vec::new();
    };
    if closing < state.tabs.tabs.len() {
        return Vec::new();
    }
    let args = json!({ "shows": to_json(&shown) });
    vec![app_step(&text::steps::open(&step_name(state, &shown)), "tab.open", args)]
}

/// The answer to the question of a tab, when it was answered.
#[must_use]
pub fn changes_answer(answers: &Answers, key: &str) -> Option<ChangesAnswer> {
    match answers.get(key).and_then(Json::as_str) {
        Some("save") => Some(ChangesAnswer::Save),
        Some("discard") => Some(ChangesAnswer::Discard),
        _ => None,
    }
}

/// Closes the tab, asking first when it has unsaved changes.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let state = &context.state;
    let Some(tab) = tab_of_args(&state.tabs, answers).filter(|tab| is_offered(state, tab)) else {
        return Ok(run(app_plan(text::plans::CLOSE, Vec::new(), Vec::new())));
    };
    let answer = changes_answer(answers, "changes");
    if tab.unsaved == Some(true) && answer.is_none() {
        return Ok(changes_question(&title_of(state, tab), "changes"));
    }
    let mut steps = close_steps(state, tab, answer);
    steps.extend(steps_when_none_left(state, 1));
    Ok(run(app_plan(text::plans::CLOSE, steps, Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.close", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::restore::FEATURE as RESTORE;
    use crate::tab::testing::{Harness, document, home, local, orders};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::tabs::{TabMemory, TabsEvent};

    fn playground() -> TabShows {
        TabShows::Playground { connection: local().saved.id, title: "Playground 1".to_owned(), file: None }
    }

    fn unsaved(h: &mut Harness, title: &str) {
        let tab = h.tab(title).id.clone();
        h.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved: Some(true), draft: None });
    }

    mod tab_close {
        use super::*;

        #[test]
        fn ctrl_w_on_a_collection_tab_with_a_filter_typed_and_not_run_closes_it_without_a_question() {
            let mut h = Harness::four_tabs();
            let users = h.tab("users").id.clone();
            let memory = TabMemory { query: Some("{ a: 1 }".to_owned()), ..TabMemory::default() };
            h.dispatch(TabsEvent::Changed {
                tab: users,
                section: None,
                memory: Some(memory),
                unsaved: None,
                draft: None,
            });
            let outcome = h.start(FEATURE, Json::Null);
            assert_eq!(Harness::step_texts(&outcome), ["close the tab shop.users of Local"]);
            assert_eq!(h.titles(), ["Home", "orders", "Keys"]);
        }

        #[test]
        fn ctrl_w_on_the_document_tab_orders_7_with_an_edit_not_saved_asks_whether_to_save_the_changes() {
            let mut h = Harness::new();
            h.open(&document("7", None), false);
            unsaved(&mut h, "orders · 7");
            let outcome = to_json(&h.start(FEATURE, Json::Null));
            assert_eq!(outcome["kind"], "ask");
            let question = &outcome["question"];
            assert_eq!(question["title"], "Do you want to save the changes you made to orders · 7?");
            assert_eq!(question["text"], "Your changes will be lost if you don't save them.");
            assert_eq!(question["fields"][0]["choices"][0]["label"], "Save");
            assert_eq!(question["fields"][0]["choices"][1]["label"], "Don't save");
            assert_eq!(h.titles(), ["orders · 7"]);
        }

        #[test]
        fn save_saves_the_tab_as_ctrl_s_would_and_then_closes_it_don_t_save_only_closes_it() {
            let mut h = Harness::new();
            h.open(&document("7", None), false);
            unsaved(&mut h, "orders · 7");
            let mut answers = first_answers(Json::Null);
            answers.insert("changes".to_owned(), json!("save"));
            let saved = plan(&h.context("tab.close"), &answers).unwrap();
            // The last tab closed brings Home (home.show, D7).
            assert_eq!(Harness::step_actions(&saved), ["tab.save", "tab.close", "tab.open"]);
            answers.insert("changes".to_owned(), json!("discard"));
            let dropped = plan(&h.context("tab.close"), &answers).unwrap();
            assert_eq!(Harness::step_actions(&dropped), ["tab.close", "tab.open"]);
        }

        #[test]
        fn a_playground_never_saved_and_left_as_it_opened_closes_without_a_question_one_with_a_line_typed_asks() {
            let mut h = Harness::new();
            h.open(&playground(), false);
            assert_eq!(to_json(&h.start(FEATURE, Json::Null))["kind"], "run");
            h.open(&playground(), false);
            unsaved(&mut h, "Playground 1");
            assert_eq!(to_json(&h.start(FEATURE, Json::Null))["kind"], "ask");
        }

        #[test]
        fn closing_the_active_tab_makes_active_the_tab_that_was_active_before_it_not_its_neighbor() {
            let mut h = Harness::four_tabs();
            h.start(ACTIVATE, h.on("Home"));
            h.start(ACTIVATE, h.on("orders"));
            h.start(FEATURE, Json::Null);
            assert_eq!(h.active().as_deref(), Some("Home"));
        }

        #[test]
        fn closing_the_last_tab_opens_home_home_alone_has_no_close() {
            let mut h = Harness::new();
            h.open(&orders(), false);
            h.start(FEATURE, Json::Null);
            assert_eq!(h.titles(), ["Home"]);
            h.open(&home(), false);
            assert!(Harness::step_texts(&h.start(FEATURE, Json::Null)).is_empty());
            assert_eq!(h.titles(), ["Home"]);
        }

        #[test]
        fn a_click_with_the_middle_button_on_a_tab_that_is_not_active_closes_it_and_leaves_the_active_tab_active() {
            let mut h = Harness::four_tabs();
            h.start(FEATURE, h.on("Keys"));
            assert_eq!(h.active().as_deref(), Some("users"));
        }

        #[test]
        fn save_saves_the_document_through_document_save_then_closes_the_tab() {
            let mut h = Harness::new();
            h.open(&document("7", Some("{\"$numberInt\":\"7\"}")), false);
            let id = h.tab("orders · 7").id.clone();
            h.start(RESTORE, json!({ "tab": id.as_str(), "draft": { "text": "{ _id: 7, a: 2 }" } }));
            let mut answers = first_answers(json!({ "tab": id.as_str() }));
            answers.insert("changes".to_owned(), json!("save"));
            h.start_with(FEATURE, answers);
            assert_eq!(h.started, [("document.save".to_owned(), json!({ "tab": id.as_str() }))]);
            assert!(!h.titles().contains(&"orders · 7".to_owned()));
        }
    }
}
