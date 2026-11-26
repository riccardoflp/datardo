//! Ported from `src/features/search/show.ts`
//! Feature: search.show
//!
//! The Search documents page: one page tab per MongoDB connection where the user types a text, chooses where to look
//! for it, and gets the documents that contain it, grouped by collection, while the collections are still being read.
//! `view` says what the page shows from its state; `plan` is what the rail, the tree, Go to and the tool `open_search`
//! start: the tab of the page, with the scope of the node it was started on, and the search the tool asks for.
//!
//! The text, the mode, the scope and the options (`SearchInput`) are kept with the tab and restored with it; the
//! results are not.

use super::model::groups::{GroupView, GroupsInput, SelectedItem, groups_of};
use super::model::page::{input_choices, input_json, input_of};
use super::model::run::is_running;
use super::model::summary::{empty_text, summary_text};
use super::text::{self, Wanted, wanted};
use super::types::{READ_LIMITS, ReadLimit, SearchInput, SearchMode, SearchRun};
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
use serde::{Deserialize, Serialize};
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

/// A collection or a view of the database chosen in **In**, as the tree island last read it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ListedName {
    /// Its name.
    pub name: String,
    /// Whether it is a view.
    pub view: bool,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPageState {
    /// The connection.
    pub connection: ConnectionId,
    /// What the page searches with.
    pub input: SearchInput,
    /// The databases of the connection, as the tree island last read them.
    pub databases: Vec<String>,
    /// The collections and views of the database of **In**, as the tree island last read them.
    pub collections: Vec<ListedName>,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The last search, or the one that runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<SearchRun>,
    /// Why the last **Search** could not start: a blank text, a regular expression that is not valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The groups folded, by `database.collection`.
    pub folded: Vec<String>,
    /// The item selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<SelectedItem>,
}

/// A choice of a list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Choice<Value> {
    /// Its value.
    pub value: Value,
    /// Its label.
    pub label: String,
}

/// The text field of the search row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TextField {
    /// The text typed.
    pub value: String,
    /// The placeholder of the mode.
    pub placeholder: &'static str,
    /// Whether it has the focus: before the first search.
    pub focused: bool,
}

/// **Mode**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ModeField {
    /// The mode chosen.
    pub value: SearchMode,
    /// Its tooltip.
    pub tooltip: &'static str,
    /// **Contains** and **Regex**.
    pub choices: Vec<Choice<SearchMode>>,
}

/// **Search**, which is **Stop** while a search runs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SearchButton {
    /// Its label.
    pub label: &'static str,
    /// Whether it stops the search.
    pub stops: bool,
}

/// The search row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SearchRow {
    /// The text.
    pub text: TextField,
    /// **Mode**.
    pub mode: ModeField,
    /// **Search** or **Stop**.
    pub button: SearchButton,
}

/// **In**: `''` is **Every database**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct InField {
    /// *In*.
    pub label: &'static str,
    /// The database chosen; `''` for **Every database**.
    pub value: String,
    /// **Every database** and the databases.
    pub choices: Vec<Choice<String>>,
}

/// A choice of **Collections**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CollectionChoice {
    /// Its value: `''` is **All collections**.
    pub value: String,
    /// Its label.
    pub label: String,
    /// Whether it is ticked.
    pub ticked: bool,
    /// Whether it is a view.
    pub view: bool,
}

/// **Collections**, when a database is chosen.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CollectionsField {
    /// *Collections*.
    pub label: &'static str,
    /// **All collections** and the collections.
    pub choices: Vec<CollectionChoice>,
}

/// The scope row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ScopeRow {
    /// **In**.
    #[serde(rename = "in")]
    pub in_: InField,
    /// **Collections**, when a database is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collections: Option<CollectionsField>,
}

/// A check box of the options row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CheckField {
    /// Its label.
    pub label: &'static str,
    /// Whether it is ticked.
    pub checked: bool,
}

/// A check box of the options row, with its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TooltipCheckField {
    /// Its label.
    pub label: &'static str,
    /// Its tooltip.
    pub tooltip: &'static str,
    /// Whether it is ticked.
    pub checked: bool,
}

/// **Views**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ViewsField {
    /// Its label.
    pub label: &'static str,
    /// Its tooltip.
    pub tooltip: &'static str,
    /// Whether it is ticked.
    pub checked: bool,
    /// Whether it can be changed: not while collections are ticked.
    pub enabled: bool,
}

/// **Read**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ReadField {
    /// *Read*.
    pub label: &'static str,
    /// *per collection*.
    pub after: &'static str,
    /// The limit chosen.
    pub value: ReadLimit,
    /// The limits.
    pub choices: Vec<Choice<ReadLimit>>,
}

/// The options row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsRow {
    /// **Match case**.
    pub match_case: CheckField,
    /// **Field names**.
    pub field_names: TooltipCheckField,
    /// **Views**.
    pub views: ViewsField,
    /// **Read**.
    pub read: ReadField,
    /// The summary of the last search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// What the page shows, from the top.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPageView {
    /// The search row.
    pub search_row: SearchRow,
    /// The scope row.
    pub scope_row: ScopeRow,
    /// The options row.
    pub options_row: OptionsRow,
    /// The error line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What the page says when nothing was found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The groups found.
    pub groups: Vec<GroupView>,
    /// Whether the connection is read-only.
    pub read_only: bool,
}

fn scope_row(state: &SearchPageState) -> ScopeRow {
    let SearchInput { database, collections, .. } = &state.input;
    let mut databases = vec![Choice { value: String::new(), label: text::scope::EVERY_DATABASE.to_owned() }];
    databases.extend(state.databases.iter().map(|name| Choice { value: name.clone(), label: name.clone() }));
    let in_ = InField { label: text::scope::IN, value: database.clone().unwrap_or_default(), choices: databases };
    if database.is_none() {
        return ScopeRow { in_, collections: None };
    }
    let all = CollectionChoice {
        value: String::new(),
        label: text::scope::ALL_COLLECTIONS.to_owned(),
        ticked: collections.is_empty(),
        view: false,
    };
    let mut choices = vec![all];
    choices.extend(state.collections.iter().map(|listed| CollectionChoice {
        value: listed.name.clone(),
        label: listed.name.clone(),
        ticked: collections.contains(&listed.name),
        view: listed.view,
    }));
    ScopeRow { in_, collections: Some(CollectionsField { label: text::scope::COLLECTIONS, choices }) }
}

fn options_row(state: &SearchPageState) -> OptionsRow {
    let input = &state.input;
    OptionsRow {
        match_case: CheckField { label: text::options::MATCH_CASE, checked: input.match_case },
        field_names: TooltipCheckField {
            label: text::options::FIELD_NAMES,
            tooltip: text::options::FIELD_NAMES_TOOLTIP,
            checked: input.field_names,
        },
        views: ViewsField {
            label: text::options::VIEWS,
            tooltip: text::options::VIEWS_TOOLTIP,
            checked: input.views,
            // A ticked view is always read: **Views** says nothing while collections are ticked.
            enabled: input.database.is_none() || input.collections.is_empty(),
        },
        read: ReadField {
            label: text::options::READ,
            after: text::options::PER_COLLECTION,
            value: input.read,
            choices: READ_LIMITS
                .into_iter()
                .map(|limit| Choice { value: limit, label: text::options::limits::of(limit).to_owned() })
                .collect(),
        },
        summary: state.run.as_ref().map(summary_text),
    }
}

/// Feature: search.show — what the page shows.
#[must_use]
pub fn view(state: &SearchPageState) -> SearchPageView {
    let input = &state.input;
    let last = state.run.as_ref();
    let running = last.is_some_and(is_running);
    let failed = state.error.clone().or_else(|| last.and_then(|last| last.error.clone()));
    let empty = last.and_then(empty_text);
    let placeholder = match input.mode {
        SearchMode::Contains => text::placeholder::CONTAINS,
        SearchMode::Regex => text::placeholder::REGEX,
    };
    let groups_input = GroupsInput {
        connection: state.connection.clone(),
        read_only: state.read_only,
        folded: state.folded.clone(),
        selected: state.selected.clone(),
    };
    SearchPageView {
        search_row: SearchRow {
            text: TextField { value: input.text.clone(), placeholder, focused: last.is_none() },
            mode: ModeField {
                value: input.mode,
                tooltip: text::mode::TOOLTIP,
                choices: vec![
                    Choice { value: SearchMode::Contains, label: text::mode::CONTAINS.to_owned() },
                    Choice { value: SearchMode::Regex, label: text::mode::REGEX.to_owned() },
                ],
            },
            button: SearchButton { label: if running { text::STOP } else { text::SEARCH }, stops: running },
        },
        scope_row: scope_row(state),
        options_row: options_row(state),
        error: failed,
        empty,
        groups: last.map(|last| groups_of(&groups_input, last)).unwrap_or_default(),
        read_only: state.read_only,
    }
}

/// What `Enter` and **Search** start with: the search, or the message of the error line, and nothing read.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SearchStart {
    /// The search starts.
    Start,
    /// It cannot: the message of the error line.
    Error {
        /// The message.
        message: String,
    },
}

/// What `Enter` and **Search** start with: the search, or the message of the error line, and nothing read.
#[must_use]
pub fn search_start(input: &SearchInput) -> SearchStart {
    match wanted(&input.text, input.mode, input.match_case) {
        Wanted::Error { message } => SearchStart::Error { message },
        Wanted::Wanted { .. } => SearchStart::Start,
    }
}

/// The work in progress on the status line: *Searching “mario” in Local*.
#[must_use]
pub fn progress_text(input: &SearchInput, connection_name: &str) -> String {
    text::progress(js_trim(&input.text), connection_name)
}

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
    use crate::query::mongosh::ejson::JsonObject;
    use crate::search::model::run::{SearchEvent, run_after, start_run};
    use crate::search::scan::{ScanLooking, scan_ended, scan_failed, scanned, start_scan};
    use crate::search::testing::{cache, context_on, document, int, local};
    use crate::search::types::{CollectionScan, SearchCollection, first_input};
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

    fn mario() -> ScanLooking {
        ScanLooking::new(&wanted("mario", SearchMode::Contains, false), false)
    }

    fn collection(name: &str, view: bool) -> SearchCollection {
        SearchCollection {
            database: "shop".to_owned(),
            collection: name.to_owned(),
            view,
            estimate: if view { None } else { Some(50_000.0) },
        }
    }

    fn documents(count: i64, text: &str) -> Vec<JsonObject> {
        (0..count).map(|index| document(json!({ "_id": int(index), "name": text }))).collect()
    }

    /// A collection read to its end, with these documents.
    fn read_whole(name: &str, view: bool, batch: &[JsonObject]) -> CollectionScan {
        scan_ended(&scanned(&start_scan(&collection(name, view)), batch, &mario()), 0)
    }

    #[derive(PartialEq, Eq)]
    enum Ending {
        Done,
        Stopped,
        Running,
    }

    fn searched(input: &SearchInput, scans: &[CollectionScan], ending: &Ending) -> SearchRun {
        let collections = scans.iter().map(|scan| scan.collection.clone()).collect();
        let listed = run_after(
            &start_run(1.0, input, 1000.0),
            &SearchEvent::Listed { search: 1.0, collections, excluded: None, at: 1100.0 },
        );
        let filled = scans.iter().enumerate().fold(listed, |run, (index, scan)| {
            run_after(&run, &SearchEvent::Scanned { search: 1.0, index, scan: scan.clone(), at: 3400.0 })
        });
        if *ending == Ending::Stopped {
            run_after(&filled, &SearchEvent::Stopped { search: 1.0, at: 3400.0 })
        } else {
            filled
        }
    }

    fn page(input: &SearchInput, run: Option<SearchRun>) -> SearchPageState {
        SearchPageState {
            connection: local().saved.id,
            input: input.clone(),
            databases: vec!["crm".to_owned(), "shop".to_owned()],
            collections: vec![
                ListedName { name: "orders".to_owned(), view: false },
                ListedName { name: "recent".to_owned(), view: true },
            ],
            read_only: false,
            run,
            error: None,
            folded: Vec::new(),
            selected: None,
        }
    }

    fn typed() -> SearchInput {
        SearchInput { text: "mario".to_owned(), database: Some("shop".to_owned()), ..first_input() }
    }

    /// The page of `typed` after a search of these collections.
    fn page_after(scans: &[CollectionScan], ending: &Ending) -> SearchPageView {
        view(&page(&typed(), Some(searched(&typed(), scans, ending))))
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
        fn says_type_something_to_search_for_a_blank_text_and_the_engine_error_for_in_regex_mode_reading_nothing() {
            let blank = SearchInput { text: "   ".to_owned(), ..first_input() };
            assert_eq!(
                to_json(&search_start(&blank)),
                json!({ "kind": "error", "message": "Type something to search." })
            );
            let invalid = SearchInput { text: "([".to_owned(), mode: SearchMode::Regex, ..first_input() };
            assert_eq!(
                to_json(&search_start(&invalid)),
                json!({ "kind": "error", "message": "Invalid regular expression: /([/: Unterminated character class" })
            );
            let state =
                SearchPageState { error: Some("Type something to search.".to_owned()), ..page(&first_input(), None) };
            assert_eq!(view(&state).error.as_deref(), Some("Type something to search."));
        }

        #[test]
        fn lists_50_of_62_matching_documents_then_12_more_documents_open_in_collection() {
            let shown = to_json(&page_after(&[read_whole("orders", false, &documents(62, "mario"))], &Ending::Done));
            let group = &shown["groups"][0];
            assert_eq!(group["items"].as_array().map(Vec::len), Some(50));
            assert_eq!(group["head"], json!(["62 documents"]));
            assert_eq!(group["more"]["text"], json!("+12 more documents — "));
            assert_eq!(group["more"]["open"]["label"], json!("Open in collection"));
            assert_eq!(group["more"]["open"]["element"], json!("search.open-in-collection@list"));
            assert_eq!(
                group["open"]["tooltip"],
                json!("Open shop.orders filtered on the matching documents (up to 1,000)")
            );
        }

        #[test]
        fn lists_5_lines_of_a_document_with_8_matches_and_3_more_matches_in_this_document() {
            let mut fields = json!({ "_id": int(1) });
            for name in "abcdefgh".chars() {
                fields[name.to_string()] = json!("mario");
            }
            let shown = to_json(&page_after(&[read_whole("orders", false, &[document(fields)])], &Ending::Done));
            let item = &shown["groups"][0]["items"][0];
            assert_eq!(item["lines"].as_array().map(Vec::len), Some(5));
            assert_eq!(item["moreMatches"], json!("+3 more matches in this document"));
        }

        #[test]
        fn says_14_collections_5_read_and_stopped_after_esc_and_keeps_the_groups_found() {
            let scans: Vec<CollectionScan> = (0..14)
                .map(|index| {
                    let name = format!("c{index:02}");
                    if index < 5 {
                        read_whole(&name, false, &documents(10, if index == 0 { "mario" } else { "x" }))
                    } else {
                        start_scan(&collection(&name, false))
                    }
                })
                .collect();
            let shown = page_after(&scans, &Ending::Stopped);
            assert_eq!(
                shown.options_row.summary.as_deref(),
                Some(
                    "14 collections (5 read) · 50 documents read · 10 documents found in 1 collection · 2.4 s · stopped"
                )
            );
            assert_eq!(shown.groups.iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["c00"]);
            assert_eq!(shown.search_row.button, SearchButton { label: "Search", stops: false });
        }

        #[test]
        fn says_no_document_contains_zzz_at_the_end_and_in_the_collections_read_when_stopped() {
            let input = SearchInput { text: "zzz".to_owned(), ..typed() };
            let none = read_whole("orders", false, &documents(3, "x"));
            let done = view(&page(&input, Some(searched(&input, &[none], &Ending::Done))));
            assert_eq!(done.empty.as_deref(), Some("No document contains “zzz”."));
            let reading = scanned(&start_scan(&collection("orders", false)), &documents(3, "x"), &mario());
            let stopped = view(&page(&input, Some(searched(&input, &[reading], &Ending::Stopped))));
            assert_eq!(stopped.empty.as_deref(), Some("No document contains “zzz” in the collections read."));
        }

        #[test]
        fn counts_a_collection_that_cannot_be_read_as_1_not_readable_and_shows_its_message_in_its_group() {
            let message = "not authorized on shop to execute command { find: \"secret\" }";
            let denied = scan_failed(&start_scan(&collection("secret", false)), message);
            let found = read_whole("orders", false, &documents(2, "mario"));
            let shown = page_after(&[denied, found], &Ending::Done);
            assert!(shown.options_row.summary.unwrap_or_default().contains("1 not readable"));
            assert_eq!(shown.groups[0].head, [message]);
            assert_eq!(shown.groups[1].head, ["2 documents"]);
        }

        #[test]
        fn ends_its_summary_with_2_excluded_0_4_s_when_the_exclusions_of_local_left_2_out() {
            let scan = read_whole("orders", false, &documents(3, "x"));
            let listed = run_after(
                &start_run(1.0, &typed(), 1000.0),
                &SearchEvent::Listed {
                    search: 1.0,
                    collections: vec![scan.collection.clone()],
                    excluded: Some(2.0),
                    at: 1100.0,
                },
            );
            let run =
                run_after(&listed, &SearchEvent::Scanned { search: 1.0, index: 0, scan: scan.clone(), at: 1400.0 });
            assert_eq!(
                view(&page(&typed(), Some(run))).options_row.summary.as_deref(),
                Some("1 collection · 3 documents read · 2 excluded · 0.4 s · done")
            );
            let without = page_after(&[scan], &Ending::Done);
            assert!(!without.options_row.summary.unwrap_or_default().contains("excluded"));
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
        fn disables_views_while_collections_are_ticked() {
            let ticked = SearchInput { collections: vec!["recent".to_owned()], ..typed() };
            assert!(!view(&page(&ticked, None)).options_row.views.enabled);
            assert!(view(&page(&typed(), None)).options_row.views.enabled);
        }

        #[test]
        fn shows_a_document_in_the_inspector_island_on_selection_and_opens_it_read_only_from_a_view() {
            let shown = to_json(&page_after(&[read_whole("recent", true, &documents(1, "mario"))], &Ending::Done));
            let item = &shown["groups"][0]["items"][0];
            assert_eq!(
                item["inspect"],
                json!({
                    "feature": "document.inspect",
                    "args": {
                        "connection": local().saved.id,
                        "database": "shop",
                        "collection": "recent",
                        "id": int(0),
                        "view": true,
                    },
                })
            );
            assert_eq!(item["open"]["args"]["readOnly"], json!(true));
            assert_eq!(item["copy"]["element"], json!("search.copy-id@list"));
            assert_eq!(item["menu"]["open"]["element"], json!("search.open-in-collection@item-menu"));
        }

        #[test]
        fn shows_reading_with_the_documents_read_and_the_estimated_count_while_a_collection_is_read() {
            let mut batch = documents(1199, "x");
            batch.push(document(json!({ "_id": int(9999), "name": "mario" })));
            let reading = scanned(&start_scan(&collection("orders", false)), &batch, &mario());
            let shown = page_after(&[reading], &Ending::Running);
            assert_eq!(shown.groups[0].head, ["1 document", "reading… 1,200 / 50,000"]);
            assert_eq!(shown.search_row.button, SearchButton { label: "Stop", stops: true });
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
        fn shows_the_text_the_mode_the_scope_and_the_options_of_a_restored_tab_with_no_results() {
            let input = SearchInput { mode: SearchMode::Regex, match_case: true, read: 1000, ..typed() };
            let restored = view(&page(&input, None));
            assert_eq!(
                restored.search_row.text,
                TextField {
                    value: "mario".to_owned(),
                    placeholder: "^mario|rossi$  or  /^ma/i  —  Enter searches",
                    focused: true
                }
            );
            assert_eq!(restored.scope_row.in_.value, "shop");
            assert_eq!(restored.options_row.read.value, 1000);
            assert_eq!(restored.options_row.summary, None);
            assert_eq!(restored.groups, Vec::new());
        }

        #[test]
        fn lists_every_database_and_the_databases_in_in_and_all_collections_and_the_collections_of_shop() {
            let shown = view(&page(&typed(), None)).scope_row;
            let labels: Vec<&str> = shown.in_.choices.iter().map(|choice| choice.label.as_str()).collect();
            assert_eq!(labels, ["Every database", "crm", "shop"]);
            let ticked: Vec<String> = shown
                .collections
                .map(|collections| collections.choices)
                .unwrap_or_default()
                .iter()
                .map(|choice| format!("{}{}", choice.label, if choice.ticked { " ✓" } else { "" }))
                .collect();
            assert_eq!(ticked, ["All collections ✓", "orders", "recent"]);
            assert_eq!(view(&page(&first_input(), None)).scope_row.collections, None);
        }

        #[test]
        fn names_the_groups_database_collection_when_in_is_every_database() {
            let input = SearchInput { text: "mario".to_owned(), ..first_input() };
            let scan = read_whole("orders", false, &documents(1, "mario"));
            let shown = view(&page(&input, Some(searched(&input, &[scan], &Ending::Done))));
            assert_eq!(shown.groups[0].name, "shop.orders");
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

        /// Datardo's own check: the page and the plans give the JSON the TypeScript gives
        /// (`scripts/fixtures/search-show.ts`).
        #[test]
        fn writes_the_page_and_the_plans_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/search/show.json")).unwrap();
            let orders = collection("orders", false);
            let secret = SearchCollection { estimate: None, ..collection("secret", false) };
            let batch = [
                document(json!({ "_id": int(1), "name": "mario rossi" })),
                document(json!({ "_id": int(2), "name": "x" })),
            ];
            let found = scan_ended(&scanned(&start_scan(&orders), &batch, &mario()), 1000);
            let denied = scan_failed(&start_scan(&secret), "not authorized");
            let listed = run_after(
                &start_run(1.0, &mario_input(), 1000.0),
                &SearchEvent::Listed {
                    search: 1.0,
                    collections: vec![orders, secret],
                    excluded: Some(1.0),
                    at: 1100.0,
                },
            );
            let run = [found, denied].into_iter().enumerate().fold(listed, |run, (index, scan)| {
                run_after(&run, &SearchEvent::Scanned { search: 1.0, index, scan, at: 2500.0 })
            });
            let first = page(&mario_input(), None);
            assert_eq!(to_json(&view(&first)), expected["first"]);
            let selected = SelectedItem { key: "shop.orders".to_owned(), id_text: "1".to_owned() };
            let searched = SearchPageState { run: Some(run), selected: Some(selected), ..first };
            assert_eq!(to_json(&view(&searched)), expected["searched"]);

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
