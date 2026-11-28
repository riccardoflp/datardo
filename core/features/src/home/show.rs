//! Ported from `src/features/home/show.ts`
//! Feature: home.show
//!
//! The Home page: with no saved connection the welcome, **Add connection** and **Import connections…**; otherwise the
//! row of the filter, **Jump back in** and the cards by folder. Showing it connects nothing. The window draws it
//! (`src/features/home/show.ts`); `open` is what **Home** of the rail, `Alt+Home` and Go to start: it opens the Home
//! tab, and it carries the choices the page remembers (the engine chosen, the folders collapsed).

use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::palette::EngineChoice;
use serde_json::json;

/// The label of an engine of the filter (`text.filter.engine[engine]`).
fn engine_label(engine: EngineChoice) -> &'static str {
    match engine {
        EngineChoice::All => text::filter::engine::ALL,
        EngineChoice::Mongodb => text::filter::engine::MONGODB,
        EngineChoice::Redis => text::filter::engine::REDIS,
    }
}

/// The app action that remembers the engine chosen on Home.
pub const CHOOSE_ENGINE_ACTION: &str = "home.choose-engine";
/// The app action that remembers whether a folder of Home is collapsed.
pub const COLLAPSE_FOLDER_ACTION: &str = "home.collapse-folder";

fn engine_choice(value: Option<&Json>) -> Option<EngineChoice> {
    match value.and_then(Json::as_str) {
        Some("all") => Some(EngineChoice::All),
        Some("mongodb") => Some(EngineChoice::Mongodb),
        Some("redis") => Some(EngineChoice::Redis),
        _ => None,
    }
}

/// Opens the Home tab; with `{ engine }` remembers the engine chosen, with `{ folder, collapsed }` whether a folder is
/// collapsed. These choices are kept across starts, in `home.json`.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if let Some(engine) = engine_choice(args.get("engine")) {
        let label = engine_label(engine);
        let step = app_step(&text::steps::engine(label), CHOOSE_ENGINE_ACTION, json!({ "engine": engine }));
        return Ok(run(app_plan(text::plans::ENGINE, vec![step], Vec::new())));
    }
    if let (Some(folder), Some(collapsed)) =
        (args.get("folder").and_then(Json::as_str), args.get("collapsed").and_then(Json::as_bool))
    {
        let title = if collapsed { text::plans::collapse(folder) } else { text::plans::expand(folder) };
        let step_text = if collapsed { text::steps::collapse(folder) } else { text::steps::expand(folder) };
        let step = app_step(&step_text, COLLAPSE_FOLDER_ACTION, json!({ "folder": folder, "collapsed": collapsed }));
        return Ok(run(app_plan(&title, vec![step], Vec::new())));
    }
    let open = After::Open { page: "home".to_owned(), at: None };
    Ok(run(app_plan(text::plans::SHOW, Vec::new(), vec![open])))
}

/// What **Home** of the rail, `Alt+Home` and Go to start.
pub const OPEN: OperationFeature = OperationFeature { id: "home.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::forget_recent::FEATURE as FORGET_RECENT;
    use crate::home::testing::{cards, harness};
    use crate::palette::recent::recent_entries;
    use crate::palette::testing::{home, orders, users};
    use crate::tab::testing::{keys, local};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::{TabShows, TabsEvent};

    mod home_show {
        use super::*;

        #[test]
        fn showing_home_connects_nothing_its_plan_only_opens_the_home_tab() {
            let h = harness(cards());
            let outcome = plan(&h.tabs.context("home.show"), &datardo_shared::feature::first_answers(Json::Null));
            let outcome = to_json(&outcome.unwrap());
            assert_eq!(outcome["kind"], json!("run"));
            assert_eq!(outcome["plan"]["steps"], json!([]));
            assert_eq!(outcome["plan"]["after"], json!([{ "kind": "open", "page": "home" }]));
        }

        #[test]
        fn alt_home_from_a_collection_tab_makes_the_home_tab_active_and_leaves_the_same_connection_current() {
            let mut h = harness(cards());
            h.open(&orders());
            assert_eq!(h.tabs.state.nav.current, Some(local().saved.id));
            h.open(&home());
            assert_eq!(h.tabs.active().as_deref(), Some("Home"));
            assert_eq!(h.tabs.state.nav.current, Some(local().saved.id));
        }

        /// Datardo's own check: the plans give the JSON the TypeScript gives (`scripts/fixtures/home.ts`).
        #[test]
        fn writes_the_plans_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/home/home.json")).unwrap();
            let mut h = harness(cards());
            h.open(&orders());
            h.open(&users());
            h.open(&keys(0, None));
            let playground = TabShows::Playground {
                connection: local().saved.id,
                title: "report.js".to_owned(),
                file: Some("/work/report.js".to_owned()),
            };
            h.open(&playground);
            for title in ["orders", "report.js"] {
                let tab = h.tabs.tab(title).id.clone();
                h.tabs.dispatch(TabsEvent::Closed { tab, key: None, at: 0.0 });
            }

            let planned = |feature: OperationFeature, args: Json| {
                let context = h.tabs.context(feature.id);
                to_json(&(feature.plan)(&context, &datardo_shared::feature::first_answers(args)).unwrap())
            };
            let key = recent_entries(&h.tabs.state)
                .into_iter()
                .find(|entry| entry.title == "users")
                .map(|entry| entry.key)
                .unwrap_or_default();
            assert_eq!(planned(FORGET_RECENT, json!({ "key": key })), expected["forget"]);
            assert_eq!(planned(FORGET_RECENT, json!({ "key": "nothing" })), expected["forgetMissing"]);
            assert_eq!(planned(FORGET_RECENT, json!({ "all": true })), expected["clear"]);
            assert_eq!(planned(OPEN, json!({ "engine": "redis" })), expected["engine"]);
            assert_eq!(planned(OPEN, json!({ "folder": "Live", "collapsed": true })), expected["collapse"]);
            assert_eq!(planned(OPEN, json!({ "folder": "Live", "collapsed": false })), expected["expand"]);
            assert_eq!(planned(OPEN, Json::Null), expected["show"]);
        }

        /// What the card says of the filter: `{ engine }` remembers the engine chosen, which the filter row shows.
        #[test]
        fn choosing_redis_remembers_redis_as_the_engine_chosen() {
            let mut h = harness(cards());
            crate::home::testing::start(&mut h, OPEN, json!({ "engine": "redis" }));
            assert_eq!(h.tabs.state.palette.home.engine, EngineChoice::Redis);
        }
    }
}
