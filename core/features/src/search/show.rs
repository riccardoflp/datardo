//! Ported from `src/features/search/show.ts`
//! Feature: search.show
//!
//! The Search documents page: one page tab per MongoDB connection where the user types a text, chooses where to look
//! for it, and gets the documents that contain it, grouped by collection, while the collections are still being read.
//! The window draws the page (`src/features/search/show.ts`); `plan` is what the rail, the tree, Go to and the tool
//! `open_search` start: the tab of the page, with the scope of the node it was started on, and the search the tool asks
//! for.
//!
//! The text, the mode, the scope and the options (`SearchInput`) are kept with the tab and restored with it; the
//! results are not.
use super::model::page::{input_choices, input_json, input_of};
use super::text::{self, Wanted, wanted};
use super::types::{READ_LIMITS, SearchInput, SearchMode};
use crate::nav::types::{app_plan, app_step, start_args};
use crate::palette::sources::connection_page_shows;
use crate::tab::open::{OpenRequest, plan_of};
use crate::tree::list_databases::database_of_address;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Plan, Undo, refuse, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::TabMemory;
use datardo_shared::target::Target;
use serde_json::json;

/// The page's name in its tab: **Search documents**.
pub const SEARCH_PAGE: &str = "search";

/// The app action that sets the scope of the open page to a node of the tree, without starting a search.
pub const SET_SCOPE_ACTION: &str = "search.set-scope";

/// The app action that fills the page and starts its search (the tool `open_search`).
pub const START_ACTION: &str = "search.start";

/// The app action that starts a search of a tab with what the page shows, stopping the one that runs.
pub const RUN_ACTION: &str = "search.run";

/// The app action that stops the search of a tab: **Stop**, `Esc`.
pub const STOP_ACTION: &str = "search.stop";

fn connection_of(context: &Context, args: &JsonObject) -> Option<ConnectionId> {
    let id = match args.get("connection").and_then(Json::as_str) {
        Some(named) => Some(ConnectionId::from(named)),
        None => context.target.connection().or(context.state.nav.current.as_ref()).cloned(),
    }?;
    let saved = saved_connection(&context.state.connections, &id)?;
    (saved.saved.engine == EngineName::Mongodb).then_some(id)
}

/// The scope of the node the page was started on: a database, or a collection or view with only it ticked.
struct NodeScope {
    database: String,
    collections: Vec<String>,
}

fn node_scope(context: &Context, args: &JsonObject) -> Option<NodeScope> {
    let target = &context.target;
    let database = match args.get("database").and_then(Json::as_str) {
        Some(database) => database.to_owned(),
        None => match target {
            Target::Database { database, .. } | Target::Collection { database, .. } => database.clone(),
            // The database of a Redis target is a number, not a name.
            _ => return None,
        },
    };
    let collection = match args.get("collection").and_then(Json::as_str) {
        Some(collection) => Some(collection.to_owned()),
        None => match target {
            Target::Collection { collection, .. } => Some(collection.clone()),
            _ => None,
        },
    };
    Some(NodeScope { database, collections: collection.into_iter().collect() })
}

fn search_of(value: Option<&Json>) -> Option<SearchInput> {
    let fields = value?.as_object()?;
    let typed = fields.get("text")?.as_str()?;
    let read =
        READ_LIMITS.into_iter().find(|limit| fields.get("read").and_then(Json::as_f64) == Some(f64::from(*limit)));
    let database = fields.get("database").and_then(Json::as_str).map(str::to_owned);
    let collections = match (&database, fields.get("collections").and_then(Json::as_array)) {
        (Some(_), Some(names)) => names.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let regex =
        fields.get("regex") == Some(&Json::Bool(true)) || fields.get("mode").and_then(Json::as_str) == Some("regex");
    Some(SearchInput {
        text: typed.to_owned(),
        mode: if regex { SearchMode::Regex } else { SearchMode::Contains },
        database,
        collections,
        match_case: fields.get("matchCase") == Some(&Json::Bool(true)),
        field_names: fields.get("fieldNames") == Some(&Json::Bool(true)),
        views: fields.get("views") == Some(&Json::Bool(true)),
        read: read.unwrap_or(0),
    })
}

fn nothing_written(mut plan: Plan) -> Plan {
    plan.undo = Undo::Cannot { cannot: text::show::NOTHING_WRITTEN.to_owned() };
    plan
}

fn page_request(connection: &ConnectionId, memory: Option<TabMemory>) -> OpenRequest {
    OpenRequest {
        shows: connection_page_shows(connection, SEARCH_PAGE),
        background: false,
        section: None,
        memory,
        draft: None,
    }
}

/// Feature: search.show — the tab of the page of the connection (one per connection); started on a database, a
/// collection or a view, the page's scope is set to it without starting a search; started with `{ search }` by the
/// tool `open_search`, the page is filled and the search starts, unless the text cannot be searched.
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let Some(connection) = connection_of(context, &args) else {
        return Ok(run(nothing_written(app_plan(text::TITLE, Vec::new(), Vec::new()))));
    };
    if let Some(page) = page_plan(context, &connection, &args) {
        return Ok(page);
    }
    let search = search_of(args.get("search"));
    if let Some(search) = &search
        && let Wanted::Error { message } = wanted(&search.text, search.mode, search.match_case)
    {
        return Ok(refuse("search.show/text", message));
    }
    let opened = plan_of(&context.state, &page_request(&connection, None));
    let Outcome::Run { plan: mut opened } = opened else {
        return Ok(opened);
    };
    let scope = node_scope(context, &args);
    match (&search, scope) {
        (None, Some(scope)) => {
            let name = match scope.collections.first() {
                None => scope.database.clone(),
                Some(only) => format!("{}.{only}", scope.database),
            };
            let scope_args = json!({ "connection": connection.as_str(), "database": scope.database, "collections": scope.collections });
            opened.steps.push(app_step(&text::show::scope_step(&name), SET_SCOPE_ACTION, scope_args));
        }
        (Some(search), _) => {
            let step_text = text::show::start_step(js_trim(&search.text));
            opened.steps.push(app_step(&step_text, START_ACTION, start_args_of(&connection, search)));
        }
        (None, None) => {}
    }
    Ok(Outcome::Run { plan: opened })
}

/// What the page itself starts: `{ tab, run }`, a search with what it shows (`Enter`, **Search**); `{ tab, stop }`,
/// **Stop** and `Esc`; `{ choices }`, the input kept with the tab once it settles.
fn page_plan(context: &Context, connection: &ConnectionId, args: &JsonObject) -> Option<Outcome> {
    let tab = args.get("tab").and_then(Json::as_str);
    if let (Some(tab), Some(asked)) = (tab, args.get("run")) {
        let input = input_of(asked);
        let step_args = json!({
            "tab": tab,
            "connection": connection.as_str(),
            "input": input_json(&input),
            "fallback": fallback_of(context, connection),
        });
        let step = app_step(&text::show::start_step(js_trim(&input.text)), RUN_ACTION, step_args);
        return Some(run(nothing_written(app_plan(text::TITLE, vec![step], Vec::new()))));
    }
    if let Some(tab) = tab
        && args.get("stop") == Some(&Json::Bool(true))
    {
        let step = app_step(text::show::STOP_STEP, STOP_ACTION, json!({ "tab": tab }));
        return Some(run(nothing_written(app_plan(text::TITLE, vec![step], Vec::new()))));
    }
    // `typeof choices === 'object' && choices !== null`: an array is an object too.
    let choices = args.get("choices").filter(|choices| choices.is_object() || choices.is_array())?;
    let kept = input_choices(&input_of(choices));
    let memory = TabMemory { choices: Some(kept), ..TabMemory::default() };
    Some(plan_of(&context.state, &page_request(connection, Some(memory))))
}

/// The database searched alone when the user may not list the databases: the one the connection string names.
fn fallback_of(context: &Context, connection: &ConnectionId) -> String {
    let address = saved_connection(&context.state.connections, connection)
        .and_then(|saved| saved.address.as_deref())
        .unwrap_or_default();
    database_of_address(address).unwrap_or_else(|| "test".to_owned())
}

/// `JSON.parse(JSON.stringify({ connection, input: search }))`: the keys of the input in the order the TypeScript
/// spreads them over `firstInput`, the database last.
fn start_args_of(connection: &ConnectionId, search: &SearchInput) -> Json {
    let mut input = JsonObject::new();
    input.insert("text".to_owned(), json!(search.text));
    input.insert("mode".to_owned(), json!(search.mode.as_str()));
    input.insert("collections".to_owned(), json!(search.collections));
    input.insert("matchCase".to_owned(), json!(search.match_case));
    input.insert("fieldNames".to_owned(), json!(search.field_names));
    input.insert("views".to_owned(), json!(search.views));
    input.insert("read".to_owned(), json!(search.read));
    if let Some(database) = &search.database {
        input.insert("database".to_owned(), json!(database));
    }
    json!({ "connection": connection.as_str(), "input": Json::Object(input) })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "search.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::model::page::{input_choices, input_json};
    use crate::search::testing::{cache, context_on, local};
    use crate::search::types::first_input;
    use datardo_shared::feature::{AppStep, StartedBy, Step, first_answers};
    use datardo_shared::ids::TabId;
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::Tab;
    use std::sync::Arc;

    fn plan_steps(context: &Context, args: Json) -> Vec<Step> {
        match plan(context, &first_answers(args)).unwrap() {
            Outcome::Run { plan } => plan.steps,
            other => panic!("Expected a plan, got {other:?}"),
        }
    }

    fn app_steps(context: &Context, args: Json) -> Vec<AppStep> {
        plan_steps(context, args)
            .into_iter()
            .map(|step| match step {
                Step::App(step) => step,
                other => panic!("Expected an app step, got {other:?}"),
            })
            .collect()
    }

    fn actions(steps: &[AppStep]) -> Vec<&str> {
        steps.iter().map(|step| step.action.as_str()).collect()
    }

    fn on_target(feature: &str, target: Target) -> Context {
        let mut context = context_on(feature);
        context.target = target;
        context
    }

    fn with_search_tab(mut context: Context) -> Context {
        let tab: Tab = serde_json::from_value(json!({
            "id": "t1",
            "shows": { "kind": "page", "connection": local().saved.id, "page": "search", "title": "Search documents" },
            "lastActive": 0,
            "loaded": true,
        }))
        .unwrap();
        let mut state = (*context.state).clone();
        state.tabs.tabs = vec![tab];
        state.tabs.active = Some(TabId::from("t1"));
        context.state = Arc::new(state);
        context
    }

    /// The input of `test/unit/search/page.test.ts`.
    fn mario_input() -> SearchInput {
        SearchInput {
            text: "mario".to_owned(),
            database: Some("shop".to_owned()),
            collections: vec!["orders".to_owned()],
            read: 1000,
            ..first_input()
        }
    }

    mod search_show {
        use super::*;

        #[test]
        fn opens_one_tab_titled_search_documents_in_the_group_of_local_from_the_rail_and_makes_it_active_again_after() {
            let steps = app_steps(&context_on("search.show"), json!({}));
            assert_eq!(steps[0].action, "tab.open");
            assert_eq!(steps[0].args["shows"]["kind"], json!("page"));
            assert_eq!(steps[0].args["shows"]["connection"], json!(local().saved.id));
            assert_eq!(steps[0].args["shows"]["page"], json!("search"));
            assert_eq!(steps[0].args["shows"]["title"], json!("Search documents"));
            let again = app_steps(&with_search_tab(context_on("search.show")), json!({}));
            assert_eq!(actions(&again), ["tab.activate"]);
            assert_eq!(again[0].args["tab"], json!("t1"));
        }

        #[test]
        fn sets_in_to_shop_with_only_orders_ticked_from_the_collection_orders_and_starts_no_search() {
            let target = Target::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let steps = app_steps(&on_target("search.show", target), json!({}));
            assert_eq!(actions(&steps), ["tab.open", "search.set-scope"]);
            assert_eq!(
                steps[1].args,
                json!({ "connection": local().saved.id, "database": "shop", "collections": ["orders"] })
            );
        }

        #[test]
        fn only_changes_the_scope_of_the_open_page_from_another_database_while_a_search_runs() {
            let target = Target::Database { connection: local().saved.id, database: "crm".to_owned() };
            let steps = app_steps(&with_search_tab(on_target("search.show", target)), json!({}));
            assert_eq!(actions(&steps), ["tab.activate", "search.set-scope"]);
            assert_eq!(steps[1].args, json!({ "connection": local().saved.id, "database": "crm", "collections": [] }));
        }

        #[test]
        fn opens_nothing_on_a_redis_connection() {
            let target = Target::Connection { connection: cache().saved.id };
            assert_eq!(app_steps(&on_target("search.show", target), json!({})), Vec::new());
        }

        #[test]
        fn ticks_the_excluded_collection_logs_from_its_node_and_sets_in_to_the_excluded_database_archive() {
            let with_exclusions = |mut context: Context| {
                let mut state = (*context.state).clone();
                for each in &mut state.connections.saved {
                    if each.saved.id == local().saved.id {
                        each.saved.exclusions = Some(vec!["archive".into(), "shop.logs".into()]);
                    }
                }
                context.state = Arc::new(state);
                context
            };
            let logs = Target::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "logs".to_owned(),
            };
            let ticked = app_steps(&with_exclusions(on_target("search.show", logs)), json!({}));
            assert_eq!(
                ticked[1].args,
                json!({ "connection": local().saved.id, "database": "shop", "collections": ["logs"] })
            );
            let archive = Target::Database { connection: local().saved.id, database: "archive".to_owned() };
            let whole = app_steps(&with_exclusions(on_target("search.show", archive)), json!({}));
            assert_eq!(
                whole[1].args,
                json!({ "connection": local().saved.id, "database": "archive", "collections": [] })
            );
        }

        #[test]
        fn fills_the_page_and_starts_the_search_for_open_search_and_refuses_a_regular_expression_that_is_not_valid() {
            let mut context = context_on("search.show");
            context.started_by = StartedBy::Mcp;
            let steps = app_steps(&context, json!({ "search": { "text": "mario", "database": "shop" } }));
            assert_eq!(actions(&steps), ["tab.open", "search.start"]);
            let input = &steps[1].args["input"];
            assert_eq!(input["text"], json!("mario"));
            assert_eq!(input["database"], json!("shop"));
            assert_eq!(input["mode"], json!("contains"));
            let refused = plan(&context, &first_answers(json!({ "search": { "text": "([", "regex": true } })));
            assert_eq!(
                to_json(&refused.unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "search.show/text",
                    "message": "Invalid regular expression: /([/: Unterminated character class",
                })
            );
        }

        #[test]
        fn starts_a_search_of_the_tab_in_the_main_process_with_what_the_page_shows_and_stops_it() {
            let context = context_on("search.show");
            let started = plan_steps(&context, json!({ "tab": "t1", "run": input_json(&mario_input()) }));
            assert_eq!(
                to_json(&started),
                json!([{
                    "kind": "app",
                    "text": "search “mario”",
                    "action": "search.run",
                    "args": {
                        "tab": "t1",
                        "connection": local().saved.id,
                        "input": input_json(&mario_input()),
                        "fallback": "app",
                    },
                }])
            );
            let stopped = plan_steps(&context, json!({ "tab": "t1", "stop": true }));
            assert_eq!(
                to_json(&stopped),
                json!([{ "kind": "app", "text": "stop the search", "action": "search.stop", "args": { "tab": "t1" } }])
            );
        }

        #[test]
        fn keeps_the_choices_with_the_tab_of_the_page_which_is_opened_or_made_active() {
            let steps = app_steps(&context_on("search.show"), json!({ "choices": input_json(&mario_input()) }));
            let last = steps.last().map(|step| step.args["memory"]["choices"].clone());
            assert_eq!(last, Some(to_json(&input_choices(&mario_input()))));
        }

        /// Datardo's own check: the plans give the JSON the TypeScript gives (`scripts/fixtures/search-show.ts`).
        #[test]
        fn writes_the_plans_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/search/show.json")).unwrap();
            let planned = |context: &Context, args: Json| to_json(&plan(context, &first_answers(args)).unwrap());
            let context = context_on("search.show");
            assert_eq!(planned(&context, json!({})), expected["rail"]);
            let node = Target::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            assert_eq!(planned(&on_target("search.show", node), json!({})), expected["node"]);
            let mut tool = context_on("search.show");
            tool.started_by = StartedBy::Mcp;
            let search = json!({
                "text": " mario ", "regex": true, "database": "shop", "collections": ["orders", 3], "read": 10000,
            });
            assert_eq!(planned(&tool, json!({ "search": search })), expected["tool"]);
            assert_eq!(planned(&on_target("search.show", Target::App), json!({})), expected["none"]);
            let run = json!({ "tab": "t1", "run": { "text": "mario", "read": 7 } });
            assert_eq!(planned(&context, run), expected["run"]);
            assert_eq!(planned(&context, json!({ "tab": "t1", "stop": true })), expected["stop"]);
            let choices = json!({ "choices": { "text": "mario", "database": "shop" } });
            assert_eq!(planned(&context, choices), expected["choices"]);
        }

        /// Datardo's own check: the input of `search.start` crosses with its keys in the TypeScript's order.
        #[test]
        fn writes_the_arguments_of_search_start_in_the_order_of_the_typescript() {
            let args = json!({ "search": { "text": " mario ", "database": "shop" } });
            let steps = app_steps(&context_on("search.show"), args);
            assert_eq!(steps[1].text, "search “mario”");
            assert_eq!(
                serde_json::to_string(&steps[1].args).unwrap(),
                concat!(
                    r#"{"connection":"c-local","input":{"text":" mario ","mode":"contains","collections":[],"#,
                    r#""matchCase":false,"fieldNames":false,"views":false,"read":0,"database":"shop"}}"#
                )
            );
        }
    }
}
