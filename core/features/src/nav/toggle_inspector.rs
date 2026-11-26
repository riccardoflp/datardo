//! Ported from `src/features/nav/toggle-inspector.ts`
//! Feature: nav.toggle-inspector. Shows or hides the inspector island, giving the page its room, and back; and
//! chooses which of its two views it shows, the selection or the formatting rules. Offered only while the page of the
//! active tab has something to inspect; the views, on a page that offers Formatting. The choices are one for every
//! tab, and are remembered.

use super::inspector::{has_something_to_inspect, offers_formatting, shown_view};
use super::types::{NavInput, app_plan, app_step, nav_input, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::nav::InspectorView;
use serde_json::json;

/// Whether **Show inspector** or **Hide inspector** is offered: only while the page has something to inspect.
#[must_use]
pub fn is_offered(input: &NavInput) -> bool {
    has_something_to_inspect(&input.active_tab)
}

/// Whether the Formatting view is shown now: the island is shown, on that view.
fn formatting_shown(input: &NavInput) -> bool {
    !input.nav.inspector_hidden && shown_view(input) == InspectorView::Formatting
}

/// Whether a view's command is offered: **Formatting rules** on a page that offers Formatting; **Inspect the
/// selection** there while the Formatting view is shown.
#[must_use]
pub fn is_view_offered(input: &NavInput, view: InspectorView) -> bool {
    if !offers_formatting(&input.active_tab) {
        return false;
    }
    view == InspectorView::Formatting || formatting_shown(input)
}

/// A view asked for: `args.view`, or the variant of a command (`formatting`, `selection`), which toggles Formatting.
struct ViewAsked {
    view: InspectorView,
    /// Formatting asked while it is shown gives the selection: `Ctrl+Shift+F`, **Formatting** in the toolbar.
    toggle: bool,
}

fn view_of(name: Option<&str>) -> Option<InspectorView> {
    match name {
        Some("formatting") => Some(InspectorView::Formatting),
        Some("selection") => Some(InspectorView::Selection),
        _ => None,
    }
}

fn view_asked(answers: &Answers) -> Option<ViewAsked> {
    if let Some(view) = view_of(answers.get("args").and_then(Json::as_str)) {
        return Some(ViewAsked { view, toggle: view == InspectorView::Formatting });
    }
    let args = start_args(answers);
    let view = view_of(args.get("view").and_then(Json::as_str))?;
    Some(ViewAsked { view, toggle: args.get("toggle") == Some(&Json::Bool(true)) })
}

/// The plan of a view asked for: shown, with the island; nothing on a page that does not offer Formatting.
fn view_plan(input: &NavInput, asked: &ViewAsked) -> Outcome {
    if !offers_formatting(&input.active_tab) {
        return run(app_plan("Choose the view of the inspector island", Vec::new(), Vec::new()));
    }
    let view = if asked.view == InspectorView::Formatting && asked.toggle && formatting_shown(input) {
        InspectorView::Selection
    } else {
        asked.view
    };
    let (words, title) = match view {
        InspectorView::Formatting => {
            ("show the Formatting view of the inspector island", "Show the Formatting view of the inspector island")
        }
        InspectorView::Selection => {
            ("show the selection in the inspector island", "Show the selection in the inspector island")
        }
    };
    let step = app_step(words, "nav.set-inspector", json!({ "hidden": false, "view": view }));
    run(app_plan(title, vec![step], Vec::new()))
}

/// The plan for the nav input given: nothing on a page with nothing to inspect.
#[must_use]
pub fn plan_for(input: &NavInput, answers: &Answers) -> Outcome {
    if let Some(asked) = view_asked(answers) {
        return view_plan(input, &asked);
    }
    if !is_offered(input) {
        return run(app_plan("Show or hide the inspector island", Vec::new(), Vec::new()));
    }
    let hidden = start_args(answers).get("hidden").and_then(Json::as_bool).unwrap_or(!input.nav.inspector_hidden);
    let words = if hidden { "hide the inspector island" } else { "show the inspector island" };
    let title = if hidden { "Hide the inspector island" } else { "Show the inspector island" };
    run(app_plan(title, vec![app_step(words, "nav.set-inspector", json!({ "hidden": hidden }))], Vec::new()))
}

/// Hides the inspector island when it is shown, shows it when it is hidden; `args.hidden` asks for one of the two.
/// `args.view` shows a view of the island, and the island with it; with `args.toggle`, Formatting asked while it is
/// shown gives the selection. The variants `formatting` and `selection` are the commands **Formatting rules** and
/// **Inspect the selection**.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(plan_for(&nav_input(&context.state), answers))
}

/// The feature, as the runner starts it.
pub const TOGGLE_INSPECTOR: OperationFeature = OperationFeature { id: "nav.toggle-inspector", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::nav::inspector::{InspectorBody, InspectorView as IslandView, view};
    use crate::nav::testing::{app, input, keys_of, local, nav_with, orders_tab, outcome_json};
    use crate::nav::types::{ActiveTab, Inspection};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::nav::NavState;

    fn keys_tab() -> ActiveTab {
        ActiveTab {
            inspection: Some(Inspection {
                selected: 0,
                title: None,
                empty_line: String::new(),
                loading_since: None,
                error: None,
            }),
            ..ActiveTab::of(keys_of(&local(), 0, None))
        }
    }

    fn with_nav(active_tab: ActiveTab, nav: NavState) -> NavInput {
        NavInput { connections: vec![local()], active_tab, nav, ..input() }
    }

    fn steps(outcome: &Outcome) -> Json {
        outcome_json(outcome)["plan"]["steps"].clone()
    }

    mod nav_toggle_inspector {
        use super::*;

        #[test]
        fn ctrl_shift_b_on_a_collection_tab_hides_the_island_and_again_shows_it() {
            let commands = crate::nav::commands::commands();
            let found = commands.iter().find(|each| each.id == "nav.toggle-inspector").unwrap();
            assert_eq!(found.key.as_deref(), Some("Ctrl+Shift+B"));
            let shown = with_nav(orders_tab(), nav_with());
            assert_eq!(
                steps(&plan_for(&shown, &first_answers(Json::Null))),
                json!([{
                    "kind": "app",
                    "text": "hide the inspector island",
                    "action": "nav.set-inspector",
                    "args": { "hidden": true }
                }])
            );
            let hidden = with_nav(orders_tab(), NavState { inspector_hidden: true, ..nav_with() });
            let again = steps(&plan_for(&hidden, &first_answers(Json::Null)));
            assert_eq!(again[0]["text"], "show the inspector island");
            assert_eq!(again[0]["args"], json!({ "hidden": false }));
        }

        #[test]
        fn ctrl_shift_b_on_home_does_nothing() {
            assert!(!is_offered(&input()));
            let outcome = plan_for(&input(), &first_answers(Json::Null));
            assert_eq!(outcome_json(&outcome)["kind"], "run");
            assert_eq!(steps(&outcome), json!([]));
        }

        #[test]
        fn is_offered_on_a_collection_tab_as_the_main_process_knows_it_without_the_inspection_of_the_window() {
            let known = ActiveTab { inspection: None, ..orders_tab() };
            assert!(is_offered(&with_nav(known, nav_with())));
        }

        #[test]
        fn with_the_island_hidden_show_inspector_is_offered_on_a_keys_tab() {
            let nav =
                NavInput { active_tab: keys_tab(), nav: NavState { inspector_hidden: true, ..nav_with() }, ..input() };
            assert!(is_offered(&nav));
        }

        fn formatting_shown() -> NavInput {
            with_nav(orders_tab(), NavState { inspector_view: InspectorView::Formatting, ..nav_with() })
        }

        #[test]
        fn formatting_in_the_toolbar_of_shop_orders_shows_the_formatting_view_a_second_click_shows_the_selection_view()
        {
            let asked = first_answers(json!({ "view": "formatting", "toggle": true }));
            let nav = NavInput { active_tab: orders_tab(), ..input() };
            assert_eq!(
                steps(&plan_for(&nav, &asked)),
                json!([{
                    "kind": "app",
                    "text": "show the Formatting view of the inspector island",
                    "action": "nav.set-inspector",
                    "args": { "hidden": false, "view": "formatting" }
                }])
            );
            let second = steps(&plan_for(&formatting_shown(), &asked));
            assert_eq!(second[0]["text"], "show the selection in the inspector island");
            assert_eq!(second[0]["args"]["view"], "selection");
        }

        #[test]
        fn ctrl_shift_f_on_a_keys_tab_and_on_home_does_nothing_and_go_to_lists_no_formatting_rules_there() {
            let commands = crate::nav::commands::commands();
            let found = commands.iter().find(|each| each.id == "nav.toggle-inspector:formatting").unwrap();
            assert_eq!(found.key.as_deref(), Some("Ctrl+Shift+F"));
            for active_tab in [keys_tab(), ActiveTab::of(app("home"))] {
                let nav = NavInput { active_tab, ..input() };
                assert!(!is_view_offered(&nav, InspectorView::Formatting));
                assert_eq!(steps(&plan_for(&nav, &first_answers(json!("formatting")))), json!([]));
            }
            assert!(is_view_offered(&NavInput { active_tab: orders_tab(), ..input() }, InspectorView::Formatting));
        }

        #[test]
        fn inspect_the_selection_is_offered_only_while_the_formatting_view_is_shown() {
            assert!(!is_view_offered(&NavInput { active_tab: orders_tab(), ..input() }, InspectorView::Selection));
            assert!(is_view_offered(&formatting_shown(), InspectorView::Selection));
        }

        #[test]
        fn ctrl_shift_b_with_the_formatting_view_shown_hides_the_island_again_it_shows_it_on_the_formatting_view() {
            let first = steps(&plan_for(&formatting_shown(), &first_answers(Json::Null)));
            assert_eq!(first[0]["text"], "hide the inspector island");
            assert_eq!(first[0]["args"], json!({ "hidden": true }));
            let nav = NavState { inspector_view: InspectorView::Formatting, inspector_hidden: true, ..nav_with() };
            let hidden = NavInput { active_tab: orders_tab(), nav, ..input() };
            let again = steps(&plan_for(&hidden, &first_answers(Json::Null)));
            assert_eq!(again[0]["args"], json!({ "hidden": false }));
            let shown_again = NavInput { nav: NavState { inspector_hidden: false, ..hidden.nav.clone() }, ..hidden };
            assert!(matches!(view(&shown_again), IslandView::Shown { body: InspectorBody::Formatting, .. }));
        }

        #[test]
        fn with_the_island_hidden_formatting_rules_shows_it_on_the_formatting_view() {
            let nav = NavState { inspector_hidden: true, inspector_view: InspectorView::Formatting, ..nav_with() };
            let hidden = NavInput { active_tab: orders_tab(), nav, ..input() };
            let found = steps(&plan_for(&hidden, &first_answers(json!("formatting"))));
            assert_eq!(found[0]["args"], json!({ "hidden": false, "view": "formatting" }));
        }
    }
}
