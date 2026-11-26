//! Ported from `src/features/home/show.ts`
//! Feature: home.show
//!
//! The Home page: with no saved connection the welcome, **Add connection** and **Import connections…**; otherwise the
//! row of the filter, **Jump back in** and the cards by folder. Showing it connects nothing. `view` says what the page
//! shows; `open` is what **Home** of the rail, `Alt+Home` and Go to start: it opens the Home tab, and it carries the
//! choices the page remembers (the engine chosen, the folders collapsed).

use super::connections::{ConnectionsInput, ConnectionsView, view as connections_view};
use super::jump_back_in::{JumpBackIn, view as jump_back_in_view};
use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::palette::EngineChoice;
use serde::Serialize;
use serde_json::json;

/// A button of Home that starts a feature of the connection area.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct HomeButton {
    /// Its label.
    pub label: &'static str,
    /// The feature it starts.
    pub feature: &'static str,
    /// Its element, written whole.
    pub element: &'static str,
}

/// One engine of the filter row, with the number of connections that pass the text.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct EngineButton {
    /// The engine.
    pub engine: EngineChoice,
    /// Its label.
    pub label: &'static str,
    /// The number of connections that pass the text.
    pub count: usize,
    /// Whether it is the one chosen.
    pub chosen: bool,
}

/// The row of the filter.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeFilter {
    /// *Filter connections*.
    pub placeholder: &'static str,
    /// *Filter connections*.
    pub label: &'static str,
    /// `home.filter@home`.
    pub element: &'static str,
    /// None when the saved connections are all of one engine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engines: Option<Vec<EngineButton>>,
    /// *Engines*.
    pub engines_label: &'static str,
    /// *Clear filter*.
    pub clear: &'static str,
}

/// **More**, and its entries.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct HomeMore {
    /// *More*.
    pub label: &'static str,
    /// Its entries.
    pub entries: Vec<HomeButton>,
}

/// What Home shows.
#[allow(clippy::large_enum_variant, reason = "one view is made each time the page is drawn, and never kept")]
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum HomeView<'a> {
    /// The welcome, with no saved connection.
    Welcome {
        /// *Welcome to Datardo*.
        title: &'static str,
        /// *A client for MongoDB and Redis. Add a connection to begin.*
        line: &'static str,
        /// **Add connection**.
        add: HomeButton,
        /// **Import connections…**.
        import: HomeButton,
    },
    /// Home with saved connections.
    Connections {
        /// The row of the filter.
        filter: HomeFilter,
        /// **Add connection**.
        add: HomeButton,
        /// **More**.
        more: HomeMore,
        /// **Jump back in**, when there is a recent place.
        #[serde(skip_serializing_if = "Option::is_none")]
        jump_back_in: Option<JumpBackIn>,
        /// **Connections**.
        connections: ConnectionsView<'a>,
    },
}

/// What the page is drawn from: the app's state and the text typed in the filter.
#[derive(Clone, Copy, Debug)]
pub struct HomeInput<'a> {
    /// The app's state.
    pub state: &'a AppState,
    /// The text typed in the filter.
    pub typed: &'a str,
}

const ADD_BUTTON: HomeButton =
    HomeButton { label: text::ADD_CONNECTION, feature: "connection.add", element: "connection.add@home" };
const IMPORT_BUTTON: HomeButton =
    HomeButton { label: text::IMPORT_CONNECTIONS, feature: "connection.import", element: "connection.import@home" };
const EXPORT_BUTTON: HomeButton =
    HomeButton { label: text::EXPORT_CONNECTIONS, feature: "connection.export", element: "connection.export@home" };

const ENGINE_CHOICES: [EngineChoice; 3] = [EngineChoice::All, EngineChoice::Mongodb, EngineChoice::Redis];

/// The label of an engine of the filter (`text.filter.engine[engine]`).
fn engine_label(engine: EngineChoice) -> &'static str {
    match engine {
        EngineChoice::All => text::filter::engine::ALL,
        EngineChoice::Mongodb => text::filter::engine::MONGODB,
        EngineChoice::Redis => text::filter::engine::REDIS,
    }
}

/// Feature: home.show. What the Home page shows.
#[must_use]
pub fn view<'a>(input: &HomeInput<'a>) -> HomeView<'a> {
    let state = input.state;
    if state.connections.saved.is_empty() {
        return HomeView::Welcome {
            title: text::welcome::TITLE,
            line: text::welcome::LINE,
            add: ADD_BUTTON,
            import: IMPORT_BUTTON,
        };
    }
    let connections = connections_view(&ConnectionsInput { state, typed: input.typed });
    let filtered = &connections.filtered;
    let chosen = if filtered.engines_shown { state.palette.home.engine } else { EngineChoice::All };
    let engines = filtered.engines_shown.then(|| {
        ENGINE_CHOICES
            .into_iter()
            .map(|engine| EngineButton {
                engine,
                label: engine_label(engine),
                count: match engine {
                    EngineChoice::All => filtered.counts.all,
                    EngineChoice::Mongodb => filtered.counts.mongodb,
                    EngineChoice::Redis => filtered.counts.redis,
                },
                chosen: engine == chosen,
            })
            .collect()
    });
    HomeView::Connections {
        filter: HomeFilter {
            placeholder: text::filter::PLACEHOLDER,
            label: text::filter::LABEL,
            element: "home.filter@home",
            engines,
            engines_label: text::filter::ENGINES,
            clear: text::filter::CLEAR,
        },
        add: ADD_BUTTON,
        more: HomeMore { label: text::MORE, entries: vec![IMPORT_BUTTON, EXPORT_BUTTON] },
        jump_back_in: jump_back_in_view(state),
        connections,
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
    use crate::home::card::{CardInput, view as card_view};
    use crate::home::forget_recent::FEATURE as FORGET_RECENT;
    use crate::home::jump_back_in::view as jump_back_in;
    use crate::home::testing::{cards, harness};
    use crate::palette::testing::{PaletteHarness, home, orders, users};
    use crate::tab::testing::{keys, local};
    use datardo_shared::connection::ConnectionStateName;
    use datardo_shared::json::to_json;
    use datardo_shared::state::connections::LiveConnection;
    use datardo_shared::state::tabs::{TabShows, TabsEvent};

    fn shown(h: &PaletteHarness, typed: &str) -> Json {
        to_json(&view(&HomeInput { state: &h.tabs.state, typed }))
    }

    mod home_show {
        use super::*;

        #[test]
        fn the_first_start_shows_the_welcome_add_connection_and_import_connections_and_no_filter() {
            let shown = shown(&harness(Vec::new()), "");
            assert_eq!(shown["kind"], json!("welcome"));
            assert_eq!(shown["title"], json!("Welcome to Datardo"));
            assert_eq!(shown["line"], json!("A client for MongoDB and Redis. Add a connection to begin."));
            assert_eq!(
                shown["add"],
                json!({ "label": "Add connection", "feature": "connection.add", "element": "connection.add@home" })
            );
            assert_eq!(shown["import"]["label"], json!("Import connections…"));
            assert_eq!(shown["import"]["element"], json!("connection.import@home"));
            assert_eq!(shown.get("filter"), None);
        }

        #[test]
        fn when_a_connection_is_saved_home_shows_its_card_and_the_welcome_is_gone_removing_the_last_brings_it_back() {
            let mut h = harness(Vec::new());
            h.tabs.state.connections.saved.push(local());
            assert_eq!(shown(&h, "")["kind"], json!("connections"));
            h.tabs.state.connections.saved.retain(|each| each.saved.id != local().saved.id);
            assert_eq!(shown(&h, "")["kind"], json!("welcome"));
        }

        #[test]
        fn with_saved_connections_home_shows_the_filter_row_jump_back_in_when_something_was_opened_and_connections() {
            let mut h = harness(cards());
            assert_eq!(shown(&h, "").get("jumpBackIn"), None);
            h.open(&orders());
            let shown = shown(&h, "");
            assert_eq!(shown["kind"], json!("connections"));
            assert_eq!(shown["filter"]["placeholder"], json!("Filter connections"));
            assert_eq!(shown["filter"]["element"], json!("home.filter@home"));
            assert_eq!(shown["jumpBackIn"]["heading"], json!("Jump back in"));
            assert_eq!(shown["connections"]["heading"], json!("Connections"));
        }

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

        #[test]
        fn a_connection_that_fails_while_home_is_shown_shows_failed_on_its_card() {
            let mut h = harness(cards());
            let live = LiveConnection {
                state: ConnectionStateName::Failed,
                reason: Some("refused".to_owned()),
                server: None,
                latency_ms: None,
            };
            h.tabs.state.connections.live.insert(local().saved.id.as_str(), live);
            let connection = local();
            let card = card_view(&CardInput {
                connections: &h.tabs.state.connections,
                current: None,
                connection: &connection,
            });
            let card = to_json(&card);
            assert_eq!(card["state"]["text"], json!("Failed"));
            assert_eq!(card["state"]["line"], json!("refused"));
        }

        /// Datardo's own check: the page and the plans give the JSON the TypeScript gives (`scripts/fixtures/home.ts`).
        #[test]
        fn writes_home_and_the_plans_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/home/home.json")).unwrap();
            assert_eq!(shown(&harness(Vec::new()), ""), expected["welcome"]);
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
            assert_eq!(shown(&h, ""), expected["home"]);
            assert_eq!(shown(&h, "cache"), expected["filtered"]);
            assert_eq!(to_json(&jump_back_in(&h.tabs.state)), expected["jumpBackIn"]);

            let planned = |feature: OperationFeature, args: Json| {
                let context = h.tabs.context(feature.id);
                to_json(&(feature.plan)(&context, &datardo_shared::feature::first_answers(args)).unwrap())
            };
            let key = jump_back_in(&h.tabs.state)
                .and_then(|part| part.items.into_iter().find(|item| item.title == "users"))
                .map(|item| item.key)
                .unwrap_or_default();
            assert_eq!(planned(FORGET_RECENT, json!({ "key": key })), expected["forget"]);
            assert_eq!(planned(FORGET_RECENT, json!({ "key": "nothing" })), expected["forgetMissing"]);
            assert_eq!(planned(FORGET_RECENT, json!({ "all": true })), expected["clear"]);
            assert_eq!(planned(OPEN, json!({ "engine": "redis" })), expected["engine"]);
            assert_eq!(planned(OPEN, json!({ "folder": "Live", "collapsed": true })), expected["collapse"]);
            assert_eq!(planned(OPEN, json!({ "folder": "Live", "collapsed": false })), expected["expand"]);
            assert_eq!(planned(OPEN, Json::Null), expected["show"]);
        }

        /// What the card says of the filter: `{ engine }` remembers the engine chosen, and the filter row shows it.
        #[test]
        fn choosing_redis_shows_home_with_redis_chosen() {
            let mut h = harness(cards());
            crate::home::testing::start(&mut h, OPEN, json!({ "engine": "redis" }));
            let shown = shown(&h, "");
            let chosen: Vec<&Json> = shown["filter"]["engines"]
                .as_array()
                .map(|engines| {
                    engines.iter().filter(|engine| engine["chosen"] == true).map(|engine| &engine["label"]).collect()
                })
                .unwrap_or_default();
            assert_eq!(chosen, [&json!("Redis")]);
        }
    }
}
