//! Ported from `src/features/connection/server-info.ts`
//! Feature: connection.server-info — reads the version of the server and what kind of deployment it is, for the
//! connection island, the test of the form, the Overview page and every feature that must know what the server can do.

use super::types::{connection_by_id, json_fields};
use crate::javascript::parse_int;
use datardo_shared::connection::{
    MongoHost, MongoHostRole, MongoServerInfo, MongoTopology, RedisClients, RedisMemory, RedisProduct, RedisRole,
    RedisServerInfo, ServerInfo,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest, redis_command};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{BYTES_TAG, Json, JsonObject, json_bytes, to_json};
use datardo_shared::text_units::js_trim;
use serde_json::json;
use std::collections::HashMap;

/// How long the server has to answer each request (Datardo's choice: the ping's 5 seconds).
pub const SERVER_INFO_TIME_LIMIT_MS: u64 = 5000;

/// What is read: what connecting and testing need, or also what the Overview page shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ServerInfoDepth {
    /// What connecting and testing need.
    Connect,
    /// Also what the Overview page shows.
    Overview,
}

fn admin_command(command: &str) -> EngineRequest {
    let mut argument = JsonObject::new();
    argument.insert(command.to_owned(), json!({ "$numberInt": "1" }));
    EngineRequest::Mongodb(MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![Json::Object(argument)],
        limit: None,
        time_limit_ms: Some(SERVER_INFO_TIME_LIMIT_MS),
        session: None,
    })
}

fn info(section: &str) -> EngineRequest {
    let mut request = redis_command(0, &["INFO", section]);
    request.time_limit_ms = Some(SERVER_INFO_TIME_LIMIT_MS);
    EngineRequest::Redis(request)
}

/// The requests that tell what a server is, in the order [`parse`] reads their replies.
#[must_use]
pub fn server_info_requests(engine: EngineName, depth: ServerInfoDepth) -> Vec<EngineRequest> {
    match (engine, depth) {
        (EngineName::Mongodb, _) => vec![admin_command("hello"), admin_command("buildInfo")],
        (EngineName::Redis, ServerInfoDepth::Connect) => vec![info("server")],
        (EngineName::Redis, ServerInfoDepth::Overview) => {
            vec![info("server"), info("replication"), info("memory"), info("clients")]
        }
    }
}

/// Feature: connection.server-info — the requests for a saved connection: `{ connection, depth }`.
///
/// # Errors
///
/// No connection is saved with that id.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_fields(Some(args));
    let id = ConnectionId::from(fields.get("connection").and_then(Json::as_str).unwrap_or(""));
    let Some(connection) = connection_by_id(context, &id) else {
        return Err(Failure::new(format!("No connection is saved with the id {id}.")));
    };
    let depth = if fields.get("depth").and_then(Json::as_str) == Some("overview") {
        ServerInfoDepth::Overview
    } else {
        ServerInfoDepth::Connect
    };
    let requests = server_info_requests(connection.saved.engine, depth)
        .into_iter()
        .map(|each| ConnectionRequest { connection: id.clone(), request: each })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// The lines of `INFO` as `name:value`, in their order; lines that start with `#` and empty lines are skipped. A
/// name given twice keeps its first place and its last value.
#[must_use]
pub fn info_fields(text: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if line.starts_with('#') || js_trim(line).is_empty() {
            continue;
        }
        let (name, value) = (js_trim(name).to_owned(), js_trim(value).to_owned());
        match fields.iter_mut().find(|(each, _)| *each == name) {
            Some(field) => field.1 = value,
            None => fields.push((name, value)),
        }
    }
    fields
}

/// The numbers of a version, compared number by number: `6.2.0` is at least `[6, 2]`, `6.0.20` is not.
#[must_use]
pub fn is_version_at_least(version: &str, least: &[f64]) -> bool {
    let numbers: Vec<f64> = version.split('.').map(parse_int).collect();
    for (index, wanted) in least.iter().enumerate() {
        let number = numbers.get(index).copied().unwrap_or(0.0);
        #[allow(clippy::float_cmp)]
        if number.is_nan() || number != *wanted {
            return !number.is_nan() && number > *wanted;
        }
    }
    true
}

/// A count of `INFO`, as `/^-?\d+(\.\d+)?$/` and `Number` read it; kept when it is a whole number from 0.
fn number(value: Option<&String>) -> Option<u64> {
    let value = value?;
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) =
        unsigned.split_once('.').map_or((unsigned, None), |(whole, fraction)| (whole, Some(fraction)));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || fraction.is_some_and(|fraction| !digits(fraction)) {
        return None;
    }
    let parsed = value.parse::<f64>().ok()?;
    if parsed.fract() != 0.0 || parsed < 0.0 || parsed > 18_446_744_073_709_551_615.0 {
        return None;
    }
    // A whole number from 0 within the range of u64.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = parsed as u64;
    Some(count)
}

fn redis_role(fields: &HashMap<String, String>) -> Option<RedisRole> {
    match fields.get("role").map(String::as_str) {
        Some("master") => Some(RedisRole::Master),
        Some("slave") => Some(RedisRole::Replica {
            master_host: fields.get("master_host").cloned().unwrap_or_default(),
            master_port: fields.get("master_port").cloned().unwrap_or_default(),
        }),
        _ => None,
    }
}

/// What a Redis server is, from the text of its `INFO` sections.
#[must_use]
pub fn redis_server_info(texts: &[String]) -> RedisServerInfo {
    let fields: HashMap<String, String> = texts.iter().flat_map(|text| info_fields(text)).collect();
    let redis_version = fields.get("redis_version").cloned().unwrap_or_default();
    let valkey = fields.get("valkey_version").cloned();
    let memory = RedisMemory {
        used: number(fields.get("used_memory")),
        peak: number(fields.get("used_memory_peak")),
        limit: number(fields.get("maxmemory")),
        policy: fields.get("maxmemory_policy").cloned(),
    };
    let clients = RedisClients {
        connected: number(fields.get("connected_clients")),
        blocked: number(fields.get("blocked_clients")),
        limit: number(fields.get("maxclients")),
    };
    RedisServerInfo {
        product: if valkey.is_none() { RedisProduct::Redis } else { RedisProduct::Valkey },
        version: valkey.unwrap_or_else(|| redis_version.clone()),
        redis_version,
        mode: fields.get("redis_mode").cloned(),
        role: redis_role(&fields),
        uptime_seconds: number(fields.get("uptime_in_seconds")),
        memory: (memory != RedisMemory::default()).then_some(memory),
        clients: (clients != RedisClients::default()).then_some(clients),
    }
}

fn strings(value: Option<&Json>) -> Vec<String> {
    match value {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

fn mongo_topology(hello: &JsonObject) -> MongoTopology {
    if hello.get("msg").and_then(Json::as_str) == Some("isdbgrid") {
        return MongoTopology::Sharded;
    }
    match hello.get("setName").and_then(Json::as_str) {
        Some(name) => MongoTopology::ReplicaSet { name: name.to_owned() },
        None => MongoTopology::Standalone,
    }
}

fn mongo_hosts(hello: &JsonObject, topology: &MongoTopology, written: &[String]) -> Vec<MongoHost> {
    match topology {
        MongoTopology::ReplicaSet { .. } => {
            let arbiters = strings(hello.get("arbiters"));
            let primary = hello.get("primary").and_then(Json::as_str);
            let mut members = strings(hello.get("hosts"));
            members.extend(strings(hello.get("passives")));
            members.extend(arbiters.iter().cloned());
            members
                .into_iter()
                .map(|host| {
                    let role = if Some(host.as_str()) == primary {
                        MongoHostRole::Primary
                    } else if arbiters.contains(&host) {
                        MongoHostRole::Arbiter
                    } else {
                        MongoHostRole::Secondary
                    };
                    MongoHost { host, role }
                })
                .collect()
        }
        MongoTopology::Sharded => {
            written.iter().map(|host| MongoHost { host: host.clone(), role: MongoHostRole::Mongos }).collect()
        }
        MongoTopology::Standalone => written
            .iter()
            .take(1)
            .map(|host| MongoHost { host: host.clone(), role: MongoHostRole::Standalone })
            .collect(),
    }
}

/// What a MongoDB server is, from its `hello` and its `buildInfo` (canonical Extended JSON); `written` are the hosts
/// of the connection string.
#[must_use]
pub fn mongo_server_info(hello: &JsonObject, build_info: &JsonObject, written: &[String]) -> MongoServerInfo {
    let topology = mongo_topology(hello);
    MongoServerInfo {
        version: build_info.get("version").and_then(Json::as_str).unwrap_or("").to_owned(),
        hosts: mongo_hosts(hello, &topology, written),
        topology,
    }
}

/// A reply that is a document: an object that does not carry bytes.
fn document_of(reply: Option<&Reply>) -> Option<&JsonObject> {
    match reply? {
        Reply::Mongo(Json::Object(object)) | Reply::App(Json::Object(object)) => {
            (!(object.len() == 1 && object.contains_key(BYTES_TAG))).then_some(object)
        }
        _ => None,
    }
}

/// The text of a reply of Redis: its bytes decoded, a string as it is, anything else empty.
fn text_of_reply(reply: &Reply) -> String {
    match reply {
        Reply::Redis(redis) => {
            redis.bytes().map(|bytes| String::from_utf8_lossy(bytes).into_owned()).unwrap_or_default()
        }
        Reply::Mongo(value) | Reply::App(value) => match value {
            Json::String(text) => text.clone(),
            other => json_bytes(other).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default(),
        },
        Reply::Failed { .. } => String::new(),
    }
}

/// Feature: connection.server-info — what the server is, from the replies to [`server_info_requests`]: MongoDB's
/// `hello` and `buildInfo`, or the text of Redis's `INFO` sections. `args.hosts` are the hosts of the connection
/// string, for a standalone and a sharded cluster.
#[must_use]
pub fn server_info_of(replies: &[Reply], args: &Json) -> ServerInfo {
    if let (Some(hello), Some(build_info)) = (document_of(replies.first()), document_of(replies.get(1))) {
        let hosts: Vec<String> = args
            .get("hosts")
            .and_then(Json::as_str)
            .map(|hosts| hosts.split(',').filter(|host| !host.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        return ServerInfo::Mongodb(mongo_server_info(hello, build_info, &hosts));
    }
    let texts: Vec<String> = replies.iter().map(text_of_reply).collect();
    ServerInfo::Redis(redis_server_info(&texts))
}

/// Feature: connection.server-info — [`server_info_of`] as the JSON the runner gives back.
///
/// # Errors
///
/// None.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&server_info_of(replies, args)))
}

fn topology_text(info: &MongoServerInfo) -> &str {
    match &info.topology {
        MongoTopology::ReplicaSet { name } => name,
        MongoTopology::Sharded => "sharded cluster",
        MongoTopology::Standalone => "standalone",
    }
}

/// The version with its first two numbers: `8.0`, `7.4`.
#[must_use]
pub fn short_version(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// What the connection island shows: **MongoDB 8.0 · rs0**, **Redis 7.4 · replica**.
#[must_use]
pub fn server_text(info: &ServerInfo) -> String {
    match info {
        ServerInfo::Mongodb(mongo) => format!("MongoDB {} · {}", short_version(&mongo.version), topology_text(mongo)),
        ServerInfo::Redis(redis) => {
            let product = match redis.product {
                RedisProduct::Redis => "Redis",
                RedisProduct::Valkey => "Valkey",
            };
            let role = if matches!(redis.role, Some(RedisRole::Replica { .. })) { "replica" } else { "standalone" };
            format!("{product} {} · {role}", short_version(&redis.version))
        }
    }
}

/// Feature: connection.server-info.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.server-info", request, parse, after: None };

#[cfg(test)]
mod connection_server_info {
    use super::*;
    use crate::connection::connect::server_refusal;
    use crate::connection::testing::{
        app_context, assert_json, assert_match, mongo_reply, redis_connection, started, state_of,
    };
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::json::Bytes;

    macro_rules! reply {
        ($name:literal) => {
            include_str!(concat!("../../../../test/fixtures/replies/", $name, ".json"))
        };
    }

    macro_rules! redis {
        ($name:literal) => {
            Reply::Redis(RedisReply::Bytes(Bytes(
                include_bytes!(concat!("../../../../test/fixtures/replies/", $name, ".txt")).to_vec(),
            )))
        };
    }

    fn mongo(text: &str) -> Reply {
        Reply::Mongo(mongo_reply(text))
    }

    fn text(text: &str) -> Reply {
        Reply::App(Json::String(text.to_owned()))
    }

    fn info_of(replies: &[Reply], args: &Json) -> Json {
        to_json(&server_info_of(replies, args))
    }

    fn command_text(request: &EngineRequest) -> String {
        match request {
            EngineRequest::Redis(redis) => {
                redis.command.iter().map(|word| word.as_text().unwrap_or("")).collect::<Vec<_>>().join(" ")
            }
            EngineRequest::Mongodb(_) => String::new(),
        }
    }

    #[test]
    fn asks_mongodb_hello_then_build_info_on_admin_and_redis_the_info_sections() {
        let requests = server_info_requests(EngineName::Mongodb, ServerInfoDepth::Connect);
        assert_match(&requests[0], &json!({ "engine": "mongodb", "database": "admin", "method": "runCommand" }));
        assert_match(&requests[0], &json!({ "arguments": [{ "hello": { "$numberInt": "1" } }] }));
        assert_match(&requests[1], &json!({ "arguments": [{ "buildInfo": { "$numberInt": "1" } }] }));
        let sections: Vec<String> =
            server_info_requests(EngineName::Redis, ServerInfoDepth::Overview).iter().map(command_text).collect();
        assert_eq!(sections, ["INFO server", "INFO replication", "INFO memory", "INFO clients"]);
        assert_eq!(server_info_requests(EngineName::Redis, ServerInfoDepth::Connect).len(), 1);
    }

    #[test]
    fn asks_the_server_of_a_saved_connection() {
        let connection = redis_connection(&json!({}));
        let context = app_context("connection.server-info", state_of(std::slice::from_ref(&connection)));
        let read = started(request(&context, &json!({ "connection": "c-cache", "depth": "overview" })));
        assert_match(&read, &json!({ "kind": "engine" }));
    }

    #[test]
    fn mongodb_a_standalone_of_8_2_recorded_with_the_version_of_build_info_and_the_host_written() {
        let replies = [mongo(reply!("mongodb-8.2-standalone-hello")), mongo(reply!("mongodb-8.2-buildInfo"))];
        let info = server_info_of(&replies, &json!({ "hosts": "localhost:27017" }));
        let json = to_json(&info);
        assert_match(&json, &json!({ "engine": "mongodb", "topology": { "kind": "standalone" } }));
        assert!(json["version"].as_str().is_some_and(|version| version.starts_with("8.2.")));
        assert_json(&json["hosts"], &json!([{ "host": "localhost:27017", "role": "standalone" }]));
        assert_eq!(server_text(&info), "MongoDB 8.2 · standalone");
    }

    #[test]
    fn mongodb_a_replica_set_recorded_is_named_by_set_name_and_its_hosts_carry_their_role() {
        let replies = [mongo(reply!("mongodb-8.2-replica-set-hello")), mongo(reply!("mongodb-8.2-buildInfo"))];
        let info = server_info_of(&replies, &Json::Null);
        let json = to_json(&info);
        assert_match(&json, &json!({ "engine": "mongodb", "topology": { "kind": "replica-set", "name": "testset" } }));
        let roles: Vec<&Json> = json["hosts"].as_array().into_iter().flatten().map(|each| &each["role"]).collect();
        assert_eq!(roles, [&json!("primary")]);
        assert_eq!(server_text(&info), "MongoDB 8.2 · testset");
    }

    #[test]
    fn mongodb_a_mongos_recorded_msg_isdbgrid_is_a_sharded_cluster_with_the_hosts_written() {
        let replies = [mongo(reply!("mongodb-8.2-sharded-hello")), mongo(reply!("mongodb-8.2-buildInfo"))];
        let info = server_info_of(&replies, &json!({ "hosts": "a:27017,b:27017" }));
        let json = to_json(&info);
        assert_match(&json, &json!({ "engine": "mongodb", "topology": { "kind": "sharded" } }));
        assert_json(
            &json["hosts"],
            &json!([{ "host": "a:27017", "role": "mongos" }, { "host": "b:27017", "role": "mongos" }]),
        );
        assert_eq!(server_text(&info), "MongoDB 8.2 · sharded cluster");
    }

    #[test]
    fn mongodb_passives_and_arbiters_of_hello_are_hosts_with_their_roles() {
        let replies = [
            Reply::Mongo(
                json!({ "setName": "rs0", "hosts": ["a:1", "b:1"], "passives": ["c:1"], "arbiters": ["d:1"], "primary": "b:1" }),
            ),
            Reply::Mongo(json!({ "version": "8.0.4" })),
        ];
        let info = server_info_of(&replies, &Json::Null);
        assert_json(
            &to_json(&info)["hosts"],
            &json!([
                { "host": "a:1", "role": "secondary" },
                { "host": "b:1", "role": "primary" },
                { "host": "c:1", "role": "secondary" },
                { "host": "d:1", "role": "arbiter" },
            ]),
        );
        assert_eq!(server_text(&info), "MongoDB 8.0 · rs0");
    }

    #[test]
    fn redis_a_standalone_7_4_recorded_with_its_role_memory_and_clients() {
        let replies = [
            redis!("redis-7.4-info-server"),
            redis!("redis-7.4-info-replication"),
            redis!("redis-7.4-info-memory"),
            redis!("redis-7.4-info-clients"),
        ];
        let info = server_info_of(&replies, &Json::Null);
        let json = to_json(&info);
        assert_match(
            &json,
            &json!({ "engine": "redis", "product": "Redis", "mode": "standalone", "role": { "kind": "master" } }),
        );
        assert!(json["redisVersion"].as_str().is_some_and(|version| version.starts_with("7.4.")));
        assert!(json["memory"]["used"].as_f64().is_some_and(|used| used > 0.0));
        assert!(json["clients"]["connected"].as_f64().is_some_and(|connected| connected > 0.0));
        assert_eq!(server_text(&info), "Redis 7.4 · standalone");
        assert!(server_refusal(&info).is_none());
    }

    #[test]
    fn redis_a_replica_recorded_is_a_replica_of_its_master_host_and_port() {
        let replies = [redis!("redis-7.4-replica-info-server"), redis!("redis-7.4-replica-info-replication")];
        let info = server_info_of(&replies, &Json::Null);
        assert_match(
            &info,
            &json!({ "role": { "kind": "replica", "masterHost": "host.docker.internal", "masterPort": "6390" } }),
        );
        assert_eq!(server_text(&info), "Redis 7.4 · replica");
    }

    #[test]
    fn redis_cluster_and_sentinel_modes_recorded_are_refused() {
        let cluster = server_info_of(&[redis!("redis-7.4-cluster-info-server")], &Json::Null);
        let sentinel = server_info_of(&[redis!("redis-7.4-sentinel-info-server")], &Json::Null);
        assert_match(&cluster, &json!({ "mode": "cluster" }));
        let refusal = server_refusal(&cluster);
        assert_eq!(refusal.as_ref().map(|refusal| refusal.code), Some("connection.connect/redis-cluster"));
        assert_eq!(refusal.map(|refusal| refusal.message), Some("Redis Cluster is not supported yet.".to_owned()));
        assert_eq!(server_refusal(&sentinel).map(|refusal| refusal.code), Some("connection.connect/redis-sentinel"));
    }

    #[test]
    fn redis_versions_are_compared_number_by_number() {
        assert!(is_version_at_least("6.2.0", &[6.0, 2.0]));
        assert!(is_version_at_least("7.4.1", &[6.0, 2.0]));
        assert!(!is_version_at_least("6.0.20", &[6.0, 2.0]));
        assert!(is_version_at_least("10.0.0", &[6.0, 2.0]));
        let old: ServerInfo = serde_json::from_value(
            json!({ "engine": "redis", "product": "Redis", "version": "5.0.14", "redisVersion": "5.0.14" }),
        )
        .unwrap_or_else(|_| server_info_of(&[], &Json::Null));
        assert_eq!(
            server_refusal(&old).map(|refusal| refusal.message),
            Some("Redis 5.0.14 is too old: Datardo needs Redis 6.2 or later.".to_owned())
        );
    }

    #[test]
    fn redis_valkey_is_shown_by_valkey_version_and_accepted_by_redis_version() {
        let info = server_info_of(
            &[text(
                "# Server\r\nredis_version:7.2.4\r\nserver_name:valkey\r\nvalkey_version:8.0.1\r\nredis_mode:standalone\r\n",
            )],
            &Json::Null,
        );
        assert_match(&info, &json!({ "product": "Valkey", "version": "8.0.1", "redisVersion": "7.2.4" }));
        assert_eq!(server_text(&info), "Valkey 8.0 · standalone");
        assert!(server_refusal(&info).is_none());
    }

    #[test]
    fn info_lines_are_name_value_comments_empty_lines_and_missing_names_give_nothing() {
        let fields =
            info_fields("# Server\r\n\r\nredis_version:7.4.1\r\nlistener0:name=tcp,port=6379\r\nnot a field\r\n");
        let get = |name: &str| fields.iter().find(|(each, _)| each == name).map(|(_, value)| value.as_str());
        assert_eq!(get("redis_version"), Some("7.4.1"));
        assert_eq!(get("listener0"), Some("name=tcp,port=6379"));
        assert_eq!(get("# Server"), None);
        assert_eq!(get("redis_mode"), None);
        assert_match(
            &info_of(&[text("")], &Json::Null),
            &json!({ "engine": "redis", "version": "", "redisVersion": "" }),
        );
    }

    #[test]
    fn the_connection_island_shows_the_first_two_numbers_of_the_version() {
        let info = server_info_of(
            &[Reply::Mongo(json!({ "version": "7.0.12" })), Reply::Mongo(json!({ "version": "7.0.12" }))],
            &Json::Null,
        );
        assert_eq!(server_text(&info), "MongoDB 7.0 · standalone");
    }
}
