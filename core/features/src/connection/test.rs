//! Ported from `src/features/connection/test.ts`
//! Feature: connection.test — tries what the form says, without saving it, and tells the server version and, for a
//! MongoDB connection linked to a Redis one, whether Redis answers.

use super::connect::server_refusal;
use super::read_form::connection_from_form;
use super::server_info::server_info_of;
use super::text::test_text;
use super::types::{connection_by_id, form_from_json, json_fields, no_file_missing};
use datardo_shared::connection::{FormField, RedisProduct, ServerInfo, TriedLink, TryReply};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long the test gives the driver to find the server (connection.test).
pub const TEST_TIME_LIMIT_MS: u64 = 5000;

/// What the form shows after a test: success or failure, its text, and the field it marks.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TestResult {
    /// Whether it succeeded.
    pub ok: bool,
    /// Its text.
    pub text: String,
    /// The field it marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<FormField>,
    /// The code of a refusal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

fn result(ok: bool, text: String) -> TestResult {
    TestResult { ok, text, field: None, code: None }
}

/// Feature: connection.test — `args` is `{ form, connection }`, the form and the saved connection it edits (null for
/// a new one). What the form says is checked first, as `connection.read-form` does; the main process then checks the
/// files, opens a client with the saved secrets where a field is empty, reads what the server is, and closes it.
///
/// # Errors
///
/// The arguments have no form.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_fields(Some(args));
    let form_json = fields.get("form").cloned().unwrap_or(Json::Null);
    let Some(form) = form_from_json(&form_json) else {
        return Err(Failure::new("connection.test needs the fields of the form."));
    };
    let id = fields.get("connection").and_then(Json::as_str).map(ConnectionId::from);
    let saved = id.as_ref().and_then(|id| connection_by_id(context, id));
    if let Err(refusal) = connection_from_form(&form, saved, &no_file_missing()) {
        return Ok(ReadStart::Outcome(refuse(&refusal.code, refusal.message)));
    }
    Ok(ReadStart::Request(ReadRequest::App {
        action: "engine.try".to_owned(),
        args: json!({ "form": form_json, "connection": id }),
    }))
}

fn success_text(info: &ServerInfo, host: &str, through: Option<&str>) -> String {
    let via = test_text::through(through);
    match info {
        ServerInfo::Mongodb(mongo) => test_text::mongo_connected(host, &via, &mongo.version),
        ServerInfo::Redis(redis) => {
            let product = match redis.product {
                RedisProduct::Redis => "Redis",
                RedisProduct::Valkey => "Valkey",
            };
            test_text::redis_connected(host, &via, &format!("{product} {}", redis.version))
        }
    }
}

/// The code of connection.test for what connection.connect refuses once the server has answered.
fn test_code(code: &str) -> &str {
    match code {
        "connection.connect/redis-cluster" => "connection.test/redis-cluster",
        "connection.connect/redis-sentinel" => "connection.test/redis-sentinel",
        "connection.connect/unsupported" => "connection.test/unsupported",
        other => other,
    }
}

fn answered(host: &str, through: Option<&str>, replies: &[Json], linked: Option<&TriedLink>) -> TestResult {
    let replies: Vec<Reply> = replies.iter().cloned().map(Reply::App).collect();
    let info = server_info_of(&replies, &json!({ "hosts": host }));
    if let Some(refusal) = server_refusal(&info) {
        return TestResult {
            ok: false,
            text: refusal.message,
            field: None,
            code: Some(test_code(refusal.code).to_owned()),
        };
    }
    let text = success_text(&info, host, through);
    match linked {
        None => result(true, text),
        Some(TriedLink { host, reason: None }) => result(true, format!("{text} {}", test_text::redis_answers(host))),
        Some(TriedLink { reason: Some(reason), .. }) => TestResult {
            ok: false,
            text: format!("{text} {}", test_text::redis_failed(reason)),
            field: Some(FormField::LinkedConnection),
            code: None,
        },
    }
}

/// Feature: connection.test — the text the form shows, from what the main process answered.
///
/// # Errors
///
/// The answer is not one the main process gives.
pub fn test_result(replies: &[Reply]) -> Decided<TestResult> {
    let Some(reply) = replies.first() else {
        return Ok(result(false, test_text::failed("no answer")));
    };
    let reply: TryReply = serde_json::from_value(reply.to_json())?;
    Ok(match reply {
        TryReply::Refused { code, message, field } => {
            TestResult { ok: false, text: message, field: Some(field), code: Some(code) }
        }
        TryReply::Failed { reason } => result(false, test_text::failed(&reason)),
        TryReply::Answered { host, through, replies, linked, .. } => {
            answered(&host, through.as_deref(), &replies, linked.as_ref())
        }
    })
}

/// Feature: connection.test — [`test_result`] as the JSON the runner gives back.
///
/// # Errors
///
/// The answer is not one the main process gives.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    test_result(replies).map(|result| to_json(&result))
}

/// Feature: connection.test.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.test", request, parse, after: None };

#[cfg(test)]
mod connection_test {
    use super::*;
    use crate::connection::testing::{
        app_context, assert_match, decided_value, form_json, form_of, is_numbered, merged, mongo_connection,
        mongo_reply, redis_reply, started, state_of,
    };
    use serde_json::json;

    const HELLO: &str = include_str!("../../../../test/fixtures/replies/mongodb-8.2-standalone-hello.json");
    const BUILD_INFO: &str = include_str!("../../../../test/fixtures/replies/mongodb-8.2-buildInfo.json");
    const INFO_SERVER: &[u8] = include_bytes!("../../../../test/fixtures/replies/redis-7.4-info-server.txt");
    const CLUSTER_INFO_SERVER: &[u8] =
        include_bytes!("../../../../test/fixtures/replies/redis-7.4-cluster-info-server.txt");

    fn answered(reply: &Json) -> Json {
        merged(
            json!({
                "kind": "answered",
                "engine": "mongodb",
                "host": "db1:27017",
                "replies": [mongo_reply(HELLO), mongo_reply(BUILD_INFO)],
            }),
            reply,
        )
    }

    fn parsed(reply: Json) -> TestResult {
        decided_value(test_result(&[Reply::App(reply)]))
    }

    #[test]
    fn reads_the_form_first_then_asks_the_main_process_to_try_it() {
        let form = form_of("mongodb", &json!({ "name": "Local", "connectionString": "mongodb://db1:27017" }));
        let read = started(request(
            &app_context("connection.test", state_of(&[])),
            &json!({ "form": form_json(&form), "connection": null }),
        ));
        assert_match(&read, &json!({ "kind": "app", "action": "engine.try", "args": { "connection": null } }));
    }

    #[test]
    fn a_form_that_cannot_be_read_is_refused_before_anything_is_tried() {
        let form = form_of("mongodb", &json!({ "name": "Local", "connectionString": "http://db1" }));
        let context = app_context("connection.test", state_of(&[mongo_connection(&json!({}))]));
        let read = started(request(&context, &json!({ "form": form_json(&form), "connection": null })));
        assert_match(&read, &json!({ "kind": "refuse" }));
    }

    #[test]
    fn mongodb_success_names_the_host_and_the_version() {
        let result = parsed(answered(&json!({})));
        assert!(result.ok);
        assert!(is_numbered(&result.text, "Connected to db1:27017: MongoDB 8.2.", "."), "{}", result.text);
    }

    #[test]
    fn mongodb_through_the_ssh_tunnel() {
        let result = parsed(answered(&json!({ "through": "ada@bastion" })));
        assert!(
            is_numbered(&result.text, "Connected to db1:27017 through ada@bastion: MongoDB 8.2.", "."),
            "{}",
            result.text
        );
    }

    #[test]
    fn redis_success_names_the_host_the_port_and_the_version() {
        let result = parsed(json!({
            "kind": "answered",
            "engine": "redis",
            "host": "cache:6379",
            "replies": [redis_reply(INFO_SERVER)],
        }));
        assert!(result.ok);
        assert!(is_numbered(&result.text, "Connected to cache:6379: Redis 7.4.", "."), "{}", result.text);
    }

    #[test]
    fn with_redis_oplog_on_the_linked_redis_answers_or_fails_marking_the_redis_connection() {
        let result = parsed(answered(&json!({ "linked": { "host": "cache:6379" } })));
        assert!(result.text.ends_with(" Redis cache:6379 answers."), "{}", result.text);
        let failed = parsed(answered(&json!({ "linked": { "host": "cache:6379", "reason": "ECONNREFUSED" } })));
        assert_match(&failed, &json!({ "ok": false, "field": "linked-connection" }));
        let (version, rest) = failed.text.split_once("MongoDB 8.2.").unwrap_or(("", ""));
        assert!(!version.is_empty());
        assert!(is_numbered(
            &format!("MongoDB 8.2.{rest}"),
            "MongoDB 8.2.",
            ". Could not connect to Redis: ECONNREFUSED"
        ));
    }

    #[test]
    fn a_failure_reads_could_not_connect_reason() {
        let reason = "WRONGPASS invalid username-password pair or user is disabled.";
        assert_eq!(
            parsed(json!({ "kind": "failed", "reason": reason })),
            TestResult { ok: false, text: format!("Could not connect: {reason}"), field: None, code: None }
        );
    }

    #[test]
    fn a_redis_cluster_and_a_redis_too_old_fail_with_their_refusal() {
        let cluster = parsed(json!({
            "kind": "answered",
            "engine": "redis",
            "host": "c:6379",
            "replies": [redis_reply(CLUSTER_INFO_SERVER)],
        }));
        assert_match(
            &cluster,
            &json!({ "ok": false, "text": "Redis Cluster is not supported yet.", "code": "connection.test/redis-cluster" }),
        );
        let old = parsed(json!({
            "kind": "answered",
            "engine": "redis",
            "host": "c:6379",
            "replies": ["# Server\r\nredis_version:5.0.14\r\n"],
        }));
        assert_eq!(old.text, "Redis 5.0.14 is too old: Datardo needs Redis 6.2 or later.");
        assert_eq!(old.code.as_deref(), Some("connection.test/unsupported"));
    }

    #[test]
    fn a_refusal_of_the_main_process_marks_its_field() {
        let refused = json!({
            "kind": "refused",
            "code": "connection.read-form/file-missing",
            "message": "The CA file does not exist: ca.pem",
            "field": "ca-file",
        });
        assert_match(
            &parsed(refused),
            &json!({ "ok": false, "field": "ca-file", "code": "connection.read-form/file-missing" }),
        );
    }
}
