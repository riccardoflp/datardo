//! Ported from `src/features/monitor/read-replication.ts`
//! Feature: monitor.read-replication
//!
//! The kind of server, the members of its replica set with their configuration, and the size and window of the oplog.
//! Two steps: `hello` sends `db.adminCommand({ hello: 1 })`; on a replica set, `replica-set`, with `hello` (the reply
//! of the first step), sends `replSetGetStatus` and `replSetGetConfig`, the `$collStats` of `local.oplog.rs`, and its
//! first and last entries. Each request of the second step may fail alone.
//!
//! A continuing read (D84). Started with `{ connection }`, as the Replication section starts it, it reads `hello`, then
//! the replica set when there is one, and sends one result at its end ([`ReplicationResult`]); the call of the replica
//! set carries the server `hello` found in `run`. Started with `{ connection, step }` and no `run` (the after of
//! `monitor.step-down`), it reads that step alone and gives what the step read ([`ReplicationRead`]).
//! Ported from Mongoster's `src/monitor.ts › loadReplication`; `src/replication.ts › helloMembers`.

use super::parts::ejson::{date_of, field, int, list_of, number_of, text_of, timestamp_of};
use super::parts::failure::{Failure, PartRead, failed_part, failure_of, part_of, read_value};
use super::parts::requests::{CollectionCall, admin_command, collection_call, engine_read};
use super::replication_lag::{ReplicaMember, members as paired_members};
use super::types::{is_on, read_connection, text_arg};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What `hello` says the server is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ServerKind {
    /// A mongos.
    Mongos,
    /// A server without a replica set.
    Standalone {
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
    },
    /// A member of a replica set.
    ReplicaSet {
        /// The name of the set.
        set_name: String,
        /// The server, as it names itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        me: Option<String>,
        /// The primary, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        primary: Option<String>,
    },
}

/// The election settings of the configuration.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct ElectionSettings {
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub timeout_millis: Option<f64>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub heartbeat_millis: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chaining_allowed: Option<bool>,
}

/// The size and the window of the oplog.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OplogWindow {
    /// Its size.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Its largest size.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub max_size: Option<f64>,
    /// Its entries.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub count: Option<f64>,
    /// The time of the first entry, in milliseconds since 1970.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub first: Option<f64>,
    /// The time of the last entry, in milliseconds since 1970.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub last: Option<f64>,
    /// The seconds between the first and the last entry's timestamps, 0 at least.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<f64>,
}

/// What the second step gives, on a replica set.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaSetRead {
    /// The name of the set.
    pub set_name: String,
    /// The server, as it names itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me: Option<String>,
    /// The primary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    /// The term of the election.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub term: Option<f64>,
    /// The protocol version of the configuration.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<f64>,
    /// The election settings.
    pub election: ElectionSettings,
    /// The members.
    pub members: Vec<ReplicaMember>,
    /// The failure of `replSetGetStatus`: the members are then those `hello` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_failure: Option<Failure>,
    /// The failure of `replSetGetConfig`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_failure: Option<Failure>,
    /// The size and window of the oplog, or the failure of their reads.
    pub oplog: PartRead<OplogWindow>,
}

/// What a step gives.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ReplicationRead {
    /// What `hello` says.
    Hello {
        /// The kind of server, or the failure of `hello`.
        server: PartRead<ServerKind>,
        /// The reply of `hello`, when it was read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hello: Option<Json>,
    },
    /// The replica set.
    ReplicaSet {
        /// What was read of it.
        replica_set: Box<ReplicaSetRead>,
    },
}

fn oplog_call(method: &str, arguments: Vec<Json>, limit: Option<u64>) -> MongoRequest {
    collection_call(CollectionCall {
        database: "local".to_owned(),
        collection: "oplog.rs".to_owned(),
        method: method.to_owned(),
        arguments,
        limit,
        time_limit_ms: None,
    })
}

fn edge_entry(direction: f64) -> MongoRequest {
    oplog_call(
        "find",
        vec![
            json!({}),
            json!({ "projection": { "ts": int(1.0), "wall": int(1.0) }, "sort": { "$natural": int(direction) },
                "limit": int(1.0) }),
        ],
        Some(1),
    )
}

/// Whether the call reads the replica set: its step is `replica-set`. The first call of a resumed run reads `hello`,
/// whatever step the arguments kept.
fn reads_replica_set(args: &Json) -> bool {
    !is_on(args, "resume") && text_arg(args, "step") == Some("replica-set")
}

/// Feature: monitor.read-replication — `hello`, or the requests of a replica set.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = read_connection(args);
    if !reads_replica_set(args) {
        return Ok(ReadStart::Request(engine_read(
            &connection,
            vec![admin_command(json!({ "hello": int(1.0) }), None)],
        )));
    }
    Ok(ReadStart::Request(engine_read(
        &connection,
        vec![
            admin_command(json!({ "replSetGetStatus": int(1.0) }), None),
            admin_command(json!({ "replSetGetConfig": int(1.0) }), None),
            oplog_call("aggregate", vec![json!([{ "$collStats": { "storageStats": {} } }])], None),
            edge_entry(1.0),
            edge_entry(-1.0),
        ],
    )))
}

/// What `hello` says the server is: a mongos for `isdbgrid`, a standalone server without `setName`.
#[must_use]
pub fn server_kind_of(hello: &Json) -> ServerKind {
    let me = text_of(field(hello, "me")).map(str::to_owned);
    let set_name = text_of(field(hello, "setName"));
    if field(hello, "msg").and_then(Json::as_str) == Some("isdbgrid") {
        return ServerKind::Mongos;
    }
    match set_name {
        None => ServerKind::Standalone { me },
        Some(set_name) => ServerKind::ReplicaSet {
            set_name: set_name.to_owned(),
            me,
            primary: text_of(field(hello, "primary")).map(str::to_owned),
        },
    }
}

fn names(value: Option<&Json>) -> Vec<String> {
    list_of(value).iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

/// The members `hello` names, when `replSetGetStatus` is refused (rule 3).
#[must_use]
pub fn hello_members(hello: &Json) -> Vec<ReplicaMember> {
    let listed: Vec<(String, bool, Option<f64>)> = names(field(hello, "hosts"))
        .into_iter()
        .map(|name| (name, false, None))
        .chain(names(field(hello, "passives")).into_iter().map(|name| (name, false, Some(0.0))))
        .chain(names(field(hello, "arbiters")).into_iter().map(|name| (name, true, None)))
        .collect();
    let me = text_of(field(hello, "me"));
    let primary = field(hello, "primary");
    let secondary = field(hello, "secondary") == Some(&Json::Bool(true));
    listed
        .into_iter()
        .enumerate()
        .map(|(id, (name, arbiter, priority))| {
            let self_ = Some(name.as_str()) == me;
            let state = if primary.and_then(Json::as_str) == Some(name.as_str()) {
                "PRIMARY"
            } else if arbiter {
                "ARBITER"
            } else if self_ && secondary {
                "SECONDARY"
            } else {
                "?"
            };
            #[allow(clippy::cast_precision_loss, reason = "a replica set has few members")]
            let id = id as f64;
            ReplicaMember {
                id,
                status: Some(json!({ "hello": name })),
                name,
                state: state.to_owned(),
                healthy: true,
                self_,
                uptime: None,
                last_applied: None,
                lag_seconds: None,
                last_heartbeat: None,
                ping_ms: None,
                sync_source: None,
                message: None,
                priority,
                votes: None,
                delay_seconds: None,
                build_indexes: None,
                hidden: false,
                arbiter,
                tags: Vec::new(),
                config: None,
            }
        })
        .collect()
}

fn election_of(config: Option<&Json>) -> ElectionSettings {
    let settings = field(config, "settings");
    ElectionSettings {
        timeout_millis: number_of(field(settings, "electionTimeoutMillis")),
        heartbeat_millis: number_of(field(settings, "heartbeatIntervalMillis")),
        chaining_allowed: field(settings, "chainingAllowed").and_then(Json::as_bool),
    }
}

/// The time of an edge entry: its `wall`, else its timestamp's seconds.
fn entry_time(entry: Option<&Json>) -> Option<f64> {
    let seconds = timestamp_of(field(entry, "ts")).map(|timestamp| timestamp.t);
    date_of(field(entry, "wall")).or_else(|| seconds.map(|seconds| seconds * 1000.0))
}

/// The window of the oplog from its `$collStats` and its first and last entries (rule 4).
#[must_use]
pub fn oplog_window_of(stats: &Json, first: &Json, last: &Json) -> OplogWindow {
    let storage = field(list_of(stats).first(), "storageStats");
    let first_entry = list_of(first).first();
    let last_entry = list_of(last).first();
    let first_seconds = timestamp_of(field(first_entry, "ts")).map(|timestamp| timestamp.t);
    let last_seconds = timestamp_of(field(last_entry, "ts")).map(|timestamp| timestamp.t);
    OplogWindow {
        size: number_of(field(storage, "size")),
        max_size: number_of(field(storage, "maxSize")),
        count: number_of(field(storage, "count")),
        first: entry_time(first_entry),
        last: entry_time(last_entry),
        window_seconds: first_seconds.zip(last_seconds).map(|(first, last)| (last - first).max(0.0)),
    }
}

fn oplog_part(stats: &Json, first: &Json, last: &Json) -> PartRead<OplogWindow> {
    match failure_of(stats).or_else(|| failure_of(first)).or_else(|| failure_of(last)) {
        None => read_value(oplog_window_of(stats, first, last)),
        Some(failure) => failed_part(failure),
    }
}

/// What the second step gives, from its five replies and the reply of `hello`.
#[must_use]
pub fn replica_set_of(replies: &[Json], hello: &Json) -> ReplicaSetRead {
    let reply = |index: usize| replies.get(index).unwrap_or(&Json::Null);
    let (status, config, stats, first, last) = (reply(0), reply(1), reply(2), reply(3), reply(4));
    let kind = server_kind_of(hello);
    let status_failure = failure_of(status);
    let config_failure = failure_of(config);
    let configuration = if config_failure.is_none() { field(config, "config") } else { None };
    let (set_name, me, primary) = match kind {
        ServerKind::ReplicaSet { set_name, me, primary } => (set_name, me, primary),
        _ => (text_of(field(status, "set")).unwrap_or_default().to_owned(), None, None),
    };
    ReplicaSetRead {
        set_name,
        me,
        primary,
        term: number_of(field(status, "term")),
        protocol_version: number_of(field(configuration, "protocolVersion")),
        election: election_of(configuration),
        members: if status_failure.is_none() {
            paired_members(list_of(field(status, "members")), list_of(field(configuration, "members")))
        } else {
            hello_members(hello)
        },
        status_failure,
        config_failure,
        oplog: oplog_part(stats, first, last),
    }
}

/// What `hello` says, or the replica set, from the replies as JSON.
#[must_use]
pub fn replication_read(replies: &[Json], args: &Json) -> ReplicationRead {
    if !reads_replica_set(args) {
        let hello = replies.first();
        let server = part_of(hello.unwrap_or(&Json::Null), server_kind_of);
        let hello = match server {
            PartRead::Read { .. } => hello.cloned(),
            PartRead::Failed { .. } => None,
        };
        return ReplicationRead::Hello { server, hello };
    }
    ReplicationRead::ReplicaSet {
        replica_set: Box::new(replica_set_of(replies, field(args, "hello").unwrap_or(&Json::Null))),
    }
}

/// Feature: monitor.read-replication — what `hello` says, or the replica set.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&replication_read(&replies, args)))
}

/// The arguments of the second step, when `hello` found a replica set; `None` when nothing more is read.
#[must_use]
pub fn replica_set_args(connection: &str, read: &ReplicationRead) -> Option<Json> {
    match read {
        ReplicationRead::Hello { server: PartRead::Read { value: ServerKind::ReplicaSet { .. } }, hello } => Some(
            json!({ "connection": connection, "step": "replica-set", "hello": hello.clone().unwrap_or(Json::Null) }),
        ),
        _ => None,
    }
}

/// What a read of the Replication section sends at its end: the kind of server, and its replica set when it is one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplicationResult {
    /// What `hello` says the server is, or the failure of `hello`.
    pub server: PartRead<ServerKind>,
    /// The replica set, when `hello` found one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_set: Option<Box<ReplicaSetRead>>,
}

/// What a call of a run carries from the calls before it: the server `hello` found.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct ReplicationRun {
    server: PartRead<ServerKind>,
}

/// What the arguments of a call say of the run it is in.
#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
struct ReplicationCarried {
    /// What the calls before it found; none on the first call of a run, and on a step read alone.
    #[serde(default)]
    run: Option<ReplicationRun>,
    /// The first call of a resumed run: it starts again from `hello`.
    #[serde(default)]
    resume: bool,
}

fn carried_of(args: &Json) -> ReplicationCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

fn ended(delta: Json) -> ReadStep {
    ReadStep { delta, next: ReadNext::End }
}

/// Feature: monitor.read-replication — what a call sends and what follows it. A step asked alone (a `step` and no
/// `run`) gives what it read and ends. In a run, `hello` sends nothing and reads the replica set next, with the server it
/// found in `run`, when it found one; the run ends with the server and the replica set ([`ReplicationResult`]).
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let carried = carried_of(args);
    let run = if carried.resume { None } else { carried.run };
    if run.is_none() && !carried.resume && text_arg(args, "step").is_some() {
        return ended(result.clone());
    }
    let Ok(read) = serde_json::from_value::<ReplicationRead>(result.clone()) else {
        return ended(Json::Null);
    };
    match (read, run) {
        (ReplicationRead::ReplicaSet { replica_set }, Some(ReplicationRun { server })) => {
            ended(to_json(&ReplicationResult { server, replica_set: Some(replica_set) }))
        }
        (ReplicationRead::ReplicaSet { .. }, None) => ended(result.clone()),
        (hello, _) => {
            let connection = text_arg(args, "connection").unwrap_or_default();
            let following = replica_set_args(connection, &hello);
            let ReplicationRead::Hello { server, .. } = hello else {
                return ended(Json::Null);
            };
            match following {
                Some(Json::Object(mut following)) => {
                    following.insert("run".to_owned(), to_json(&ReplicationRun { server }));
                    ReadStep { delta: Json::Null, next: ReadNext::Continue(Json::Object(following)) }
                }
                _ => ended(to_json(&ReplicationResult { server, replica_set: None })),
            }
        }
    }
}

/// Feature: monitor.read-replication.
pub const READ_REPLICATION: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "monitor.read-replication", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod monitor_read_replication {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::parts::units::span_text;
        use crate::monitor::testing::{context_of, date, failed, int, local, recorded, requests_of, timestamp};

        fn hello() -> Json {
            recorded("hello-replica-set")
        }

        fn replica_set_replies() -> Vec<Json> {
            vec![
                recorded("repl-set-get-status"),
                recorded("repl-set-get-config"),
                recorded("oplog-coll-stats"),
                recorded("oplog-first"),
                recorded("oplog-last"),
            ]
        }

        fn context() -> Context {
            context_of("monitor.read-replication")
        }

        /// What a call of a run reads, from the arguments it is started with.
        fn sent_by(args: &Json) -> Vec<Json> {
            requests_of(request(&context(), args))
                .iter()
                .map(|each| each.collection.clone().map_or_else(|| each.arguments[0].clone(), Json::String))
                .collect()
        }

        /// The step of a call of the read started with `args`, which `replies` answered.
        fn step_of(args: &Json, replies: &[Json]) -> ReadStep {
            next(&context(), &to_json(&replication_read(replies, args)), args)
        }

        fn continued(step: &ReadStep) -> Json {
            let ReadNext::Continue(following) = &step.next else { panic!("not continued: {:?}", step.next) };
            following.clone()
        }

        fn start() -> Json {
            json!({ "connection": local().saved.id })
        }

        #[test]
        fn sends_only_hello_on_a_standalone_server() {
            assert_eq!(sent_by(&start()), vec![json!({ "hello": { "$numberInt": "1" } })]);
            let step = step_of(&start(), &[recorded("hello-standalone")]);
            assert_eq!(step.next, ReadNext::End);
            assert_match(&step.delta, &json!({ "server": { "kind": "read", "value": { "kind": "standalone" } } }));
            assert_eq!(step.delta.get("replicaSet"), None);
        }

        #[test]
        fn says_a_mongos_for_msg_isdbgrid() {
            let step = step_of(&start(), &[json!({ "msg": "isdbgrid", "ok": int(1) })]);
            assert_eq!(step.next, ReadNext::End);
            assert_eq!(step.delta, json!({ "server": { "kind": "read", "value": { "kind": "mongos" } } }));
        }

        #[test]
        fn sends_the_five_requests_of_a_replica_set_with_the_hello_of_the_first_step() {
            let first = step_of(&start(), &[hello()]);
            assert_eq!(first.delta, Json::Null);
            let following = continued(&first);
            assert_match(&following, &json!({ "connection": local().saved.id, "step": "replica-set" }));
            assert_eq!(following["hello"], hello());
            assert_eq!(
                sent_by(&following),
                vec![
                    json!({ "replSetGetStatus": { "$numberInt": "1" } }),
                    json!({ "replSetGetConfig": { "$numberInt": "1" } }),
                    json!("oplog.rs"),
                    json!("oplog.rs"),
                    json!("oplog.rs"),
                ]
            );
            let sent = requests_of(request(&context(), &following));
            assert_match(
                &sent[3].arguments[1],
                &json!({ "sort": { "$natural": { "$numberInt": "1" } }, "limit": { "$numberInt": "1" } }),
            );
            assert_match(&sent[4].arguments[1], &json!({ "sort": { "$natural": { "$numberInt": "-1" } } }));
        }

        #[test]
        fn ends_with_the_server_hello_found_and_the_replica_set() {
            let following = continued(&step_of(&start(), &[hello()]));
            let step = step_of(&following, &replica_set_replies());
            assert_eq!(step.next, ReadNext::End);
            assert_match(
                &step.delta,
                &json!({ "server": { "kind": "read", "value": { "kind": "replica-set", "setName": "testset",
                    "primary": "localhost:27017" } }, "replicaSet": { "setName": "testset", "members": [{}] } }),
            );
            assert_eq!(step.delta.as_object().map(|delta| delta.len()), Some(2));
        }

        #[test]
        fn ends_with_the_failure_of_hello_and_reads_nothing_more() {
            let step = step_of(&start(), &[failed("connection refused", None)]);
            assert_eq!(step.next, ReadNext::End);
            assert_eq!(
                step.delta,
                json!({ "server": { "kind": "failed", "failure": { "message": "connection refused" } } })
            );
        }

        #[test]
        fn reads_a_step_asked_alone_and_gives_what_it_read_as_monitor_step_down_asks_hello() {
            let args = json!({ "connection": local().saved.id, "step": "hello" });
            assert_eq!(sent_by(&args), vec![json!({ "hello": { "$numberInt": "1" } })]);
            let read = to_json(&replication_read(&[hello()], &args));
            let step = next(&context(), &read, &args);
            assert_eq!(step, ReadStep { delta: read, next: ReadNext::End });
            assert_match(&step.delta, &json!({ "step": "hello", "server": { "kind": "read" } }));
        }

        #[test]
        fn starts_again_from_hello_on_a_resume_whatever_step_was_kept() {
            let mut kept = continued(&step_of(&start(), &[hello()]));
            kept["resume"] = Json::Bool(true);
            assert_eq!(sent_by(&kept), vec![json!({ "hello": { "$numberInt": "1" } })]);
            assert_match(&continued(&step_of(&kept, &[hello()])), &json!({ "step": "replica-set" }));
        }

        #[test]
        fn reads_the_recorded_replica_set_its_name_term_election_settings_members_and_oplog() {
            let read = replica_set_of(&replica_set_replies(), &hello());
            assert_match(&read, &json!({ "setName": "testset", "primary": "localhost:27017", "protocolVersion": 1 }));
            assert!(read.term.unwrap() > 0.0);
            assert_match(&read.election, &json!({ "heartbeatMillis": 2000, "chainingAllowed": true }));
            assert!(read.election.timeout_millis.unwrap() > 0.0);
            assert_eq!(read.members.len(), 1);
            let PartRead::Read { value } = read.oplog else { panic!("the oplog failed") };
            assert!(value.count.unwrap() > 0.0);
        }

        #[test]
        fn gives_a_window_of_86_400_seconds_1d_0h_from_timestamp_1763366400_1_to_timestamp_1763452800_7() {
            let window = oplog_window_of(
                &json!([{ "storageStats": { "size": int(100), "maxSize": int(1000), "count": int(5) } }]),
                &json!([{ "ts": timestamp(1_763_366_400, 1) }]),
                &json!([{ "ts": timestamp(1_763_452_800, 7), "wall": date("2026-11-18T08:00:00Z") }]),
            );
            assert_eq!(window.window_seconds, Some(86_400.0));
            assert_eq!(span_text(window.window_seconds.unwrap_or(0.0)), "1d 0h");
            assert_eq!(window.first, Some(1_763_366_400_000.0));
            assert_eq!(window.last, crate::monitor::parts::ejson::parsed_date("2026-11-18T08:00:00Z"));
        }

        #[test]
        fn gives_the_members_their_state_and_lag_and_no_priority_when_repl_set_get_config_is_refused() {
            let mut replies = replica_set_replies();
            replies[1] = failed("not authorized", None);
            let read = replica_set_of(&replies, &hello());
            assert_match(&read.members[0], &json!({ "state": "PRIMARY", "lagSeconds": 0 }));
            assert_eq!(read.members[0].priority, None);
            assert_eq!(read.config_failure.map(|failure| failure.message).as_deref(), Some("not authorized"));
        }

        #[test]
        fn takes_the_members_hello_lists_when_repl_set_get_status_is_refused() {
            let named = json!({
                "setName": "rs0", "hosts": ["a:27017", "b:27017"], "arbiters": ["c:27017"], "primary": "a:27017",
                "me": "b:27017", "secondary": true,
            });
            assert_eq!(
                hello_members(&named).into_iter().map(|each| (each.name, each.state)).collect::<Vec<_>>(),
                vec![
                    ("a:27017".to_owned(), "PRIMARY".to_owned()),
                    ("b:27017".to_owned(), "SECONDARY".to_owned()),
                    ("c:27017".to_owned(), "ARBITER".to_owned()),
                ]
            );
            let mut replies = replica_set_replies();
            replies[0] = failed("not authorized on admin", Some(13));
            let read = replica_set_of(&replies, &named);
            assert_eq!(read.status_failure.map(|failure| failure.message).as_deref(), Some("not authorized on admin"));
            assert_eq!(read.members.len(), 3);
        }

        #[test]
        fn keeps_the_members_and_fails_the_oplog_alone_for_a_user_who_cannot_read_local() {
            let mut replies = replica_set_replies();
            let refused = failed("not authorized on local", Some(13));
            for each in &mut replies[2..] {
                *each = refused.clone();
            }
            let read = replica_set_of(&replies, &hello());
            assert_eq!(read.members.len(), 1);
            assert_eq!(
                to_json(&read.oplog),
                json!({ "kind": "failed", "failure": { "message": "not authorized on local", "code": 13 } })
            );
        }

        #[test]
        fn records_the_refusal_of_repl_set_get_status_on_a_standalone_server() {
            assert_match(&recorded("repl-set-get-status-standalone"), &json!({ "kind": "error", "code": 76 }));
        }
    }
}
