//! Ported from `src/features/connection/overview.ts`
//! Feature: connection.overview — the page of a connection: what it is, how it is reached, and what the server is. It
//! is a page tab of the connection, one per connection. Not connected, it shows the header and **Connection** only, and
//! opening it reads nothing and does not connect. **Databases** joins it with the reads of the tree area (M8).

use super::text::{overview_text as text, plan_text, state_text};
use super::types::{app_step, nothing_to_do, target_or_current};
use crate::nav::ping::latency_text;
use datardo_shared::connection::{
    ConnectionColor, ConnectionStateName, ConnectionView, MongoHostRole, MongoServerInfo, MongoTopology, RedisProduct,
    RedisRole, RedisServerInfo, ServerInfo,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{math_round, to_fixed};
use datardo_shared::json::Json;
use datardo_shared::state::connections::{ConnectionsState, connection_state, saved_connection};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The page of a connection that is its Overview.
pub const OVERVIEW_PAGE: &str = "overview";

/// What the Overview tab of a connection shows (`tab.same-target`).
#[must_use]
pub fn overview_shows(connection: &ConnectionId) -> TabShows {
    TabShows::Page {
        connection: connection.clone(),
        title: text::TITLE.to_owned(),
        page: OVERVIEW_PAGE.to_owned(),
        database: None,
        of: None,
    }
}

/// What the page has of a read: nothing yet, reading, its result, or the server's error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Loaded<T> {
    /// Being read.
    Loading,
    /// The server's error.
    Failed {
        /// What the server said.
        error: String,
    },
    /// Its result.
    Loaded {
        /// What was read.
        value: T,
    },
}

/// What the page is drawn from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OverviewState<'a> {
    /// The connections of the app's state.
    pub connections: &'a ConnectionsState,
    /// The connection of the page.
    pub connection: &'a ConnectionId,
    /// The latency of the last ping, when the connection is the current one (`nav.ping`).
    pub latency_ms: Option<f64>,
    /// What `connection.server-info` read for the page, while connected.
    pub server: Option<&'a Loaded<ServerInfo>>,
}

/// A button of the header, the feature it starts on the connection and its element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OverviewButton {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// Its element.
    pub element: String,
}

/// A line of a section: a label and its value.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OverviewRow {
    /// The label.
    pub label: String,
    /// The value.
    pub value: String,
}

/// MongoDB's hosts and their roles, under their title.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HostRows {
    /// *Hosts*.
    pub title: String,
    /// Each host and its role.
    pub rows: Vec<(String, String)>,
}

/// The **Server** section: reading, the server's error with **Retry**, or its rows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ServerSection {
    /// Being read.
    Loading {
        /// *Loading…*
        text: String,
    },
    /// The server's error, with **Retry**.
    Failed {
        /// What the server said.
        error: String,
        /// *Retry*.
        retry: String,
    },
    /// Its rows.
    Loaded {
        /// The rows.
        rows: Vec<OverviewRow>,
        /// MongoDB: the hosts and their roles.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hosts: Option<HostRows>,
    },
}

/// The **Connection** section.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConnectionSection {
    /// *Connection*.
    pub title: String,
    /// The address and the folder.
    pub rows: Vec<OverviewRow>,
    /// How it is reached and what it keeps.
    pub lines: Vec<String>,
}

/// The **Server** section under its title.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ServerPart {
    /// *Server*.
    pub title: String,
    /// What it shows.
    pub section: ServerSection,
}

/// The page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewView {
    /// The color of the connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Its name.
    pub name: String,
    /// *MongoDB* or *Redis*.
    pub engine: String,
    /// The state, and the latency of the current connection: `connected · 4 ms`.
    pub state: String,
    /// *Read-only*, for a read-only connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    /// The buttons of the header.
    pub buttons: Vec<OverviewButton>,
    /// **Connection**.
    pub connection: ConnectionSection,
    /// **Server**, while connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerPart>,
    /// What `connection.server-info` reads, while connected: its arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<Json>,
}

fn engine_text(engine: EngineName) -> &'static str {
    match engine {
        EngineName::Mongodb => "MongoDB",
        EngineName::Redis => "Redis",
    }
}

fn button(label: &str, feature: &str, element: &str) -> OverviewButton {
    OverviewButton { label: label.to_owned(), feature: feature.to_owned(), element: element.to_owned() }
}

fn header_buttons(connected: bool) -> Vec<OverviewButton> {
    vec![
        button(text::REFRESH, "connection.server-info", "connection.overview@toolbar"),
        button(text::EDIT, "connection.edit", "connection.edit@toolbar"),
        if connected {
            button(text::DISCONNECT, "connection.disconnect", "connection.disconnect@toolbar")
        } else {
            button(text::CONNECT, "connection.connect", "connection.connect@toolbar")
        },
    ]
}

fn connection_lines(connection: &ConnectionView, connections: &ConnectionsState) -> Vec<String> {
    let saved = &connection.saved;
    let linked = saved.publishes_to.as_ref().and_then(|linked| saved_connection(connections, linked));
    let publishers: Vec<&str> = connections
        .saved
        .iter()
        .filter(|each| each.saved.engine == EngineName::Mongodb && each.saved.publishes_to.as_ref() == Some(&saved.id))
        .map(|each| each.saved.name.as_str())
        .collect();
    let mut lines = Vec::new();
    if let Some(ssh) = &saved.ssh {
        lines.push(text::through_ssh(&format!("{}@{}", ssh.username, ssh.host)));
    }
    // `Object.keys(connection.tls).length > 0`: a setting is there when it is written.
    if saved.tls.as_ref().is_some_and(|tls| {
        tls.ca_file.is_some()
            || tls.certificate_key_file.is_some()
            || tls.allow_invalid_certificates.is_some()
            || tls.allow_invalid_hostnames.is_some()
    }) {
        lines.push(text::TLS_SET.to_owned());
    }
    if saved.read_only {
        lines.push(text::READ_ONLY_LINE.to_owned());
    }
    if !saved.keeps_undo {
        lines.push(text::NO_UNDO.to_owned());
    }
    if let (EngineName::Mongodb, Some(linked)) = (saved.engine, linked) {
        lines.push(text::publishes(&linked.saved.name));
    }
    if saved.engine == EngineName::Redis && !publishers.is_empty() {
        lines.push(text::receives(&publishers.join(", ")));
    }
    lines
}

const SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// A number of bytes as the tree writes it: `512 B`, `1.5 KB`, `1.0 GB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < SIZE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", datardo_shared::js::js_number_text(math_round(value)))
    } else {
        format!("{} {}", to_fixed(value, 1), SIZE_UNITS.get(unit).copied().unwrap_or_default())
    }
}

/// A duration in seconds in its largest whole unit: `45 s`, `12 min`, `3 h`, `1 d`.
#[must_use]
pub fn duration_text(seconds: f64) -> String {
    let units: [(f64, &str); 3] = [(86_400.0, "d"), (3600.0, "h"), (60.0, "min")];
    match units.iter().find(|(size, _)| seconds >= *size) {
        None => format!("{} s", group_thousands(math_round(seconds))),
        Some((size, unit)) => format!("{} {unit}", group_thousands((seconds / size).floor())),
    }
}

fn topology_text(info: &MongoServerInfo) -> String {
    match &info.topology {
        MongoTopology::Standalone => text::STANDALONE.to_owned(),
        MongoTopology::ReplicaSet { name } => text::replica_set(name),
        MongoTopology::Sharded => text::SHARDED.to_owned(),
    }
}

fn role_text(role: MongoHostRole) -> &'static str {
    match role {
        MongoHostRole::Primary => "primary",
        MongoHostRole::Secondary => "secondary",
        MongoHostRole::Arbiter => "arbiter",
        MongoHostRole::Mongos => "mongos",
        MongoHostRole::Standalone => "standalone",
    }
}

fn row(label: &str, value: String) -> OverviewRow {
    OverviewRow { label: label.to_owned(), value }
}

fn mongo_section(info: &MongoServerInfo) -> ServerSection {
    ServerSection::Loaded {
        rows: vec![row(text::VERSION, info.version.clone()), row(text::TOPOLOGY, topology_text(info))],
        hosts: Some(HostRows {
            title: text::HOSTS.to_owned(),
            rows: info.hosts.iter().map(|host| (host.host.clone(), role_text(host.role).to_owned())).collect(),
        }),
    }
}

fn counted(value: Option<u64>) -> String {
    value.map_or_else(String::new, |value| group_thousands(value as f64))
}

fn sized(value: Option<u64>) -> String {
    value.map_or_else(String::new, |value| size_text(value as f64))
}

fn product_text(product: RedisProduct) -> &'static str {
    match product {
        RedisProduct::Redis => "Redis",
        RedisProduct::Valkey => "Valkey",
    }
}

fn redis_rows(info: &RedisServerInfo) -> Vec<OverviewRow> {
    let memory = info.memory.clone().unwrap_or_default();
    let clients = info.clients.clone().unwrap_or_default();
    let role = match &info.role {
        None => String::new(),
        Some(RedisRole::Master) => text::MASTER.to_owned(),
        Some(RedisRole::Replica { master_host, master_port }) => {
            text::replica_of(&format!("{master_host}:{master_port}"))
        }
    };
    let limit = match memory.limit {
        None => String::new(),
        Some(0) => text::NO_LIMIT.to_owned(),
        Some(limit) => size_text(limit as f64),
    };
    vec![
        row(text::VERSION, format!("{} {}", product_text(info.product), info.version)),
        row(text::MODE, info.mode.clone().unwrap_or_default()),
        row(text::ROLE, role),
        row(text::UPTIME, info.uptime_seconds.map_or_else(String::new, |seconds| duration_text(seconds as f64))),
        row(
            text::MEMORY,
            [
                format!("{} {}", text::USED, sized(memory.used)),
                format!("{} {}", text::PEAK, sized(memory.peak)),
                format!("{} {limit}", text::LIMIT),
                format!("{} {}", text::POLICY, memory.policy.unwrap_or_default()),
            ]
            .join(" · "),
        ),
        row(
            text::CLIENTS,
            [
                format!("{} {}", text::CONNECTED, counted(clients.connected)),
                format!("{} {}", text::BLOCKED, counted(clients.blocked)),
                format!("{} {}", text::LIMIT, counted(clients.limit)),
            ]
            .join(" · "),
        ),
    ]
}

fn server_section(server: Option<&Loaded<ServerInfo>>) -> ServerSection {
    match server {
        None | Some(Loaded::Loading) => ServerSection::Loading { text: text::LOADING.to_owned() },
        Some(Loaded::Failed { error }) => ServerSection::Failed { error: error.clone(), retry: text::RETRY.to_owned() },
        Some(Loaded::Loaded { value: ServerInfo::Mongodb(info) }) => mongo_section(info),
        Some(Loaded::Loaded { value: ServerInfo::Redis(info) }) => {
            ServerSection::Loaded { rows: redis_rows(info), hosts: None }
        }
    }
}

/// Feature: connection.overview — what the page shows, from the state of the connection and what was read.
#[must_use]
pub fn view(state: &OverviewState<'_>) -> Option<OverviewView> {
    let connection = saved_connection(state.connections, state.connection)?;
    let saved = &connection.saved;
    let live = connection_state(state.connections, &saved.id);
    let connected = live == ConnectionStateName::Connected;
    let state_line = match state.latency_ms {
        Some(latency) if connected => format!("{} · {}", state_text(live), latency_text(Some(latency))),
        _ => state_text(live).to_owned(),
    };
    let active = connected || matches!(live, ConnectionStateName::Connecting | ConnectionStateName::Reconnecting);
    Some(OverviewView {
        color: saved.color.clone(),
        name: saved.name.clone(),
        engine: engine_text(saved.engine).to_owned(),
        state: state_line,
        read_only: saved.read_only.then(|| text::READ_ONLY.to_owned()),
        buttons: header_buttons(active),
        connection: ConnectionSection {
            title: text::CONNECTION.to_owned(),
            rows: vec![
                row(text::ADDRESS, connection.address.clone().unwrap_or_else(|| saved.hosts.clone())),
                row(text::FOLDER, saved.folder.clone().unwrap_or_else(|| text::NO_FOLDER.to_owned())),
            ],
            lines: connection_lines(connection, state.connections),
        },
        server: connected.then(|| ServerPart { title: text::SERVER.to_owned(), section: server_section(state.server) }),
        read: connected.then(|| json!({ "connection": saved.id, "depth": "overview", "hosts": saved.hosts })),
    })
}

/// Feature: connection.overview — **Open overview** and Go to (**Overview**): `open Overview of <name>`, the tab of the
/// page, or the open one made active. Opening it does not connect.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do(text::TITLE, plan_text::NOTHING_TO_UNDO));
    };
    Ok(run(Plan {
        title: text::TITLE.to_owned(),
        steps: vec![Step::App(app_step(
            "connection.overview",
            json!({ "connection": connection.saved.id }),
            plan_text::open_overview(&connection.saved.name),
        ))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    mod connection_overview {
        use super::super::*;
        use crate::connection::testing::{assert_json, context_of, mongo_connection, on, redis_connection, state_with};

        fn local() -> ConnectionView {
            mongo_connection(
                &json!({ "ssh": { "host": "bastion", "port": 22, "username": "ops", "authentication": "agent" } }),
            )
        }

        fn cache() -> ConnectionView {
            redis_connection(&json!({ "readOnly": true, "keepsUndo": false }))
        }

        fn server(value: Json) -> Loaded<ServerInfo> {
            serde_json::from_value(value).unwrap()
        }

        fn page_of(
            connections: &ConnectionsState,
            connection: &ConnectionView,
            latency_ms: Option<f64>,
            server: Option<&Loaded<ServerInfo>>,
        ) -> OverviewView {
            view(&OverviewState { connections, connection: &connection.saved.id, latency_ms, server }).unwrap()
        }

        #[test]
        fn not_connected_shows_the_header_and_connection_only_with_connect_and_reads_nothing() {
            let state = state_with(&[local()], &[], true);
            let page = page_of(&state.connections, &local(), None, None);
            assert_eq!(page.state, "not connected");
            assert_eq!(
                page.buttons.iter().map(|button| button.label.as_str()).collect::<Vec<_>>(),
                vec!["Refresh", "Edit connection…", "Connect"]
            );
            assert_json(
                &page.connection.rows,
                &json!([
                    { "label": "Address", "value": "mongodb://ada@db1:27017/app" },
                    { "label": "Folder", "value": "None" },
                ]),
            );
            assert_eq!(page.connection.lines, vec!["Through the SSH tunnel ops@bastion"]);
            assert_eq!(page.server, None);
            assert_eq!(page.read, None);
        }

        #[test]
        fn connected_reads_the_server_and_shows_loading_until_it_has() {
            let state = state_with(&[local()], &[("c-local", "connected")], true);
            let page = page_of(&state.connections, &local(), Some(4.0), None);
            assert_eq!(page.state, "connected · 4 ms");
            assert_eq!(page.buttons.last().map(|button| button.label.as_str()), Some("Disconnect"));
            assert_json(&page.server.map(|server| server.section), &json!({ "kind": "loading", "text": "Loading…" }));
            assert_json(&page.read, &json!({ "connection": "c-local", "depth": "overview", "hosts": "db1:27017" }));
            let failed = server(json!({ "kind": "failed", "error": "NOPERM" }));
            let page = page_of(&state.connections, &local(), None, Some(&failed));
            assert_json(
                &page.server.map(|server| server.section),
                &json!({ "kind": "failed", "error": "NOPERM", "retry": "Retry" }),
            );
        }

        #[test]
        fn shows_a_replica_set_with_its_hosts_and_roles() {
            let state = state_with(&[local()], &[("c-local", "connected")], true);
            let loaded = server(json!({
                "kind": "loaded",
                "value": {
                    "engine": "mongodb",
                    "version": "8.2.1",
                    "topology": { "kind": "replica-set", "name": "rs0" },
                    "hosts": [
                        { "host": "db1:27017", "role": "primary" },
                        { "host": "db2:27017", "role": "secondary" },
                    ],
                },
            }));
            let page = page_of(&state.connections, &local(), None, Some(&loaded));
            assert_json(
                &page.server.map(|server| server.section),
                &json!({
                    "kind": "loaded",
                    "rows": [
                        { "label": "Version", "value": "8.2.1" },
                        { "label": "Topology", "value": "Replica set rs0" },
                    ],
                    "hosts": {
                        "title": "Hosts",
                        "rows": [["db1:27017", "primary"], ["db2:27017", "secondary"]],
                    },
                }),
            );
        }

        #[test]
        fn shows_the_role_of_a_redis_replica_its_uptime_and_memory() {
            let info = server(json!({
                "kind": "loaded",
                "value": {
                    "engine": "redis",
                    "product": "Redis",
                    "version": "7.2.4",
                    "redisVersion": "7.2.4",
                    "mode": "standalone",
                    "role": { "kind": "replica", "masterHost": "10.0.0.5", "masterPort": "6379" },
                    "uptimeSeconds": 90_000,
                    "memory": { "used": 1536, "peak": 1_073_741_824_u64, "limit": 0, "policy": "noeviction" },
                    "clients": { "connected": 1204, "blocked": 0, "limit": 10_000 },
                },
            }));
            let state = state_with(&[cache()], &[("c-cache", "connected")], true);
            let page = page_of(&state.connections, &cache(), None, Some(&info));
            assert_eq!(page.read_only.as_deref(), Some("Read-only"));
            assert_eq!(
                page.connection.lines,
                vec![
                    "Read-only: Datardo refuses writes through this connection",
                    "Changes aren’t kept in the undo history"
                ]
            );
            let rows = match page.server.map(|server| server.section) {
                Some(ServerSection::Loaded { rows, .. }) => rows,
                _ => vec![],
            };
            assert_json(
                &rows,
                &json!([
                    { "label": "Version", "value": "Redis 7.2.4" },
                    { "label": "Mode", "value": "standalone" },
                    { "label": "Role", "value": "replica of 10.0.0.5:6379" },
                    { "label": "Uptime", "value": "1 d" },
                    { "label": "Memory", "value": "Used 1.5 KB · Peak 1.0 GB · Limit no limit · Eviction policy noeviction" },
                    { "label": "Clients", "value": "Connected 1,204 · Blocked 0 · Limit 10,000" },
                ]),
            );
        }

        #[test]
        fn writes_sizes_and_durations_as_the_tree_does() {
            assert_eq!(size_text(512.0), "512 B");
            assert_eq!(size_text(1536.0), "1.5 KB");
            assert_eq!(size_text(1_073_741_824.0), "1.0 GB");
            assert_eq!(duration_text(45.0), "45 s");
            assert_eq!(duration_text(86_400.0), "1 d");
        }

        #[test]
        fn is_a_page_tab_of_the_connection_opened_by_its_app_step_without_connecting() {
            assert_json(
                &overview_shows(&local().saved.id),
                &json!({ "kind": "page", "connection": "c-local", "page": "overview", "title": "Overview" }),
            );
            let state = state_with(&[local()], &[], true);
            let outcome = plan(&context_of("connection.overview", state, on(&local())), &Answers::new()).unwrap();
            let steps = match outcome {
                Outcome::Run { plan } => plan.steps,
                _ => vec![],
            };
            assert_json(
                &steps,
                &json!([{
                    "kind": "app",
                    "action": "connection.overview",
                    "args": { "connection": "c-local" },
                    "text": "open Overview of Local",
                }]),
            );
        }
    }
}
