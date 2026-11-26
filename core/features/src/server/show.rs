//! Ported from `src/features/server/show.ts`
//! Feature: server.show
//!
//! The Server page: one page tab per Redis connection that shows the state of its server, a section at a time, read
//! again with **Refresh** or by itself every few seconds. `view` says what the section bar and the toolbar show;
//! `reads_of` says what each section reads, when it is chosen, with **Refresh** and at an automatic refresh;
//! `is_auto_refresh_due` and the requests of each part say when a read is sent and which reply is kept; `plan` is
//! what the tree and Go to start: the tab of the page, on a section. The toolbar, the automatic refresh and its
//! numbers are Mongoster's server monitor's (`src/webview/monitor.ts › setAuto`).

use super::clients::{CLIENT_COLUMNS, ClientSort, INITIAL_CLIENT_SORT, SortDirection};
use super::read_clients::{client_id_request, parse_client_id};
use super::slow_log::SlowLogOrder;
use super::text;
use super::types::{PartRead, SERVER_SECTIONS, ServerSection, clock_text, text_arg};
use super::unavailable::is_read_by_auto_refresh;
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest};
use datardo_shared::feature::{
    Answers, Context, Decided, FailedRequests, OperationFeature, Outcome, ReadFeature, ReadNeed, ReadRequest,
    ReadStart, Reply, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::Record;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::TabMemory;
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// An interval of **Auto**, in seconds; 0 is **Off**.
pub type AutoInterval = u32;

/// The intervals of **Auto**, in seconds; 0 is **Off**.
pub const AUTO_INTERVALS: [AutoInterval; 4] = [0, 2, 5, 15];

/// **Auto** to start with: 5 s.
pub const DEFAULT_AUTO: AutoInterval = 5;

/// The section the page shows the first time it opens.
pub const FIRST_SECTION: ServerSection = ServerSection::Overview;

/// The page's name in a tab and in its path: **Server**.
pub const SERVER_PAGE: &str = "server";

/// Why the page reads: the section was chosen, **Refresh** was pressed, or the automatic refresh came.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ReadReason {
    Chosen,
    Refresh,
    Auto,
}

/// The parts of the page whose replies are kept apart: a reply older than the last request of its part is dropped.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ServerPart {
    Info,
    Replication,
    Clients,
    SlowLog,
    Memory,
    Keyspace,
    Config,
}

impl ServerPart {
    /// The part as the TypeScript writes it: the key of its read.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Replication => "replication",
            Self::Clients => "clients",
            Self::SlowLog => "slow-log",
            Self::Memory => "memory",
            Self::Keyspace => "keyspace",
            Self::Config => "config",
        }
    }
}

/// The element of each section in the section bar, from the card of the section.
fn section_element(section: ServerSection) -> &'static str {
    match section {
        ServerSection::Overview => "server.overview@section-bar",
        ServerSection::Clients => "server.clients@section-bar",
        ServerSection::SlowLog => "server.slow-log@section-bar",
        ServerSection::Memory => "server.memory@section-bar",
        ServerSection::Replication => "server.replication@section-bar",
        ServerSection::Configuration => "server.config@section-bar",
    }
}

/// What the reads of a section need to know: the connection, the page's own client, the last result of each part.
#[derive(Clone, PartialEq, Debug)]
pub struct ReadsInput {
    /// The connection.
    pub connection: ConnectionId,
    /// What `CLIENT ID` answered to the page.
    pub own: Option<String>,
    /// The last result of the main read of each part: the entries of the slow log, the statistics of the memory.
    pub last: BTreeMap<ServerPart, PartRead<Json>>,
}

fn need(key: ServerPart, read: &str, args: Json) -> (ServerPart, ReadNeed) {
    (key, ReadNeed { key: key.as_str().to_owned(), read: FeatureId::from(read), args })
}

/// The reads of a section, each under the name of its part. The threshold of the slow log, the advice of the memory,
/// the databases of the largest keys and the configuration are read only when the section is chosen and with
/// **Refresh**; a part refused for a permission or a command is not read again by the automatic refresh.
#[must_use]
pub fn reads_of(section: ServerSection, reason: ReadReason, input: &ReadsInput) -> Vec<ReadNeed> {
    let connection = &input.connection;
    let auto = reason == ReadReason::Auto;
    let reads = match section {
        ServerSection::Overview => {
            vec![need(ServerPart::Info, "server.read-info", json!({ "connection": connection }))]
        }
        ServerSection::Replication => vec![need(
            ServerPart::Replication,
            "server.read-info",
            json!({ "connection": connection, "part": "replication" }),
        )],
        ServerSection::Clients => {
            let args = match &input.own {
                None => json!({ "connection": connection }),
                Some(own) => json!({ "connection": connection, "own": own }),
            };
            vec![need(ServerPart::Clients, "server.read-clients", args)]
        }
        ServerSection::SlowLog => {
            let part = if auto { "entries" } else { "entries-and-threshold" };
            vec![need(ServerPart::SlowLog, "server.read-slow-log", json!({ "connection": connection, "part": part }))]
        }
        ServerSection::Memory => {
            let mut reads = vec![need(
                ServerPart::Memory,
                "server.read-memory",
                json!({ "connection": connection, "doctor": !auto }),
            )];
            if reason == ReadReason::Chosen {
                reads.push(need(
                    ServerPart::Keyspace,
                    "server.read-info",
                    json!({ "connection": connection, "part": "keyspace" }),
                ));
            }
            reads
        }
        ServerSection::Configuration => {
            if auto {
                Vec::new()
            } else {
                vec![need(ServerPart::Config, "server.read-config", json!({ "connection": connection }))]
            }
        }
    };
    reads
        .into_iter()
        .filter(|(part, _)| !auto || is_read_by_auto_refresh(input.last.get(part)))
        .map(|(_, read)| read)
        .collect()
}

/// When the page reads by itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AutoClock {
    /// **Auto**.
    pub auto: AutoInterval,
    /// When the section was last read, in milliseconds since 1970.
    pub last_read_at: Option<f64>,
    /// Whether the tab is the active tab.
    pub tab_active: bool,
    /// Whether the window is visible.
    pub window_visible: bool,
}

/// Whether the automatic refresh reads now: only while the tab is the active tab and the window is visible, once the
/// interval has passed since the last read. Coming back to the tab reads at once when more than the interval passed.
#[must_use]
pub fn is_auto_refresh_due(clock: &AutoClock, now: f64) -> bool {
    if clock.auto == 0 || !clock.tab_active || !clock.window_visible {
        return false;
    }
    clock.last_read_at.is_none_or(|last| now - last >= f64::from(clock.auto) * 1000.0)
}

/// The requests of each part: the number of the last one sent, and those not answered yet.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct PartRequests {
    /// The number of the last request sent of each part.
    pub sent: BTreeMap<ServerPart, u64>,
    /// The parts not answered yet.
    pub waiting: Vec<ServerPart>,
}

/// No request sent yet.
#[must_use]
pub fn no_requests() -> PartRequests {
    PartRequests::default()
}

/// Whether a part is read now: a read that has not been answered yet is not sent again.
#[must_use]
pub fn is_waiting(requests: &PartRequests, part: ServerPart) -> bool {
    requests.waiting.contains(&part)
}

/// The requests once a read of a part is sent, and its number.
#[must_use]
pub fn send_request(requests: &PartRequests, part: ServerPart) -> (PartRequests, u64) {
    let number = requests.sent.get(&part).copied().unwrap_or(0) + 1;
    let mut sent = requests.sent.clone();
    sent.insert(part, number);
    let mut waiting = requests.waiting.clone();
    if !waiting.contains(&part) {
        waiting.push(part);
    }
    (PartRequests { sent, waiting }, number)
}

/// Whether the reply of the request `number` of a part changes what is shown: a reply that arrives after a newer
/// request for the same part was sent is dropped.
#[must_use]
pub fn is_latest_reply(requests: &PartRequests, part: ServerPart, number: u64) -> bool {
    requests.sent.get(&part) == Some(&number)
}

/// The requests once the reply of the request `number` of a part arrived.
#[must_use]
pub fn reply_arrived(requests: &PartRequests, part: ServerPart, number: u64) -> PartRequests {
    if !is_latest_reply(requests, part, number) {
        return requests.clone();
    }
    PartRequests {
        sent: requests.sent.clone(),
        waiting: requests.waiting.iter().copied().filter(|each| *each != part).collect(),
    }
}

/// What the page is drawn from, besides its section.
#[derive(Clone, PartialEq, Debug)]
pub struct ServerPageState {
    /// The connection.
    pub connection: ConnectionView,
    /// The section.
    pub section: ServerSection,
    /// **Auto**.
    pub auto: AutoInterval,
    /// When the section was last read.
    pub last_read_at: Option<f64>,
}

/// A section in the section bar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SectionTab {
    /// The section.
    pub section: ServerSection,
    /// Its name.
    pub label: String,
    /// Whether it is chosen.
    pub chosen: bool,
    /// Its element.
    pub element: String,
}

/// A choice of **Auto**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct AutoChoice {
    /// The interval.
    pub value: AutoInterval,
    /// Its label.
    pub label: String,
}

/// **Auto** of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct AutoView {
    /// **Auto**.
    pub label: String,
    /// The interval.
    pub value: AutoInterval,
    /// The choices.
    pub choices: Vec<AutoChoice>,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerToolbar {
    /// **Auto**.
    pub auto: AutoView,
    /// **Refresh**.
    pub refresh: String,
    /// The time of the last read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_read: Option<String>,
}

/// What the section bar and the toolbar of the page show, and the status line's **Read-only**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPageView {
    /// **Server**.
    pub title: String,
    /// The section bar.
    pub section_bar: Vec<SectionTab>,
    /// The toolbar.
    pub toolbar: ServerToolbar,
    /// *The connection Cache production is read-only.*: the tooltip of **Disconnect…** and **Clear…**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
}

/// Feature: server.show — what the section bar and the toolbar show.
#[must_use]
pub fn view(state: &ServerPageState, zone: &LocalZone) -> ServerPageView {
    ServerPageView {
        title: text::PAGE.to_owned(),
        section_bar: SERVER_SECTIONS
            .iter()
            .map(|section| SectionTab {
                section: *section,
                label: text::section(*section).to_owned(),
                chosen: *section == state.section,
                element: section_element(*section).to_owned(),
            })
            .collect(),
        toolbar: ServerToolbar {
            auto: AutoView {
                label: text::toolbar::AUTO.to_owned(),
                value: state.auto,
                choices: AUTO_INTERVALS
                    .iter()
                    .map(|value| AutoChoice {
                        value: *value,
                        label: if *value == 0 {
                            text::toolbar::OFF.to_owned()
                        } else {
                            text::toolbar::seconds(f64::from(*value))
                        },
                    })
                    .collect(),
            },
            refresh: text::toolbar::REFRESH.to_owned(),
            last_read: state.last_read_at.map(|at| clock_text(at, zone)),
        },
        read_only: state
            .connection
            .saved
            .read_only
            .then(|| crate::runner::text::read_only(&state.connection.saved.name)),
    }
}

/// The section asked for: the variant of the command (`server.show:slow-log`), or `args.section`.
#[must_use]
pub fn section_asked(args: Option<&Json>) -> Option<ServerSection> {
    let asked = match args {
        Some(Json::String(text)) => Some(text.as_str()),
        Some(Json::Object(object)) => object.get("section").and_then(Json::as_str),
        _ => None,
    };
    SERVER_SECTIONS.into_iter().find(|section| Some(section.as_str()) == asked)
}

/// What the page keeps of its controls with its tab (`tab.restore`): **Auto**, the filters and the sorts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerChoices {
    /// **Auto**.
    pub auto: AutoInterval,
    /// The filter of the clients.
    pub clients_filter: String,
    /// **Idle ≤**, as typed.
    pub clients_idle: String,
    /// The sort of the clients.
    pub clients_sort: ClientSort,
    /// The filter of the slow log.
    pub slow_log_filter: String,
    /// **Slower than**, in milliseconds, as typed.
    pub slower_than: String,
    /// The order of the slow log.
    pub slow_log_order: SlowLogOrder,
    /// The filter of the configuration.
    pub config_filter: String,
}

/// The choices of a page never shown: **Auto** at 5 s, no filter, the clients by **ID**, the slow log as the
/// server's.
#[must_use]
pub fn initial_choices() -> ServerChoices {
    ServerChoices {
        auto: DEFAULT_AUTO,
        clients_filter: String::new(),
        clients_idle: String::new(),
        clients_sort: INITIAL_CLIENT_SORT,
        slow_log_filter: String::new(),
        slower_than: "0".to_owned(),
        slow_log_order: SlowLogOrder::Server,
        config_filter: String::new(),
    }
}

fn sort_of_text(value: Option<&str>) -> ClientSort {
    let mut words = value.unwrap_or_default().split(' ');
    let (column, direction) = (words.next().unwrap_or_default(), words.next());
    let known = CLIENT_COLUMNS.into_iter().find(|each| each.as_str() == column);
    let direction = match direction {
        Some("ascending") => Some(SortDirection::Ascending),
        Some("descending") => Some(SortDirection::Descending),
        _ => None,
    };
    match (known, direction) {
        (Some(column), Some(direction)) => ClientSort { column, direction },
        _ => INITIAL_CLIENT_SORT,
    }
}

/// The choices kept with a tab, each one that is missing or not valid as it starts.
#[must_use]
pub fn choices_of(kept: Option<&JsonObject>) -> ServerChoices {
    let text_of = |name: &str| kept.and_then(|kept| kept.get(name)).and_then(Json::as_str);
    let initial = initial_choices();
    let auto =
        AUTO_INTERVALS.into_iter().find(|each| Some(js_number_text(f64::from(*each)).as_str()) == text_of("auto"));
    let owned = |name: &str| text_of(name).unwrap_or_default().to_owned();
    ServerChoices {
        auto: auto.unwrap_or(initial.auto),
        clients_filter: owned("clientsFilter"),
        clients_idle: owned("clientsIdle"),
        clients_sort: sort_of_text(text_of("clientsSort")),
        slow_log_filter: owned("slowLogFilter"),
        slower_than: text_of("slowerThan").map_or(initial.slower_than, str::to_owned),
        slow_log_order: if text_of("slowLogOrder") == Some("duration") {
            SlowLogOrder::Duration
        } else {
            SlowLogOrder::Server
        },
        config_filter: owned("configFilter"),
    }
}

/// The choices as the tab keeps them: text by name.
#[must_use]
pub fn choices_record(choices: &ServerChoices) -> Record<String> {
    let order = match choices.slow_log_order {
        SlowLogOrder::Server => "server",
        SlowLogOrder::Duration => "duration",
    };
    Record::new()
        .with("auto", js_number_text(f64::from(choices.auto)))
        .with("clientsFilter", choices.clients_filter.clone())
        .with("clientsIdle", choices.clients_idle.clone())
        .with(
            "clientsSort",
            format!("{} {}", choices.clients_sort.column.as_str(), choices.clients_sort.direction.as_str()),
        )
        .with("slowLogFilter", choices.slow_log_filter.clone())
        .with("slowerThan", choices.slower_than.clone())
        .with("slowLogOrder", order.to_owned())
        .with("configFilter", choices.config_filter.clone())
}

/// The choices asked to be kept with the tab: `args.choices`, made valid.
fn choices_asked(args: Option<&Json>) -> Option<Record<String>> {
    let asked = args.and_then(Json::as_object).and_then(|args| args.get("choices")).and_then(Json::as_object)?;
    Some(choices_record(&choices_of(Some(asked))))
}

/// The plan that opens the page of a connection, or makes its tab active, on a section when one is asked for, keeping
/// the choices given with the tab.
pub fn open_plan(
    context: &Context,
    section: Option<ServerSection>,
    choices: Option<Record<String>>,
) -> Decided<Outcome> {
    let id = context.target.connection().or(context.state.nav.current.as_ref());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, id));
    let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Redis) else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: connection_page_shows(&connection.saved.id, SERVER_PAGE),
            background: false,
            section: section.map(|section| section.as_str().to_owned()),
            memory: choices.map(|choices| TabMemory { choices: Some(choices), ..TabMemory::default() }),
            draft: None,
        },
    ))
}

/// Feature: server.show — the tree's **Server** and Go to's **Server**, **Server: Overview**, …: the tab of the page.
/// The page itself starts it with `{ section }` when a section is chosen and with `{ choices }` when **Auto**, a
/// filter or a sort changes, so that they are kept with the tab.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = answers.get("args");
    open_plan(context, section_asked(args), choices_asked(args))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "server.show", plan };

fn client_id_request_of(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(Some(args), "connection").as_str()),
            request: EngineRequest::Redis(client_id_request()),
        }],
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

fn parse_client_id_of(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(parse_client_id(replies.first()).map_or(Json::Null, Json::String))
}

// TEMPORARY until `palette/sources.rs` lands: its `connectionPageShows` for the Server page.
fn connection_page_shows(connection: &ConnectionId, page: &str) -> datardo_shared::state::tabs::TabShows {
    datardo_shared::state::tabs::TabShows::Page {
        connection: connection.clone(),
        title: text::PAGE.to_owned(),
        page: page.to_owned(),
        database: None,
        of: None,
    }
}

/// `server.show:client-id`: `CLIENT ID` on the connection's ordinary client, once when the page opens.
pub const CLIENT_ID_READ: ReadFeature =
    ReadFeature { id: "server.show:client-id", request: client_id_request_of, parse: parse_client_id_of, after: None };

#[cfg(test)]
mod tests {
    mod server_show {
        use super::super::*;
        use crate::connection::testing::{assert_match, mongo_connection, state_with};
        use crate::server::commands::commands;
        use crate::server::slow_log::plan as slow_log_plan;
        use crate::server::testing::{
            ZONE, at, cache_local, cache_production, commands_of, context_on, context_on_local, failed, json_of,
            plan_of, server_state,
        };
        use crate::server::unavailable::part_of;
        use datardo_shared::engine_request::RedisReply;
        use datardo_shared::feature::first_answers;

        fn server_shows() -> Json {
            json!({ "kind": "page", "connection": cache_local().saved.id, "page": "server", "title": "Server" })
        }

        fn with_server_tab() -> Context {
            let mut state = server_state();
            let tab = json!({ "id": "t-server", "shows": server_shows(), "lastActive": 0, "loaded": true });
            state.tabs.tabs = vec![serde_json::from_value(tab).unwrap()];
            state.tabs.active = Some(datardo_shared::ids::TabId::from("t-server"));
            context_on("server.show", &cache_local(), state)
        }

        fn steps(outcome: &Decided<Outcome>) -> Vec<Json> {
            plan_of(outcome).steps.iter().map(json_of).collect()
        }

        fn input(own: Option<&str>) -> ReadsInput {
            ReadsInput { connection: cache_local().saved.id, own: own.map(str::to_owned), last: BTreeMap::new() }
        }

        fn reads(section: ServerSection, reason: ReadReason, input: &ReadsInput) -> Vec<String> {
            reads_of(section, reason, input).into_iter().map(|each| each.read.as_str().to_owned()).collect()
        }

        #[test]
        fn opening_server_on_cache_local_opens_one_tab_titled_server_opening_it_again_makes_that_tab_active() {
            let opened = steps(&plan(&context_on_local("server.show"), &first_answers(Json::Null)));
            assert_eq!(opened.len(), 1);
            assert_match(
                &opened[0],
                &json!({ "kind": "app", "action": "tab.open", "args": { "shows": server_shows(), "background": false } }),
            );
            assert_eq!(opened[0]["args"], json!({ "shows": server_shows(), "background": false }));
            let again = steps(&plan(&with_server_tab(), &first_answers(Json::Null)));
            assert_eq!(again.len(), 1);
            assert_match(&again[0], &json!({ "kind": "app", "action": "tab.activate" }));
            assert_eq!(again[0]["args"], json!({ "tab": "t-server" }));
        }

        #[test]
        fn go_to_server_slow_log_opens_the_page_on_slow_log_also_when_the_tab_is_open_on_another_section() {
            assert_match(
                &steps(&plan(&context_on_local("server.show"), &first_answers(json!("slow-log"))))[0],
                &json!({ "action": "tab.open", "args": { "shows": server_shows(), "section": "slow-log" } }),
            );
            assert_match(
                &steps(&plan(&with_server_tab(), &first_answers(json!("slow-log"))))[0],
                &json!({ "action": "tab.activate", "args": { "tab": "t-server", "section": "slow-log" } }),
            );
            assert_match(
                &steps(&slow_log_plan(&with_server_tab(), &first_answers(Json::Null)))[0],
                &json!({ "args": { "tab": "t-server", "section": "slow-log" } }),
            );
        }

        #[test]
        fn go_to_has_server_and_a_command_per_section() {
            let listed: Vec<(String, String)> =
                commands().into_iter().map(|command| (command.id, command.title)).collect();
            for (id, title) in [
                ("server.show", "Server"),
                ("server.show:overview", "Server: Overview"),
                ("server.show:slow-log", "Server: Slow log"),
                ("server.show:configuration", "Server: Configuration"),
            ] {
                assert!(listed.contains(&(id.to_owned(), title.to_owned())), "{id}");
            }
        }

        #[test]
        fn with_a_mongodb_connection_current_server_opens_nothing() {
            let local = mongo_connection(&json!({}));
            let state = state_with(&[cache_local(), local.clone()], &[(local.saved.id.as_str(), "connected")], false);
            let context = context_on("server.show", &local, state);
            assert!(plan_of(&plan(&context, &first_answers(Json::Null))).steps.is_empty());
        }

        #[test]
        fn with_auto_at_5_s_info_is_due_every_5_seconds_while_the_tab_is_active_and_not_while_another_tab_is_or_the_window_is_minimized()
         {
            let clock = AutoClock {
                auto: DEFAULT_AUTO,
                last_read_at: Some(at(14, 0, 0)),
                tab_active: true,
                window_visible: true,
            };
            assert!(!is_auto_refresh_due(&clock, at(14, 0, 4)));
            assert!(is_auto_refresh_due(&clock, at(14, 0, 5)));
            assert!(!is_auto_refresh_due(&AutoClock { tab_active: false, ..clock }, at(14, 0, 30)));
            assert!(!is_auto_refresh_due(&AutoClock { window_visible: false, ..clock }, at(14, 0, 30)));
            assert_eq!(reads(ServerSection::Overview, ReadReason::Auto, &input(None)), ["server.read-info"]);
        }

        #[test]
        fn with_auto_at_off_nothing_is_read_until_refresh_or_a_change_of_section() {
            let clock = AutoClock { auto: 0, last_read_at: None, tab_active: true, window_visible: true };
            assert!(!is_auto_refresh_due(&clock, at(15, 0, 0)));
        }

        #[test]
        fn in_memory_an_automatic_refresh_reads_memory_stats_alone_refresh_adds_memory_doctor_choosing_it_the_databases_too()
         {
            let input = input(None);
            let id = cache_local().saved.id;
            assert_eq!(
                json_of(&reads_of(ServerSection::Memory, ReadReason::Auto, &input)),
                json!([{ "key": "memory", "read": "server.read-memory", "args": { "connection": id, "doctor": false } }])
            );
            assert_eq!(
                json_of(&reads_of(ServerSection::Memory, ReadReason::Refresh, &input)),
                json!([{ "key": "memory", "read": "server.read-memory", "args": { "connection": id, "doctor": true } }])
            );
            let chosen: Vec<(String, String)> = reads_of(ServerSection::Memory, ReadReason::Chosen, &input)
                .into_iter()
                .map(|each| (each.key, each.read.as_str().to_owned()))
                .collect();
            assert_eq!(
                chosen,
                [
                    ("memory".to_owned(), "server.read-memory".to_owned()),
                    ("keyspace".to_owned(), "server.read-info".to_owned())
                ]
            );
            assert!(
                !json_of(&reads_of(ServerSection::Memory, ReadReason::Auto, &input))
                    .to_string()
                    .contains("largest-keys")
            );
        }

        #[test]
        fn the_slow_log_reads_its_threshold_only_when_chosen_and_with_refresh_the_clients_carry_the_page_s_own_id() {
            let input = input(Some("149"));
            let id = cache_local().saved.id;
            let args = |section, reason| reads_of(section, reason, &input).remove(0).args;
            assert_eq!(args(ServerSection::SlowLog, ReadReason::Auto), json!({ "connection": id, "part": "entries" }));
            assert_eq!(
                args(ServerSection::SlowLog, ReadReason::Refresh),
                json!({ "connection": id, "part": "entries-and-threshold" })
            );
            assert_eq!(args(ServerSection::Clients, ReadReason::Auto), json!({ "connection": id, "own": "149" }));
            assert_eq!(
                args(ServerSection::Replication, ReadReason::Auto),
                json!({ "connection": id, "part": "replication" })
            );
        }

        #[test]
        fn in_configuration_an_automatic_refresh_sends_nothing() {
            assert!(reads_of(ServerSection::Configuration, ReadReason::Auto, &input(None)).is_empty());
        }

        #[test]
        fn a_reply_to_a_request_older_than_the_last_one_sent_for_the_same_part_does_not_change_what_is_shown() {
            let (first, first_number) = send_request(&no_requests(), ServerPart::Info);
            assert!(is_waiting(&first, ServerPart::Info));
            let (second, second_number) = send_request(&first, ServerPart::Info);
            assert!(!is_latest_reply(&second, ServerPart::Info, first_number));
            assert!(is_latest_reply(&second, ServerPart::Info, second_number));
            let stale = reply_arrived(&second, ServerPart::Info, first_number);
            assert!(is_waiting(&stale, ServerPart::Info));
            assert!(!is_waiting(&reply_arrived(&stale, ServerPart::Info, second_number), ServerPart::Info));
        }

        #[test]
        fn a_server_that_refuses_config_is_not_asked_again_by_the_automatic_refresh_the_other_parts_are() {
            let empty = Reply::Redis(RedisReply::Array(Vec::new()));
            let mut input = input(None);
            input.last.insert(ServerPart::SlowLog, part_of("SLOWLOG GET", Some(&empty), |_| Json::Null));
            input.last.insert(
                ServerPart::Config,
                part_of("CONFIG GET", Some(&failed("ERR unknown command")), |_| Json::Null),
            );
            let keys: Vec<String> =
                reads_of(ServerSection::SlowLog, ReadReason::Auto, &input).into_iter().map(|each| each.key).collect();
            assert_eq!(keys, ["slow-log"]);
        }

        #[test]
        fn shows_the_section_bar_auto_at_5_s_with_off_2_s_5_s_and_15_s_refresh_and_the_time_of_the_last_read() {
            let state = ServerPageState {
                connection: cache_local(),
                section: FIRST_SECTION,
                auto: DEFAULT_AUTO,
                last_read_at: Some(at(14, 2, 11)),
            };
            let shown = view(&state, &ZONE);
            assert_eq!(shown.title, "Server");
            let bar: Vec<(String, bool, String)> =
                shown.section_bar.iter().map(|each| (each.label.clone(), each.chosen, each.element.clone())).collect();
            let expected = [
                ("Overview", true, "server.overview@section-bar"),
                ("Clients", false, "server.clients@section-bar"),
                ("Slow log", false, "server.slow-log@section-bar"),
                ("Memory", false, "server.memory@section-bar"),
                ("Replication", false, "server.replication@section-bar"),
                ("Configuration", false, "server.config@section-bar"),
            ]
            .map(|(label, chosen, element)| (label.to_owned(), chosen, element.to_owned()));
            assert_eq!(bar, expected);
            assert_eq!(
                json_of(&shown.toolbar.auto),
                json!({ "label": "Auto", "value": 5, "choices": [
                    { "value": 0, "label": "Off" }, { "value": 2, "label": "2 s" },
                    { "value": 5, "label": "5 s" }, { "value": 15, "label": "15 s" },
                ] })
            );
            assert_eq!(shown.toolbar.refresh, "Refresh");
            assert_eq!(shown.toolbar.last_read.as_deref(), Some("14:02:11"));
            assert_eq!(shown.read_only, None);
        }

        #[test]
        fn on_cache_production_the_page_says_the_connection_cache_production_is_read_only() {
            let state = ServerPageState {
                connection: cache_production(),
                section: ServerSection::Clients,
                auto: 5,
                last_read_at: None,
            };
            assert_eq!(view(&state, &ZONE).read_only.as_deref(), Some("The connection Cache production is read-only."));
        }

        #[test]
        fn after_a_restart_the_restored_tab_shows_the_section_auto_and_the_filters_it_had_they_travel_with_tab_activate()
         {
            let choices = choices_record(&ServerChoices {
                auto: 2,
                clients_filter: "blpop".to_owned(),
                slower_than: "100".to_owned(),
                clients_sort: ClientSort {
                    column: crate::server::clients::ClientColumn::Memory,
                    direction: SortDirection::Descending,
                },
                ..initial_choices()
            });
            let kept = steps(&plan(&with_server_tab(), &first_answers(json!({ "choices": choices }))));
            assert_eq!(kept.len(), 1);
            assert_match(&kept[0], &json!({ "action": "tab.activate" }));
            assert_eq!(kept[0]["args"], json!({ "tab": "t-server", "memory": { "choices": choices } }));
            let restored = choices_of(json_of(&choices).as_object());
            assert_match(&restored, &json!({ "auto": 2, "clientsFilter": "blpop", "slowerThan": "100" }));
            assert_eq!(json_of(&restored.clients_sort), json!({ "column": "memory", "direction": "descending" }));
            let section = steps(&plan(&with_server_tab(), &first_answers(json!({ "section": "memory" }))));
            assert_eq!(section.len(), 1);
            assert_match(&section[0], &json!({ "action": "tab.activate" }));
            assert_eq!(section[0]["args"], json!({ "tab": "t-server", "section": "memory" }));
        }

        #[test]
        fn choices_kept_that_are_missing_or_not_valid_start_as_a_page_never_shown_auto_at_5_s_the_clients_by_id() {
            assert_eq!(choices_of(None), initial_choices());
            let kept = json!({ "auto": "7", "clientsSort": "nothing up", "slowLogOrder": "other", "configFilter": 3 });
            assert_eq!(choices_of(kept.as_object()), initial_choices());
        }

        #[test]
        fn client_id_is_read_once_on_the_ordinary_client_and_gives_the_id_of_the_page_s_own_client() {
            let request = (CLIENT_ID_READ.request)(
                &context_on_local("server.show"),
                &json!({ "connection": cache_local().saved.id }),
            );
            assert_eq!(commands_of(&request), ["CLIENT ID"]);
            assert_eq!(
                (CLIENT_ID_READ.parse)(&[Reply::Redis(RedisReply::Number(42.0))], &Json::Null).unwrap(),
                json!("42")
            );
            assert_eq!((CLIENT_ID_READ.parse)(&[failed("NOPERM no CLIENT")], &Json::Null).unwrap(), Json::Null);
        }
    }
}
