//! Ported from `src/features/monitor/show.ts`
//! Feature: monitor.show
//!
//! The Monitor page: one page tab per MongoDB connection that shows what its server is doing, a section at a time,
//! read again with **Refresh** or by itself every few seconds. `view` says what the section bar, the toolbar and the
//! status line show; `reads_of` says what each section reads when it is chosen, with **Refresh** and at an automatic
//! refresh; `is_auto_refresh_due` and the requests of each part say when a read is sent and which reply is kept;
//! `plan` is what the tree, Go to and the tool `open_monitor` start: the tab of the page, on a section. Ported from
//! Mongoster's `src/monitor.ts › MonitorPanel` and `src/webview/monitor.ts` (`setTab`, `refresh`, `setAuto`).

use super::parts::choices::monitor_choices_asked;
use super::parts::ejson::record_of;
use super::parts::failure::{Failure, RefusalKind, refusal_kind_of};
use super::text;
use super::types::{MONITOR_SECTIONS, MonitorSection};
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, ReadNeed, run};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::Record;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::TabMemory;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

pub use super::parts::intervals::{AUTO_INTERVALS, AutoInterval, DEFAULT_AUTO};

/// The section the page shows the first time it opens.
pub const FIRST_SECTION: MonitorSection = MonitorSection::Operations;

/// The sections that are built, in the order of the section bar: all five since M31. A section asked for that is not
/// among them shows the first.
pub const BUILT_SECTIONS: [MonitorSection; 5] = MONITOR_SECTIONS;

/// The page's name in a tab and in its path.
pub const MONITOR_PAGE: &str = "monitor";

/// Why the page reads: the page opened, the section was chosen, **Refresh** was pressed, or the automatic refresh.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ReadReason {
    Opened,
    Chosen,
    Refresh,
    Auto,
}

/// The parts of the page whose replies are kept apart: a reply older than the last request of its part is dropped.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum MonitorPart {
    Databases,
    Operations,
    SlowQueries,
    ServerStatus,
    DatabaseStats,
    CollectionStats,
    Replication,
    Oplog,
    Sharding,
    ShardingEvents,
}

impl MonitorPart {
    /// The part as the TypeScript writes it: the key of its read.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Databases => "databases",
            Self::Operations => "operations",
            Self::SlowQueries => "slow-queries",
            Self::ServerStatus => "server-status",
            Self::DatabaseStats => "database-stats",
            Self::CollectionStats => "collection-stats",
            Self::Replication => "replication",
            Self::Oplog => "oplog",
            Self::Sharding => "sharding",
            Self::ShardingEvents => "sharding-events",
        }
    }
}

/// A section as the TypeScript writes it: `slow-queries`.
#[must_use]
pub fn section_name(section: MonitorSection) -> &'static str {
    match section {
        MonitorSection::Operations => "operations",
        MonitorSection::SlowQueries => "slow-queries",
        MonitorSection::Stats => "stats",
        MonitorSection::Replication => "replication",
        MonitorSection::Sharding => "sharding",
    }
}

/// The element of each section in the section bar, from the card of the section.
fn section_element(section: MonitorSection) -> &'static str {
    match section {
        MonitorSection::Operations => "monitor.operations@section-bar",
        MonitorSection::SlowQueries => "monitor.slow-queries@section-bar",
        MonitorSection::Stats => "monitor.stats@section-bar",
        MonitorSection::Replication => "monitor.replication@section-bar",
        MonitorSection::Sharding => "monitor.sharding@section-bar",
    }
}

/// What the reads of a section are given: the connection and the arguments each section's controls choose.
#[derive(Clone, PartialEq, Debug)]
pub struct ReadsInput {
    /// The connection.
    pub connection: ConnectionId,
    /// The arguments of the operations' read (`monitor.read-operations`): `idle` when **Idle connections** is on.
    pub operations: Option<Json>,
    /// The arguments of the slow operations' read (`monitor.read-slow-queries`), from the section's toolbar.
    pub slow_queries: Option<Json>,
    /// The database chosen in the Stats section, whose collections are read.
    pub stats_database: Option<String>,
    /// The arguments of the oplog's read (`monitor.read-oplog`): text, operation, last.
    pub oplog: Option<Json>,
    /// The arguments of the events' read (`monitor.read-sharding-events`): text, show.
    pub events: Option<Json>,
}

impl ReadsInput {
    /// The reads of a connection, with no argument chosen.
    #[must_use]
    pub fn of(connection: ConnectionId) -> Self {
        Self { connection, operations: None, slow_queries: None, stats_database: None, oplog: None, events: None }
    }
}

fn need(key: MonitorPart, read: &str, args: Json) -> ReadNeed {
    ReadNeed { key: key.as_str().to_owned(), read: FeatureId::from(read), args }
}

fn with_connection(connection: &ConnectionId, args: Option<&Json>) -> Json {
    let mut record: JsonObject = record_of(args).cloned().unwrap_or_default();
    record.insert("connection".to_owned(), json!(connection));
    Json::Object(record)
}

fn stats_reads(reason: ReadReason, input: &ReadsInput) -> Vec<ReadNeed> {
    let connection = &input.connection;
    let status = need(MonitorPart::ServerStatus, "monitor.read-server-status", json!({ "connection": connection }));
    if reason == ReadReason::Auto {
        return vec![status];
    }
    let mut reads = vec![
        status,
        need(
            MonitorPart::DatabaseStats,
            "monitor.read-database-stats",
            json!({ "connection": connection, "step": "list" }),
        ),
    ];
    if let Some(database) = &input.stats_database {
        reads.push(need(
            MonitorPart::CollectionStats,
            "monitor.read-collection-stats",
            json!({ "connection": connection, "database": database, "step": "list" }),
        ));
    }
    reads
}

/// The reads of a section, each under the name of its part (`monitor.show`, "Refreshing"). The databases of the
/// **Database** lists are read once, when the page opens. The statistics of the databases and of the collections are
/// read only when the section is chosen and with **Refresh**; the sharded cluster is read in full then, and without
/// the commands run once per collection at an automatic refresh.
#[must_use]
pub fn reads_of(section: MonitorSection, reason: ReadReason, input: &ReadsInput) -> Vec<ReadNeed> {
    let connection = &input.connection;
    let mut reads = Vec::new();
    if reason == ReadReason::Opened {
        reads.push(need(
            MonitorPart::Databases,
            "monitor.read-database-stats",
            json!({ "connection": connection, "step": "list" }),
        ));
    }
    match section {
        MonitorSection::Operations => reads.push(need(
            MonitorPart::Operations,
            "monitor.read-operations",
            with_connection(connection, input.operations.as_ref()),
        )),
        MonitorSection::SlowQueries => reads.push(need(
            MonitorPart::SlowQueries,
            "monitor.read-slow-queries",
            with_connection(connection, input.slow_queries.as_ref()),
        )),
        MonitorSection::Stats => reads.extend(stats_reads(reason, input)),
        MonitorSection::Replication => {
            reads.push(need(
                MonitorPart::Replication,
                "monitor.read-replication",
                json!({ "connection": connection, "step": "hello" }),
            ));
            reads.push(need(
                MonitorPart::Oplog,
                "monitor.read-oplog",
                with_connection(connection, input.oplog.as_ref()),
            ));
        }
        MonitorSection::Sharding => {
            reads.push(need(
                MonitorPart::Sharding,
                "monitor.read-sharding",
                json!({ "connection": connection, "step": "hello", "full": reason != ReadReason::Auto }),
            ));
            reads.push(need(
                MonitorPart::ShardingEvents,
                "monitor.read-sharding-events",
                with_connection(connection, input.events.as_ref()),
            ));
        }
    }
    reads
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

/// Whether the automatic refresh reads now: only while the tab is active and the window visible, once due.
#[must_use]
pub fn is_auto_refresh_due(clock: &AutoClock, now: f64) -> bool {
    if clock.auto == 0 || !clock.tab_active || !clock.window_visible {
        return false;
    }
    clock.last_read_at.is_none_or(|last| now - last >= f64::from(clock.auto) * 1000.0)
}

/// The number of the last request sent for each part.
pub type PartRequests = BTreeMap<MonitorPart, u64>;

/// The requests once a read of a part is sent, and its number.
#[must_use]
pub fn send_request(requests: &PartRequests, part: MonitorPart) -> (PartRequests, u64) {
    let number = requests.get(&part).copied().unwrap_or(0) + 1;
    let mut sent = requests.clone();
    sent.insert(part, number);
    (sent, number)
}

/// Whether the reply of the request `number` of a part changes what is shown: an older one is dropped.
#[must_use]
pub fn is_latest_reply(requests: &PartRequests, part: MonitorPart, number: u64) -> bool {
    requests.get(&part) == Some(&number)
}

/// The error line of a part, by the server's error: *getLog needs a role that allows it (clusterMonitor has it): …*
/// for the code 13, *This server does not allow getLog: …* for the codes 8000, 115 and 59, the message otherwise.
#[must_use]
pub fn error_line_of(command: &str, failure: &Failure) -> String {
    match refusal_kind_of(failure) {
        RefusalKind::NeedsRole => text::needs_role(command, &failure.message),
        RefusalKind::NotAllowed => text::not_allowed(command, &failure.message),
        RefusalKind::Other => failure.message.clone(),
    }
}

/// Whether the controls that need a command are disabled by its failure: a missing role or a command not allowed.
#[must_use]
pub fn is_command_refused(failure: Option<&Failure>) -> bool {
    failure.is_some_and(|failure| refusal_kind_of(failure) != RefusalKind::Other)
}

/// The connection of the page, as it is drawn.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PageConnection {
    /// Its name.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
}

/// What the page is drawn from, besides its section.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MonitorPageState {
    /// The connection.
    pub connection: PageConnection,
    /// The section.
    pub section: MonitorSection,
    /// **Auto**.
    pub auto: AutoInterval,
    /// Whether a read is in progress: the section keeps what it showed.
    pub loading: bool,
}

/// A section in the section bar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SectionTab {
    /// The section.
    pub section: MonitorSection,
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
pub struct MonitorToolbar {
    /// **Auto**.
    pub auto: AutoView,
    /// **Refresh**.
    pub refresh: String,
}

/// What the section bar, the toolbar and the status line show.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorPageView {
    /// **Monitor**.
    pub title: String,
    /// The section bar.
    pub section_bar: Vec<SectionTab>,
    /// The toolbar.
    pub toolbar: MonitorToolbar,
    /// **Read-only** in the status line, on a read-only connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// *The connection Production is read-only.*: the tooltip of every writing control of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    /// Whether a read is in progress.
    pub loading: bool,
}

/// Feature: monitor.show — what the section bar, the toolbar and the status line show.
#[must_use]
pub fn view(state: &MonitorPageState) -> MonitorPageView {
    let read_only = state.connection.read_only;
    MonitorPageView {
        title: text::PAGE.to_owned(),
        section_bar: MONITOR_SECTIONS
            .iter()
            .map(|section| SectionTab {
                section: *section,
                label: text::section(*section).to_owned(),
                chosen: *section == state.section,
                element: section_element(*section).to_owned(),
            })
            .collect(),
        toolbar: MonitorToolbar {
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
        },
        status: read_only.then(|| text::READ_ONLY_STATUS.to_owned()),
        read_only: read_only.then(|| text::read_only(&state.connection.name)),
        loading: state.loading,
    }
}

/// The section asked for: the variant of the command (`monitor.show:replication`), or `args.section`.
#[must_use]
pub fn section_asked(args: Option<&Json>) -> Option<MonitorSection> {
    let asked = match args {
        Some(Json::String(text)) => Some(text.as_str()),
        other => record_of(other).and_then(|record| record.get("section")).and_then(Json::as_str),
    };
    MONITOR_SECTIONS.into_iter().find(|section| Some(section_name(*section)) == asked)
}

/// The choices of the plan as the tab keeps them: text by name.
fn choices_kept(choices: JsonObject) -> Record<String> {
    let mut record = Record::new();
    for (name, value) in choices {
        record.insert(name, value.as_str().unwrap_or_default().to_owned());
    }
    record
}

/// Feature: monitor.show — **Monitor** of the tree, Go to and `open_monitor`: the tab of the page, on a section. The
/// page itself starts it with `{ section }` when a section is chosen and with `{ choices }` when **Auto**, a filter,
/// a choice of a toolbar or a sort changes, so that they are kept with the tab (`parts/choices.rs`).
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = context.target.connection().or(context.state.nav.current.as_ref());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, id));
    let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Mongodb) else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    let args = answers.get("args");
    let section = section_asked(args);
    let choices = args.and_then(monitor_choices_asked);
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: connection_page_shows(&connection.saved.id, MONITOR_PAGE),
            background: false,
            section: section.map(|section| section_name(section).to_owned()),
            memory: choices.map(|choices| TabMemory { choices: Some(choices_kept(choices)), ..TabMemory::default() }),
            draft: None,
        },
    ))
}

// TEMPORARY until `palette/sources.rs` lands: its `connectionPageShows` for the Monitor page.
fn connection_page_shows(connection: &ConnectionId, page: &str) -> datardo_shared::state::tabs::TabShows {
    datardo_shared::state::tabs::TabShows::Page {
        connection: connection.clone(),
        title: text::PAGE.to_owned(),
        page: page.to_owned(),
        database: None,
        of: None,
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "monitor.show", plan };

#[cfg(test)]
mod tests {
    mod monitor_show {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::commands::commands;
        use crate::monitor::testing::{context_of, context_on, local, monitor_state, plan_of, started_with};
        use datardo_shared::json::to_json;

        fn monitor_shows() -> Json {
            json!({ "kind": "page", "connection": local().saved.id, "page": "monitor", "title": "Monitor" })
        }

        fn with_monitor_tab() -> Context {
            let mut state = monitor_state();
            let tab = json!({ "id": "t-monitor", "shows": monitor_shows(), "lastActive": 0, "loaded": true });
            state.tabs.tabs = vec![serde_json::from_value(tab).unwrap()];
            state.tabs.active = Some(datardo_shared::ids::TabId::from("t-monitor"));
            context_on("monitor.show", &local(), state)
        }

        fn steps(outcome: Decided<Outcome>) -> Vec<Json> {
            plan_of(outcome).steps.iter().map(to_json).collect()
        }

        fn read_names(reads: &[ReadNeed]) -> Vec<String> {
            reads.iter().map(|each| format!("{} {}", each.key, each.read.as_str())).collect()
        }

        fn input() -> ReadsInput {
            ReadsInput::of(local().saved.id)
        }

        #[test]
        fn opening_monitor_on_local_opens_one_tab_titled_monitor_opening_it_again_makes_that_tab_active() {
            let opened = steps(plan(&context_of("monitor.show"), &started_with(Json::Null)));
            assert_eq!(opened.len(), 1);
            assert_match(&opened[0], &json!({ "kind": "app", "action": "tab.open" }));
            assert_eq!(opened[0]["args"], json!({ "shows": monitor_shows(), "background": false }));
            let again = steps(plan(&with_monitor_tab(), &started_with(Json::Null)));
            assert_eq!(again.len(), 1);
            assert_match(&again[0], &json!({ "kind": "app", "action": "tab.activate" }));
            assert_eq!(again[0]["args"], json!({ "tab": "t-monitor" }));
        }

        #[test]
        fn opens_the_page_on_replication_when_asked_also_when_the_tab_is_open() {
            assert_match(
                &steps(plan(&context_of("monitor.show"), &started_with(json!({ "section": "replication" }))))[0],
                &json!({ "action": "tab.open", "args": { "section": "replication" } }),
            );
            assert_match(
                &steps(plan(&with_monitor_tab(), &started_with(json!("replication"))))[0],
                &json!({ "action": "tab.activate", "args": { "tab": "t-monitor", "section": "replication" } }),
            );
        }

        #[test]
        fn has_monitor_and_a_command_per_section_in_go_to() {
            let listed: Vec<(String, String)> =
                commands().into_iter().map(|command| (command.id, command.title)).collect();
            let expected = [
                ("monitor.show", "Monitor"),
                ("monitor.show:operations", "Monitor: Operations"),
                ("monitor.show:slow-queries", "Monitor: Slow queries"),
                ("monitor.show:stats", "Monitor: Stats"),
                ("monitor.show:replication", "Monitor: Replication"),
                ("monitor.show:sharding", "Monitor: Sharding"),
            ]
            .map(|(id, title)| (id.to_owned(), title.to_owned()));
            assert_eq!(listed, expected);
        }

        #[test]
        fn starts_on_operations_with_auto_at_5_s_and_reads_the_databases_once_when_it_opens() {
            assert_eq!(FIRST_SECTION, MonitorSection::Operations);
            assert_eq!(DEFAULT_AUTO, 5);
            assert_eq!(
                read_names(&reads_of(MonitorSection::Operations, ReadReason::Opened, &input())),
                ["databases monitor.read-database-stats", "operations monitor.read-operations"]
            );
            assert_eq!(
                read_names(&reads_of(MonitorSection::Operations, ReadReason::Auto, &input())),
                ["operations monitor.read-operations"]
            );
        }

        #[test]
        fn reads_every_5_seconds_while_the_tab_is_active_and_the_window_visible_and_never_with_auto_off() {
            let clock = AutoClock { auto: 5, last_read_at: Some(1000.0), tab_active: true, window_visible: true };
            assert!(!is_auto_refresh_due(&clock, 5999.0));
            assert!(is_auto_refresh_due(&clock, 6000.0));
            assert!(!is_auto_refresh_due(&AutoClock { tab_active: false, ..clock }, 60_000.0));
            assert!(!is_auto_refresh_due(&AutoClock { window_visible: false, ..clock }, 60_000.0));
            assert!(!is_auto_refresh_due(&AutoClock { auto: 0, ..clock }, 60_000.0));
        }

        #[test]
        fn sends_serverstatus_alone_at_an_automatic_refresh_of_stats_and_the_statistics_too_with_refresh() {
            let input = ReadsInput { stats_database: Some("shop".to_owned()), ..input() };
            assert_eq!(
                read_names(&reads_of(MonitorSection::Stats, ReadReason::Auto, &input)),
                ["server-status monitor.read-server-status"]
            );
            assert_eq!(
                read_names(&reads_of(MonitorSection::Stats, ReadReason::Refresh, &input)),
                [
                    "server-status monitor.read-server-status",
                    "database-stats monitor.read-database-stats",
                    "collection-stats monitor.read-collection-stats",
                ]
            );
        }

        #[test]
        fn reads_the_sharded_cluster_without_the_commands_per_collection_at_an_automatic_refresh() {
            let auto = reads_of(MonitorSection::Sharding, ReadReason::Auto, &input()).remove(0);
            let chosen = reads_of(MonitorSection::Sharding, ReadReason::Chosen, &input()).remove(0);
            assert_match(&auto.args, &json!({ "full": false }));
            assert_match(&chosen.args, &json!({ "full": true }));
        }

        #[test]
        fn drops_a_reply_to_a_request_older_than_the_last_one_sent_for_the_same_part() {
            let (first, first_number) = send_request(&PartRequests::new(), MonitorPart::Operations);
            let (second, second_number) = send_request(&first, MonitorPart::Operations);
            assert!(!is_latest_reply(&second, MonitorPart::Operations, first_number));
            assert!(is_latest_reply(&second, MonitorPart::Operations, second_number));
            assert!(!is_latest_reply(&second, MonitorPart::SlowQueries, first_number));
        }

        #[test]
        fn says_this_server_does_not_allow_getlog_for_the_code_8000_and_that_a_role_is_needed_for_13() {
            let failure = |message: &str, code: f64| Failure { message: message.to_owned(), code: Some(code) };
            let atlas = failure("CMD_NOT_ALLOWED: getLog", 8000.0);
            assert_eq!(error_line_of("getLog", &atlas), "This server does not allow getLog: CMD_NOT_ALLOWED: getLog");
            assert_eq!(
                error_line_of("getLog", &failure("not authorized", 13.0)),
                "getLog needs a role that allows it (clusterMonitor has it): not authorized"
            );
            assert_eq!(error_line_of("getLog", &failure("timed out", 50.0)), "timed out");
            assert!(is_command_refused(Some(&atlas)));
            assert!(!is_command_refused(Some(&failure("timed out", 50.0))));
        }

        #[test]
        fn shows_read_only_in_the_status_line_and_the_sentence_of_the_writing_controls_on_production() {
            let shown = view(&MonitorPageState {
                connection: PageConnection { name: "Production".to_owned(), read_only: true },
                section: MonitorSection::Operations,
                auto: 5,
                loading: false,
            });
            assert_eq!(shown.status.as_deref(), Some("Read-only"));
            assert_eq!(shown.read_only.as_deref(), Some("The connection Production is read-only."));
        }

        #[test]
        fn shows_the_section_bar_auto_with_off_2_s_5_s_and_15_s_and_refresh() {
            let shown = view(&MonitorPageState {
                connection: PageConnection { name: "Local".to_owned(), read_only: false },
                section: MonitorSection::Stats,
                auto: 5,
                loading: true,
            });
            let bar: Vec<(String, bool, String)> =
                shown.section_bar.iter().map(|each| (each.label.clone(), each.chosen, each.element.clone())).collect();
            let expected = [
                ("Operations", false, "monitor.operations@section-bar"),
                ("Slow queries", false, "monitor.slow-queries@section-bar"),
                ("Stats", true, "monitor.stats@section-bar"),
                ("Replication", false, "monitor.replication@section-bar"),
                ("Sharding", false, "monitor.sharding@section-bar"),
            ]
            .map(|(label, chosen, element)| (label.to_owned(), chosen, element.to_owned()));
            assert_eq!(bar, expected);
            let labels: Vec<&str> = shown.toolbar.auto.choices.iter().map(|choice| choice.label.as_str()).collect();
            assert_eq!(labels, ["Off", "2 s", "5 s", "15 s"]);
            assert_eq!(shown.toolbar.refresh, "Refresh");
            assert_eq!(shown.status, None);
            assert!(shown.loading);
        }
    }

    /// What `test/unit/monitor/page-choices.test.ts` checks of the plan and the reads of `monitor.show`; its checks of
    /// the choices themselves are in `parts/choices.rs`.
    mod monitor_show_choices {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::choices::{initial_monitor_choices, monitor_choices_record};
        use crate::monitor::testing::{context_of, local, plan_of, started_with};
        use datardo_shared::json::to_json;

        #[test]
        fn keeps_auto_the_filters_the_choices_of_the_toolbars_and_the_sort_with_the_tab_and_restores_them() {
            let mut choices = initial_monitor_choices();
            choices.auto = 15;
            choices.operations_filter = "orders".to_owned();
            let kept = monitor_choices_record(&choices);
            let steps: Vec<Json> =
                plan_of(plan(&context_of("monitor.show"), &started_with(json!({ "choices": kept }))))
                    .steps
                    .iter()
                    .map(to_json)
                    .collect();
            assert_eq!(steps.len(), 1);
            assert_match(&steps[0], &json!({ "action": "tab.open" }));
            let shows =
                json!({ "kind": "page", "connection": local().saved.id, "page": "monitor", "title": "Monitor" });
            assert_eq!(steps[0]["args"], json!({ "shows": shows, "background": false, "memory": { "choices": kept } }));
        }

        #[test]
        fn reads_currentop_with_all_when_idle_connections_is_on() {
            let input = ReadsInput { operations: Some(json!({ "idle": true })), ..ReadsInput::of(local().saved.id) };
            let reads = reads_of(MonitorSection::Operations, ReadReason::Refresh, &input);
            assert_eq!(reads.len(), 1);
            assert_eq!(reads[0].key, "operations");
            assert_eq!(reads[0].args, json!({ "idle": true, "connection": local().saved.id }));
        }

        #[test]
        fn offers_monitor_and_its_five_sections_on_a_connection_and_nothing_without_one() {
            assert_eq!(
                BUILT_SECTIONS,
                [
                    MonitorSection::Operations,
                    MonitorSection::SlowQueries,
                    MonitorSection::Stats,
                    MonitorSection::Replication,
                    MonitorSection::Sharding,
                ]
            );
        }
    }
}
