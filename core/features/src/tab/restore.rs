//! Ported from `src/features/tab/restore.ts`
//! Feature: tab.restore. Datardo starts with the tabs it had, in their groups and order, on the tab that was active.
//! While it runs the open tabs are saved 1 second after the last change and when it quits; at start the saved tabs
//! are opened, only the active one loading its page. With `datardo.tab.restore` off only drafts are saved and
//! restored.

use super::text;
use super::types::{StartedWith, started_with, step_name, tab_of_args};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::tabs::{Tab, TabSeed, TabsState, connection_of_shows};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long after the last change the open tabs are saved, in ms (Datardo's choice).
pub const SAVE_DELAY_MS: u64 = 1000;

/// What is saved of the tabs in `session.json`. Never a result, a document, a value, a selection or a secret.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// The tabs in the order of the strip, which keeps the groups in their order.
    pub tabs: Vec<TabSeed>,
    /// The index of the active tab in `tabs`, as the event `restored` takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<i64>,
    /// The connections whose group is collapsed.
    pub collapsed: Vec<ConnectionId>,
}

/// Nothing saved.
pub const EMPTY_SESSION: Session = Session { tabs: Vec::new(), active: None, collapsed: Vec::new() };

fn seed_of(tab: &Tab) -> TabSeed {
    TabSeed {
        shows: tab.shows.clone(),
        section: tab.section.clone(),
        memory: tab.memory.clone(),
        draft: tab.draft.clone(),
    }
}

/// The connections of `collapsed` that still have a tab among `shown`.
fn still_collapsed(collapsed: &[ConnectionId], shown: &[TabSeed]) -> Vec<ConnectionId> {
    collapsed
        .iter()
        .filter(|connection| shown.iter().any(|seed| connection_of_shows(&seed.shows) == Some(*connection)))
        .cloned()
        .collect()
}

/// What is saved of the open tabs. With the setting off, only the tabs that have a draft, since their text would be
/// lost otherwise; no collapsed group and no active tab.
#[must_use]
pub fn session_of(tabs: &TabsState, restore_on: bool) -> Session {
    let kept: Vec<&Tab> = tabs.tabs.iter().filter(|tab| restore_on || tab.draft.is_some()).collect();
    let seeds: Vec<TabSeed> = kept.iter().map(|tab| seed_of(tab)).collect();
    let active = kept.iter().position(|tab| Some(&tab.id) == tabs.active.as_ref());
    Session {
        active: if restore_on { active.and_then(|index| i64::try_from(index).ok()) } else { None },
        collapsed: if restore_on { still_collapsed(&tabs.collapsed, &seeds) } else { Vec::new() },
        tabs: seeds,
    }
}

/// What is restored of a saved session: every tab with the setting on, only the tabs with a draft with it off; never
/// a tab whose connection is no longer saved (`is_saved` is `None` while the connections are not read).
#[must_use]
pub fn restored_session(
    session: &Session,
    restore_on: bool,
    is_saved: Option<&dyn Fn(&ConnectionId) -> bool>,
) -> Session {
    let is_kept = |seed: &TabSeed| -> bool {
        (restore_on || seed.draft.is_some())
            && connection_of_shows(&seed.shows).is_none_or(|connection| is_saved.is_none_or(|saved| saved(connection)))
    };
    let kept: Vec<usize> = (0..session.tabs.len()).filter(|index| is_kept(&session.tabs[*index])).collect();
    let tabs: Vec<TabSeed> = kept.iter().map(|index| session.tabs[*index].clone()).collect();
    // `kept.indexOf(session.tabs[session.active])`: the active seed's place among those kept.
    let active = session
        .active
        .and_then(|active| usize::try_from(active).ok())
        .and_then(|active| kept.iter().position(|index| *index == active));
    Session {
        active: if restore_on { active.and_then(|index| i64::try_from(index).ok()) } else { None },
        collapsed: if restore_on { still_collapsed(&session.collapsed, &tabs) } else { Vec::new() },
        tabs,
    }
}

/// Keeps the draft of a tab with unsaved changes, so that a crash does not lose it (D33): started by the page with
/// `{ tab, draft }`, the draft `{ text, original? }`, or `draft: null` once the changes are saved or dropped.
fn draft_plan(context: &Context, answers: &Answers, draft: &Json) -> Outcome {
    let Some(tab) = tab_of_args(&context.state.tabs, answers) else {
        return run(app_plan(text::plans::RESTORE, Vec::new(), Vec::new()));
    };
    let name = step_name(&context.state, &tab.shows);
    let step_text = if draft.is_null() { text::steps::drop_draft(&name) } else { text::steps::keep_draft(&name) };
    let step = app_step(&step_text, "tab.keep-draft", json!({ "tab": tab.id.as_str(), "draft": draft }));
    run(app_plan(text::plans::RESTORE, vec![step], Vec::new()))
}

/// Saves the open tabs (the variant `save`), opens the saved ones (`start`), or keeps the draft of a tab.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let started = started_with(answers);
    if let StartedWith::Object(args) = started
        && let Some(draft) = args.get("draft")
    {
        return Ok(draft_plan(context, answers, draft));
    }
    let step = if started == StartedWith::Variant("start") {
        app_step(text::steps::OPEN_SAVED, "tab.open-saved", Json::Null)
    } else {
        app_step(text::steps::SAVE_SESSION, "tab.save-session", Json::Null)
    };
    Ok(run(app_plan(text::plans::RESTORE, vec![step], Vec::new())))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tab.restore", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::activate::FEATURE as ACTIVATE;
    use crate::tab::collapse_group::FEATURE as COLLAPSE_GROUP;
    use crate::tab::reorder::FEATURE as REORDER;
    use crate::tab::testing::{Harness, cache_local, document, home, keys, local, orders, users};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::{Draft, TabMemory, TabShows, TabsEvent};

    /// The four tabs of the cards, `users` active, then a quit: what `session.json` keeps.
    fn quit_with_four_tabs() -> Session {
        let mut h = Harness::new();
        for shows in [home(), orders(), users(), keys(0, None), users()] {
            h.open(&shows, false);
        }
        h.quit(true)
    }

    /// A Datardo started with Local and Cache local and the setting given, its tabs restored.
    fn started(restore_on: bool, session: &Session) -> Harness {
        Harness::started(vec![local(), cache_local()], restore_on, session)
    }

    fn playground() -> TabShows {
        TabShows::Playground { connection: local().saved.id, title: "Playground 1".to_owned(), file: None }
    }

    mod tab_restore {
        use super::*;

        #[test]
        fn quitting_with_home_orders_users_and_keys_users_active_starts_again_on_the_same_four_tabs_users_active() {
            let h = started(true, &quit_with_four_tabs());
            assert_eq!(h.titles(), ["Home", "orders", "users", "Keys"]);
            assert_eq!(h.active().as_deref(), Some("users"));
            let paths: Vec<&str> = h.state.nav.history.places.iter().map(|place| place.path.as_str()).collect();
            assert_eq!(paths, ["Local / shop / users"]);
        }

        #[test]
        fn after_that_start_only_the_active_tab_loads_local_connects_cache_local_is_not_reached_until_its_tab_is_shown()
        {
            let h = started(true, &quit_with_four_tabs());
            let loaded: Vec<bool> = h.state.tabs.tabs.iter().map(|tab| tab.loaded).collect();
            assert_eq!(loaded, [false, false, true, false]);
            assert_eq!(h.state.nav.current, Some(local().saved.id));
        }

        #[test]
        fn the_tab_of_orders_restored_with_the_filter_status_paid_shows_that_filter() {
            let mut first = started(true, &EMPTY_SESSION);
            first.open(&orders(), false);
            let tab = first.tab("orders").id.clone();
            let memory = TabMemory { query: Some("{ status: \"paid\" }".to_owned()), ..TabMemory::default() };
            first.dispatch(TabsEvent::Changed {
                tab,
                section: None,
                memory: Some(memory.clone()),
                unsaved: None,
                draft: None,
            });
            let h = started(true, &first.quit(true));
            assert_eq!(h.tab("orders").memory, Some(memory));
        }

        #[test]
        fn with_datardo_tab_restore_off_datardo_starts_with_no_tab_restored_the_home_tab_is_m5() {
            let h = started(false, &quit_with_four_tabs());
            assert!(h.titles().is_empty());
        }

        #[test]
        fn a_draft_of_playground_1_comes_back_marked_as_unsaved_with_the_setting_on_or_off() {
            let mut first = started(false, &EMPTY_SESSION);
            first.open(&orders(), false);
            first.open(&playground(), false);
            let tab = first.tab("Playground 1").id.clone();
            let draft = Some(Some(Draft { text: "db.orders.find()".to_owned(), original: None }));
            first.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved: None, draft });
            let session = first.quit(false);
            for setting in [false, true] {
                let h = started(setting, &session);
                assert_eq!(h.titles(), ["Playground 1"]);
                let tab = h.tab("Playground 1");
                assert_eq!(tab.unsaved, Some(true));
                assert_eq!(tab.draft.as_ref().map(|draft| draft.text.as_str()), Some("db.orders.find()"));
            }
        }

        #[test]
        fn a_tab_of_a_connection_removed_while_datardo_was_closed_is_not_restored_and_no_error_is_shown() {
            let h = Harness::started(vec![local()], true, &quit_with_four_tabs());
            assert_eq!(h.titles(), ["Home", "orders", "users"]);
            assert!(h.state.runner.notifications.is_empty());
        }

        #[test]
        fn a_group_collapsed_when_datardo_quits_is_collapsed_at_the_next_start_tab_collapse_group() {
            let mut first = started(true, &EMPTY_SESSION);
            for shows in [orders(), users(), keys(0, None)] {
                first.open(&shows, false);
            }
            first.start(COLLAPSE_GROUP, json!({ "connection": local().saved.id.as_str() }));
            let h = started(true, &first.quit(true));
            assert_eq!(h.state.tabs.collapsed, [local().saved.id]);
        }

        #[test]
        fn the_order_of_a_group_after_a_drag_is_the_same_after_a_restart_tab_reorder() {
            let mut first = started(true, &quit_with_four_tabs());
            first.start(ACTIVATE, first.on("Keys"));
            let users = first.tab("users").id.clone();
            first.start(REORDER, json!({ "tab": users.as_str(), "to": 0 }));
            let h = started(true, &first.quit(true));
            assert_eq!(h.titles(), ["Home", "users", "orders", "Keys"]);
            assert_eq!(h.active().as_deref(), Some("Keys"));
        }

        #[test]
        fn saves_only_drafts_with_the_setting_off_and_restores_only_those() {
            let h = Harness::new();
            assert_eq!(to_json(&session_of(&h.state.tabs, false)), json!({ "tabs": [], "collapsed": [] }));
            let seed = TabSeed { shows: orders(), section: None, memory: None, draft: None };
            let saved = Session { tabs: vec![seed], active: Some(0), collapsed: Vec::new() };
            assert_eq!(to_json(&restored_session(&saved, false, None)), json!({ "tabs": [], "collapsed": [] }));
        }

        #[test]
        fn plans_save_the_open_tabs_or_at_start_open_the_saved_tabs() {
            let h = Harness::new();
            let save = plan(&h.context("tab.restore"), &datardo_shared::feature::first_answers(json!("save"))).unwrap();
            assert_eq!(Harness::step_texts(&save), ["save the open tabs"]);
            assert_eq!(Harness::step_actions(&save), ["tab.save-session"]);
            let start =
                plan(&h.context("tab.restore"), &datardo_shared::feature::first_answers(json!("start"))).unwrap();
            assert_eq!(Harness::step_texts(&start), ["open the saved tabs"]);
            assert_eq!(Harness::step_actions(&start), ["tab.open-saved"]);
        }

        #[test]
        fn keeps_the_draft_of_a_document_tab_while_it_differs_from_the_document_as_loaded_and_drops_it_after() {
            let mut h = Harness::new();
            h.open(&document("7", Some("{\"$numberInt\":\"7\"}")), false);
            let id = h.tab("orders · 7").id.clone();
            let draft = json!({ "text": "{ _id: 7, a: 2 }", "original": "{\"_id\":7}" });
            h.start(FEATURE, json!({ "tab": id.as_str(), "draft": draft }));
            let tab = to_json(h.tab("orders · 7"));
            assert_eq!(tab["unsaved"], true);
            assert_eq!(tab["draft"], draft);
            h.start(FEATURE, json!({ "tab": id.as_str(), "draft": null }));
            assert_eq!(h.tab("orders · 7").draft, None);
            assert_eq!(h.tab("orders · 7").unsaved, Some(false));
        }
    }

    /// The JSON `session.json` is written from: the tabs, the active one, the collapsed groups, and no secret.
    #[test]
    fn writes_the_session_as_the_typescript_does() {
        let mut h = Harness::four_tabs();
        h.start(COLLAPSE_GROUP, json!({ "connection": "cache-local" }));
        assert_eq!(
            to_json(&h.quit(true)),
            json!({
                "tabs": [
                    { "shows": { "kind": "app", "page": "home" } },
                    { "shows": { "kind": "collection", "connection": "local", "database": "shop", "collection": "orders" } },
                    { "shows": { "kind": "collection", "connection": "local", "database": "shop", "collection": "users" } },
                    { "shows": { "kind": "keys", "connection": "cache-local", "database": 0, "separator": ":" } },
                ],
                "active": 2,
                "collapsed": ["cache-local"],
            })
        );
    }
}
