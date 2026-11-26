//! Ported from `src/features/mcp/deployment-tools.ts`
//! Feature: mcp.deployment-tools
//!
//! Read the state of the MongoDB deployment rather than its data: the server's status (`server_status`), the sizes of
//! the databases and collections (`database_stats`), the replica set and its oplog (`replica_set_status`), and the
//! sharded cluster (`sharding_status`). They write nothing and change no setting: they never step down a primary and
//! never start or stop the balancer. They show hosts and replica set names, never a connection string.

use super::arguments::{int_arg, string_arg, tool_connection};
use super::output_limits::counted;
use super::read_data::mcp_settings;
use super::tool::deployment::{DeploymentKind, deployment_of, not_authorized};
use super::tool::explain::locale_text;
use super::tool::mongo::{MongoPlace, list_of, mongo_call, mongo_command, number_in, record_of, text_in};
use super::tool::program::{ToolResult, ToolSession, problem, reply_at, reply_or_problem};
use super::tool::replica::{hello_member_lines, member_lines, oplog_line, settings_line};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, connection_prop, end_of, group_of, integer_prop, step_in, string_prop,
};
use super::tool::server_status::{bytes_text, server_line, status_lines, topology_text};
use super::tool::sharding::{ShardingReply, sharding_text};
use super::types::{PropertySchema, ToolCall, ToolEnd, ToolGroup, ToolStep, failed_reply, is_failed};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::{js_number_text, locale_compare, string_of, utf16_cmp};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;
use std::cmp::Ordering;

/// The app action the main process answers on a mongos with the reads of the Sharding section (`monitor.sharding`).
pub const SHARDING_ACTION: &str = "monitor.sharding";

/// The server's message without the command it quotes, and the role it needs when it is a missing privilege.
#[must_use]
pub fn failure_text(reply: &Json, role: &str) -> String {
    let message = failed_reply(reply).map_or_else(|| string_of(Some(reply)), |failure| failure.message);
    let message = match message.find(" to execute command {") {
        Some(at) => message.get(..at).unwrap_or_default().to_owned(),
        None => message,
    };
    format!("{message}{}", if not_authorized(reply) { format!(" (needs {role})") } else { String::new() })
}

fn command(value: Json) -> JsonObject {
    value.as_object().cloned().unwrap_or_default()
}

fn server_status(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let deployment = deployment_of(session, &connection)?;
    let admin = MongoPlace::database(&connection.saved.id, "admin");
    let replies = session.send(vec![mongo_command(
        &admin,
        command(json!({ "serverStatus": 1, "repl": 0, "metrics": 0, "locks": 0 })),
    )])?;
    let reply = reply_at(&replies, 0);
    let failed = is_failed(reply);
    let status = if failed { JsonObject::new() } else { record_of(Some(reply)) };
    let mut lines = vec![
        server_line(&deployment.hello, &status, &connection.saved.name, deployment.version.as_deref()),
        format!("Topology: {}.", topology_text(&deployment.hello, &status)),
    ];
    if failed {
        lines.push(format!(
            "Note: serverStatus could not be read: {}. Only what hello and buildInfo tell is shown.",
            failure_text(reply, "the clusterMonitor role")
        ));
    } else {
        lines.extend(status_lines(&status, deployment.kind == DeploymentKind::ReplicaSet));
    }
    Ok(lines.join("\n"))
}

/// The sizes of a database, or why they could not be read.
struct DatabaseSizes {
    name: String,
    stats: JsonObject,
    error: Option<String>,
}

fn on_disk(sizes: &DatabaseSizes) -> f64 {
    number_in(sizes.stats.get("storageSize")).unwrap_or(0.0) + number_in(sizes.stats.get("indexSize")).unwrap_or(0.0)
}

#[allow(clippy::float_cmp)]
fn database_line(sizes: &DatabaseSizes) -> String {
    if let Some(error) = &sizes.error {
        return format!("- {}: could not be read: {error}", sizes.name);
    }
    let s = &sizes.stats;
    let views = number_in(s.get("views")).unwrap_or(0.0);
    let indexes = number_in(s.get("indexes")).unwrap_or(0.0);
    format!(
        "- {}: {}{}, {}, data {}, storage {}, {} {} {}",
        sizes.name,
        counted(number_in(s.get("collections")).unwrap_or(0.0), "collection", None),
        if views > 0.0 { format!(", {}", counted(views, "view", None)) } else { String::new() },
        counted(number_in(s.get("objects")).unwrap_or(0.0), "document", None),
        bytes_text(s.get("dataSize")),
        bytes_text(s.get("storageSize")),
        locale_text(indexes),
        if indexes == 1.0 { "index" } else { "indexes" },
        bytes_text(s.get("indexSize"))
    )
}

/// The size of a collection, or why it could not be read.
struct CollectionSizes {
    name: String,
    storage: JsonObject,
    size: f64,
    error: Option<String>,
}

#[allow(clippy::float_cmp, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn collection_lines(session: &mut ToolSession<'_>, place: &MongoPlace, limit: f64) -> ToolResult<Vec<String>> {
    let replies = session.send(vec![mongo_call(place, "listCollections", vec![json!({}), json!({})], None)])?;
    let entries: Vec<JsonObject> =
        list_of(Some(reply_or_problem(reply_at(&replies, 0), "")?)).iter().map(|each| record_of(Some(each))).collect();
    let names: Vec<String> = entries
        .iter()
        .map(|each| text_in(each.get("name")).unwrap_or_default().to_owned())
        .filter(|name| !name.starts_with("system."))
        .collect();
    let mut views: Vec<String> = entries
        .iter()
        .filter(|each| each.get("type").and_then(Json::as_str) == Some("view"))
        .map(|each| string_of(each.get("name")))
        .collect();
    views.sort_by(|one, other| utf16_cmp(one, other));
    let collections: Vec<&String> = names.iter().filter(|name| !views.contains(name)).collect();
    let stats = json!([{ "$collStats": { "storageStats": {} } }]);
    let replies = session.send(
        collections
            .iter()
            .map(|name| {
                let at = MongoPlace::collection(&place.connection, &place.database, name);
                mongo_call(&at, "aggregate", vec![stats.clone(), json!({})], None)
            })
            .collect(),
    )?;
    let mut sized: Vec<CollectionSizes> = collections
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let reply = reply_at(&replies, index);
            if is_failed(reply) {
                CollectionSizes {
                    name: (*name).clone(),
                    storage: JsonObject::new(),
                    size: -1.0,
                    error: Some(failure_text(
                        reply,
                        "the collStats privilege, e.g. the dbAdmin or clusterMonitor role",
                    )),
                }
            } else {
                let storage = record_of(record_of(list_of(Some(reply)).first()).get("storageStats"));
                let size = number_in(storage.get("size")).unwrap_or(0.0);
                CollectionSizes { name: (*name).clone(), storage, size, error: None }
            }
        })
        .collect();
    sized.sort_by(|one, other| {
        (other.size - one.size)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| locale_compare(&one.name, &other.name))
    });
    if sized.is_empty() && views.is_empty() {
        return Ok(vec![format!("{} has no collections.", place.database)]);
    }
    let mut lines = vec![format!(
        "Collections of {} ({}), largest data first{}:",
        place.database,
        sized.len(),
        if sized.len() as f64 > limit { format!("; the first {}", js_number_text(limit)) } else { String::new() }
    )];
    lines.extend(sized.iter().take(limit as usize).map(|each| {
        if let Some(error) = &each.error {
            return format!("- {}: could not be read: {error}", each.name);
        }
        let s = &each.storage;
        let indexes = number_in(s.get("nindexes"));
        format!(
            "- {}{}: {}, data {}, storage {}, {} {} {}",
            each.name,
            if s.get("capped") == Some(&Json::Bool(true)) { " (capped)" } else { "" },
            counted(number_in(s.get("count")).unwrap_or(0.0), "document", None),
            bytes_text(s.get("size")),
            bytes_text(s.get("storageSize")),
            indexes.map_or_else(|| "?".to_owned(), js_number_text),
            if indexes == Some(1.0) { "index" } else { "indexes" },
            bytes_text(s.get("totalIndexSize"))
        )
    }));
    if !views.is_empty() {
        lines.push(format!("Views ({}): {}", views.len(), views.join(", ")));
    }
    Ok(lines)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn database_stats(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let database = string_arg(session.args, "database")?;
    let limit = int_arg(session.args, "limit", [50.0, 1.0, 1000.0])?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let id = &connection.saved.id;
    let admin = MongoPlace::database(id, "admin");
    let replies =
        session.send(vec![mongo_command(&admin, command(json!({ "listDatabases": 1, "nameOnly": true })))])?;
    let listed = record_of(Some(reply_or_problem(reply_at(&replies, 0), "listDatabases failed: ")?));
    let names: Vec<String> = list_of(listed.get("databases"))
        .iter()
        .map(|each| text_in(record_of(Some(each)).get("name")).unwrap_or_default().to_owned())
        .collect();
    if let Some(database) = &database
        && !names.contains(database)
    {
        return Err(problem(format!(
            "The database {database} doesn't exist on {}: use list_databases.",
            connection.saved.name
        )));
    }
    let chosen: Vec<String> = database.as_ref().map_or_else(|| names.clone(), |database| vec![database.clone()]);
    let replies = session.send(
        chosen
            .iter()
            .map(|name| mongo_command(&MongoPlace::database(id, name), command(json!({ "dbStats": 1 }))))
            .collect(),
    )?;
    let mut sizes: Vec<DatabaseSizes> = chosen
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let reply = reply_at(&replies, index);
            if is_failed(reply) {
                DatabaseSizes {
                    name: name.clone(),
                    stats: JsonObject::new(),
                    error: Some(failure_text(
                        reply,
                        "the dbStats privilege on the database, e.g. the dbAdmin or clusterMonitor role",
                    )),
                }
            } else {
                DatabaseSizes { name: name.clone(), stats: record_of(Some(reply)), error: None }
            }
        })
        .collect();
    sizes.sort_by(|one, other| (on_disk(other) - on_disk(one)).partial_cmp(&0.0).unwrap_or(Ordering::Equal));
    let sum = |key: &str| sizes.iter().fold(0.0, |total, each| total + number_in(each.stats.get(key)).unwrap_or(0.0));
    let mut lines = vec![];
    if database.is_none() {
        let more = if sizes.len() as f64 > limit {
            format!(
                "; the first {}, {} more are not listed",
                js_number_text(limit),
                js_number_text(sizes.len() as f64 - limit)
            )
        } else {
            String::new()
        };
        lines.push(format!(
            "{} on {}, largest on disk (storage + indexes) first{more}:",
            counted(sizes.len() as f64, "database", None),
            connection.saved.name
        ));
    }
    lines.extend(sizes.iter().take(limit as usize).map(database_line));
    if database.is_none() && sizes.len() > 1 {
        lines.push(format!(
            "Total: {} documents, data {}, storage {}, indexes {}.",
            locale_text(sum("objects")),
            bytes_text(Some(&js_number(sum("dataSize")))),
            bytes_text(Some(&js_number(sum("storageSize")))),
            bytes_text(Some(&js_number(sum("indexSize"))))
        ));
    }
    if let Some(database) = &database {
        lines.push(String::new());
        lines.extend(collection_lines(session, &MongoPlace::database(id, database), limit)?);
    }
    Ok(lines.join("\n"))
}

fn replica_set_status(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let deployment = deployment_of(session, &connection)?;
    let name = &connection.saved.name;
    let me = text_in(deployment.hello.get("me")).unwrap_or(name);
    match deployment.kind {
        DeploymentKind::Mongos => {
            return Ok(format!(
                "{name} is a mongos (a sharded cluster's router), not a replica set member: use sharding_status for the shards, or connect to a shard's replica set to see its members."
            ));
        }
        DeploymentKind::Standalone => {
            return Ok(format!(
                "{me} is a standalone server, not a replica set member: there are no members, no replication and no oplog."
            ));
        }
        DeploymentKind::ReplicaSet => {}
    }
    let admin = MongoPlace::database(&connection.saved.id, "admin");
    let oplog = MongoPlace::collection(&connection.saved.id, "local", "oplog.rs");
    let ends = |natural: i64| json!({ "projection": { "ts": 1, "wall": 1 }, "sort": { "$natural": natural } });
    let replies = session.send(vec![
        mongo_command(&admin, command(json!({ "replSetGetStatus": 1 }))),
        mongo_command(&admin, command(json!({ "replSetGetConfig": 1 }))),
        mongo_call(&oplog, "aggregate", vec![json!([{ "$collStats": { "storageStats": {} } }]), json!({})], None),
        mongo_call(&oplog, "find", vec![json!({}), ends(1)], Some(1)),
        mongo_call(&oplog, "find", vec![json!({}), ends(-1)], Some(1)),
    ])?;
    let (status, config, stats, first, last) = (
        reply_at(&replies, 0),
        reply_at(&replies, 1),
        reply_at(&replies, 2),
        reply_at(&replies, 3),
        reply_at(&replies, 4),
    );
    let configured = if is_failed(config) { None } else { Some(record_of(record_of(Some(config)).get("config"))) };
    let term = if is_failed(status) { None } else { number_in(record_of(Some(status)).get("term")) };
    let members = if is_failed(status) {
        hello_member_lines(&deployment.hello)
    } else {
        member_lines(&record_of(Some(status)), configured.as_ref())?
    };
    let oplog_failed = [stats, first, last].into_iter().find(|each| is_failed(each));
    let mut notes = vec![];
    if is_failed(status) {
        notes.push(format!(
            "replSetGetStatus: {}. Members are from hello alone: only names and which one is the primary, without health, lag or heartbeats.",
            failure_text(status, "the clusterMonitor role")
        ));
    }
    if is_failed(config) && !is_failed(status) {
        notes.push(format!(
            "replSetGetConfig: {}: priority, votes, hidden, delay and tags are missing.",
            failure_text(config, "the clusterMonitor role")
        ));
    }
    let mut lines = vec![
        format!(
            "Replica set {}{}, connected to {me}. Primary: {}.",
            deployment.set_name.as_deref().unwrap_or("?"),
            term.map_or_else(String::new, |term| format!(", term {}", js_number_text(term))),
            text_in(deployment.hello.get("primary")).unwrap_or("none (no primary: writes fail until one is elected)")
        ),
        String::new(),
        format!("Members ({}):", members.len()),
    ];
    lines.extend(members);
    lines.extend(settings_line(configured.as_ref()));
    lines.push(String::new());
    lines.push(match oplog_failed {
        None => oplog_line(stats, first, last)?,
        Some(failed) => {
            format!("Oplog: could not be read: {}.", failure_text(failed, "read access to the local database"))
        }
    });
    lines.extend(notes.iter().map(|note| format!("Note: {note}")));
    Ok(lines.join("\n"))
}

fn sharding_status(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let events = int_arg(session.args, "events", [20.0, 0.0, 100.0])?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let deployment = deployment_of(session, &connection)?;
    let me = text_in(deployment.hello.get("me")).unwrap_or(&connection.saved.name);
    match deployment.kind {
        DeploymentKind::Standalone => return Ok(format!("{me} is a standalone server: it is not a sharded cluster.")),
        DeploymentKind::ReplicaSet => {
            return Ok(if deployment.hello.contains_key("configsvr") {
                format!(
                    "{me} is a config server of a sharded cluster, not a mongos: connect to a mongos to see the shards, the sharded collections and the balancer."
                )
            } else {
                format!(
                    "{me} is a replica set member, not a mongos: it is not a sharded cluster (use replica_set_status)."
                )
            });
        }
        DeploymentKind::Mongos => {}
    }
    let reply = session
        .app(SHARDING_ACTION, json!({ "connection": connection.saved.id.as_str(), "events": js_number(events) }))?
        .unwrap_or(Json::Null);
    let read_data = mcp_settings(&session.context.state.settings).read_data;
    if is_failed(&reply) && !read_data {
        // The server's text of what it could not read may quote shard key values: only what failed is said.
        return Err(problem(
            "The sharded cluster could not be read: its text is left out because datardo.mcp.readData is off.",
        ));
    }
    let read = record_of(Some(reply_or_problem(&reply, "The sharded cluster could not be read: ")?));
    let read: ShardingReply = serde_json::from_value(Json::Object(read)).map_err(Failure::from)?;
    Ok(sharding_text(&read, read_data))
}

fn connection_only() -> Vec<(&'static str, PropertySchema)> {
    vec![("connection", connection_prop())]
}

fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "server_status",
            title: "Server status".to_owned(),
            description: "The state of the server a connection points to: host, mongod or mongos and version, uptime, storage engine, topology, connections, operation counters, network, memory, WiredTiger cache, global lock queues, asserts and transactions.".to_owned(),
            properties: connection_only(),
            required: vec!["connection"],
            reads_data: false,
            run: server_status,
        },
        ToolDeclaration {
            name: "database_stats",
            title: "Database statistics".to_owned(),
            description: "Every database (or the one given) largest on disk first, with collections, views, documents, data, storage and index sizes and a total; with database, also its collections, largest data first, and its views.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", string_prop("One database (also lists its collections); every database when omitted.")),
                ("limit", integer_prop(1.0, 1000.0, 50.0, "Databases, or collections of the database, listed.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: database_stats,
        },
        ToolDeclaration {
            name: "replica_set_status",
            title: "Replica set status".to_owned(),
            description: "The replica set of a connection: its name, term, primary, every member (state, health, uptime, last applied, lag, heartbeat, ping, sync source, priority, votes, hidden, arbiter, delay, tags), the settings and the oplog window and size. On a standalone server or a mongos it says so.".to_owned(),
            properties: connection_only(),
            required: vec!["connection"],
            reads_data: false,
            run: replica_set_status,
        },
        ToolDeclaration {
            name: "sharding_status",
            title: "Sharding status".to_owned(),
            description: "On a mongos: the balancer, migrations of the last 24 hours, shards, sharded collections with their key, chunks, data per shard and balance, and the recent changelog events, failures first. On another server it says what it is. Never starts or stops the balancer.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("events", integer_prop(0.0, 100.0, 20.0, "Recent changelog and balancer events listed.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: sharding_status,
        },
    ]
}

/// The step of a call of a tool of this group.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step_in(&declarations(), context, call)
}

/// The tools of this group.
#[must_use]
pub fn group() -> ToolGroupOf {
    group_of(ToolGroup::DeploymentTools, &declarations(), step)
}

/// Feature: mcp.deployment-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.deployment-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_deployment_tools {
        use super::super::*;
        use crate::mcp::testing::{
            AppAsked, Driven, Replies, StateOptions, answer_of, drive, failed, failure_of, hello, mcp_state, name_of,
            ported_step,
        };
        use crate::mcp::tool::sharding_reply::sharding_reply;
        use crate::monitor::parts::failure::PartRead;
        use crate::monitor::read_sharding::cluster_of;
        use crate::monitor::read_sharding_events::sharding_events;
        use crate::monitor::sharding_replies::{changelog, cluster_replies};
        use crate::monitor::testing::NOW;
        use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
        use datardo_shared::state::AppState;

        fn server<'a>(kind: &'a str, rest: impl Fn(&MongoRequest) -> Option<Json> + 'a) -> Replies<'a> {
            Replies::mongo(move |request| Some(server_reply(kind, &rest, request)))
        }

        fn server_reply(kind: &str, rest: &impl Fn(&MongoRequest) -> Option<Json>, request: &MongoRequest) -> Json {
            match name_of(request).as_str() {
                "runCommand:hello" => hello(kind),
                "runCommand:buildInfo" => json!({ "version": "8.0.4", "ok": 1 }),
                name => rest(request).unwrap_or_else(|| failed(&format!("unexpected {name}"), None)),
            }
        }

        const WRITES: [&str; 8] = [
            "insert",
            "update",
            "delete",
            "findAndModify",
            "replSetStepDown",
            "balancerStart",
            "balancerStop",
            "setParameter",
        ];

        fn wrote_nothing(sent: &[ConnectionRequest]) {
            for each in sent {
                let EngineRequest::Mongodb(request) = &each.request else { panic!("a Redis request") };
                let name = name_of(request);
                assert!(!WRITES.iter().any(|word| name.ends_with(word)));
                assert!(
                    !["insert", "update", "delete", "replace", "drop", "create"]
                        .iter()
                        .any(|word| request.method.starts_with(word))
                );
            }
        }

        fn run(tool: &str, replies: &Replies<'_>) -> Driven {
            drive(ported_step, tool, json!({ "connection": "Local" }), replies, mcp_state(StateOptions::default()))
        }

        #[test]
        fn says_the_topology_of_a_standalone_server_and_of_a_primary() {
            let standalone = run("server_status", &server("standalone", |_| Some(json!({ "ok": 1 }))));
            assert!(answer_of(&standalone).contains("Topology: standalone server."));
            wrote_nothing(&standalone.sent);
            let primary = run("server_status", &server("primary", |_| Some(json!({ "ok": 1 }))));
            assert!(answer_of(&primary).contains(
                "Topology: member of the replica set rs0, state PRIMARY; primary host:27017, 1 electable member."
            ));
            assert!(!answer_of(&primary).contains("mongodb://"));
        }

        #[test]
        fn shows_what_hello_and_build_info_tell_without_the_cluster_monitor_role() {
            let text = answer_of(&run(
                "server_status",
                &server("primary", |_| {
                    Some(failed("not authorized on admin to execute command { serverStatus: 1 }", Some(13)))
                }),
            ));
            assert!(text.contains(
                "serverStatus could not be read: not authorized on admin (needs the clusterMonitor role). Only what hello and buildInfo tell is shown."
            ));
        }

        #[test]
        fn says_a_standalone_server_has_no_replica_set_and_points_a_mongos_to_sharding_status() {
            assert_eq!(
                answer_of(&run("replica_set_status", &server("standalone", |_| None))),
                "host:27017 is a standalone server, not a replica set member: there are no members, no replication and no oplog."
            );
            assert!(answer_of(&run("replica_set_status", &server("mongos", |_| None))).contains("use sharding_status"));
        }

        #[test]
        fn says_what_a_server_that_is_not_a_mongos_is() {
            assert_eq!(
                answer_of(&run("sharding_status", &server("standalone", |_| None))),
                "host:27017 is a standalone server: it is not a sharded cluster."
            );
            assert_eq!(
                answer_of(&run("sharding_status", &server("primary", |_| None))),
                "host:27017 is a replica set member, not a mongos: it is not a sharded cluster (use replica_set_status)."
            );
        }

        fn shards() -> Json {
            json!([{ "name": "shard0", "replSet": "rs-a", "members": ["a:27018"], "zones": [], "primaryOf": ["shop"] }])
        }

        #[test]
        fn asks_the_monitor_for_the_shards_of_a_mongos_never_moving_the_balancer() {
            let replies = Replies {
                app: Some(Box::new(|_, _| {
                    Some(json!({
                        "shards": shards(),
                        "zones": [],
                        "collections": [],
                        "balancer": { "enabled": true, "running": false },
                        "errors": [],
                    }))
                })),
                ..server("mongos", |_| None)
            };
            let driven = run("sharding_status", &replies);
            assert_eq!(
                driven.apps,
                vec![AppAsked {
                    action: "monitor.sharding".to_owned(),
                    args: json!({ "connection": "c-local", "events": 20 })
                }]
            );
            assert!(answer_of(&driven).contains("Shards (1)"));
            wrote_nothing(&driven.sent);
        }

        #[test]
        fn leaves_out_the_events_details_and_the_server_s_texts_with_datardo_mcp_read_data_off() {
            let reply = json!({
                "shards": shards(),
                "zones": [],
                "collections": [],
                "balancer": { "enabled": true, "running": false },
                "events": [{
                    "time": "2026-01-01T00:00:00Z",
                    "what": "moveChunk.commit",
                    "ns": "shop.orders",
                    "shard": "shard0",
                    "summary": "min { customerId: \"ada@example.com\" }",
                    "failed": false,
                }],
                "errors": ["config.settings: not authorized on config to execute command { find: \"settings\" }"],
            });
            let sharding = |read_data: bool, answer: Json| {
                let state: AppState = mcp_state(StateOptions {
                    settings: Some(json!({ "datardo.mcp.readData": read_data })),
                    ..StateOptions::default()
                });
                let replies =
                    Replies { app: Some(Box::new(move |_, _| Some(answer.clone()))), ..server("mongos", |_| None) };
                drive(ported_step, "sharding_status", json!({ "connection": "Local" }), &replies, state)
            };
            let off = answer_of(&sharding(false, reply.clone()));
            assert!(!off.contains("ada@example.com"));
            assert!(!off.contains("not authorized"));
            assert!(off.contains(
                "(the events' details are left out: they quote shard key values and datardo.mcp.readData is off)"
            ));
            assert!(off.contains("- config.settings"));
            let on = answer_of(&sharding(true, reply.clone()));
            assert!(on.contains("ada@example.com"));
            assert!(on.contains("not authorized on config"));
            let mut refused = reply;
            refused.as_object_mut().unwrap().remove("events");
            refused.as_object_mut().unwrap().insert("eventsError".to_owned(), json!("refused at ada"));
            assert!(!answer_of(&sharding(false, refused)).contains("ada"));
            assert_eq!(
                failure_of(&sharding(
                    false,
                    json!({ "kind": "error", "message": "secret text", "code": 13, "codeName": "Unauthorized" })
                )),
                "The sharded cluster could not be read: its text is left out because datardo.mcp.readData is off."
            );
        }

        #[test]
        fn answers_monitor_sharding_with_the_shards_the_collections_and_the_newest_events_of_the_cluster() {
            let events = sharding_events(&[Json::Array(changelog()), json!([])]);
            let cluster = cluster_of(&cluster_replies(&[]), NOW);
            let reply = sharding_reply(&cluster, Some(&events), 2).unwrap();
            assert_eq!(
                reply.shards.iter().map(|shard| shard.name.as_str()).collect::<Vec<_>>(),
                ["shard01", "shard02"]
            );
            let first = serde_json::to_value(&reply.shards[0]).unwrap();
            assert_eq!(first["replSet"], json!("shard01"));
            assert_eq!(first["members"], json!(["s1a:27018", "s1b:27018"]));
            assert_eq!(first["zones"], json!(["east"]));
            let balancer = reply.balancer.clone().unwrap();
            assert!(balancer.enabled);
            assert_eq!(balancer.mode.as_deref(), Some("full"));
            assert_eq!(balancer.running, Some(false));
            let orders = reply.collections.iter().find(|each| each.ns == "shop.orders").unwrap();
            assert_eq!(orders.key, "{ customerId: 1, _id: \"hashed\" }");
            assert!(orders.balancing);
            let users = reply.collections.iter().find(|each| each.ns == "shop.users").unwrap();
            assert_eq!(users.unique, Some(true));
            assert!(!users.balancing);
            let shown = reply.events.clone().unwrap();
            assert_eq!(shown.len(), 2);
            let time = shown[0].time.as_bytes();
            assert!(time.len() > 11 && time[4] == b'-' && time[7] == b'-' && time[10] == b'T');
            assert!(time[..4].iter().chain(&time[5..7]).chain(&time[8..10]).all(u8::is_ascii_digit));
            assert!(sharding_reply(&cluster, Some(&events), 0).unwrap().events.is_none());
            let refused = PartRead::Failed {
                failure: crate::monitor::parts::failure::Failure { message: "refused".to_owned(), code: None },
            };
            assert_eq!(sharding_reply(&cluster, Some(&refused), 20).unwrap().events_error.as_deref(), Some("refused"));
        }

        #[test]
        fn lists_the_two_largest_of_five_databases_with_limit_2_and_says_three_more_are_not_listed() {
            let sizes = [("a", 10), ("b", 50), ("c", 30), ("d", 20), ("e", 40)];
            let replies = Replies::mongo(move |request| {
                let name = name_of(request);
                if name == "runCommand:listDatabases" {
                    let databases: Vec<Json> = sizes.iter().map(|(each, _)| json!({ "name": each })).collect();
                    return Some(json!({ "databases": databases, "ok": 1 }));
                }
                let size = sizes.iter().find(|(each, _)| *each == request.database).map(|(_, size)| *size);
                Some(match size {
                    Some(size) if name == "runCommand:dbStats" => json!({
                        "collections": 1, "objects": 1, "dataSize": size, "storageSize": size, "indexSize": 0, "indexes": 1, "ok": 1,
                    }),
                    _ => failed(&format!("unexpected {name}"), None),
                })
            });
            let driven = drive(
                ported_step,
                "database_stats",
                json!({ "connection": "Local", "limit": 2 }),
                &replies,
                mcp_state(StateOptions::default()),
            );
            let text = answer_of(&driven);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "5 databases on Local, largest on disk (storage + indexes) first; the first 2, 3 more are not listed:"
            );
            assert!(text.contains("- b: "));
            assert!(text.contains("- e: "));
            assert!(!text.contains("- a: "));
            wrote_nothing(&driven.sent);
        }

        #[test]
        fn refuses_a_database_that_does_not_exist() {
            let driven = drive(
                ported_step,
                "database_stats",
                json!({ "connection": "Local", "database": "nope" }),
                &Replies::mongo(|_| Some(json!({ "databases": [{ "name": "shop" }], "ok": 1 }))),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(
                driven.end,
                ToolEnd::Fail { message: "The database nope doesn't exist on Local: use list_databases.".to_owned() }
            );
        }
    }
}
