//! Ported from `src/features/mcp/tool/watch.ts`
//! `watch_changes` (`mcp.debugging-tools`): a change stream on a collection, a database or the deployment, read
//! through the engine method `watch` and closed before the answer, with the resume token to continue from.

use super::changes::{CHANGE_EVENTS, EXPANDED_EVENTS, WatchHow, event_text, time_of, watch_problem};
use super::deployment::{DeploymentKind, deployment_of};
use super::mongo::{MongoPlace, list_of, mongo_call, record_of, text_in};
use super::program::{ToolResult, ToolSession, problem, reply_at};
use super::query::{mongosh_object, refuse_server_script};
use crate::mcp::arguments::{
    ResumeToken, bool_arg, database_and_collection, int_arg, list_arg, resume_token, string_arg, time_arg,
    tool_connection,
};
use crate::mcp::output_limits::{ITEMS_ROOM, MAX_TIME_MS, counted, fitted_items};
use crate::mcp::types::{is_failed, is_timed_out};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest};
use datardo_shared::js::math_round;
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The reply of the engine method `watch` `[pipeline, options]` on a collection, a database, or with
/// `allChangesForCluster: true` the whole deployment: it opens the change stream with the options (the driver's
/// `ChangeStreamOptions`), takes events until `limit` arrived, one is `invalidate`, or `timeLimitMs` passed, closes the
/// stream, and replies with the events and the stream's resume token. A failure is a `FailedReply` with the server's
/// code.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchReply {
    /// The events, in order.
    pub events: Vec<Json>,
    /// The stream's resume token, `null` when it has none.
    pub resume_token: Json,
}

/// `shop.orders`, `the database shop`, or `every database of Local`.
#[must_use]
pub fn scope_text(name: &str, database: Option<&str>, collection: Option<&str>) -> String {
    if let Some(collection) = collection {
        return format!("{}.{collection}", database.unwrap_or_default());
    }
    match database {
        None => format!("every database of {name}"),
        Some(database) => format!("the database {database}"),
    }
}

/// What `watch_changes` was asked.
#[derive(Clone, PartialEq, Debug)]
pub struct WatchArgs {
    /// The database watched; none for the whole deployment.
    pub database: Option<String>,
    /// The collection watched.
    pub collection: Option<String>,
    /// How long to wait, in seconds.
    pub wait_seconds: f64,
    /// How many events at most.
    pub max_events: f64,
    /// The token to resume after.
    pub resume_after: Option<ResumeToken>,
    /// The time to start from, in milliseconds.
    pub since: Option<f64>,
    /// The operations watched; all when empty.
    pub operation_types: Vec<String>,
    /// A `$match` on the events, never empty.
    pub filter: Option<JsonObject>,
    /// Whether the documents after (and before) a change are asked for.
    pub full: bool,
}

fn watch_args(session: &ToolSession<'_>) -> ToolResult<WatchArgs> {
    let (args, now) = (session.args, session.context.now);
    let resume_after = resume_token(args.get("resumeAfter"))?;
    let since = string_arg(args, "since")?;
    if resume_after.is_some() && since.is_some() {
        return Err(problem("Use resumeAfter or since, not both."));
    }
    let filter = mongosh_object(args, "filter", now)?;
    if let Some(filter) = &filter {
        refuse_server_script(filter)?;
    }
    let scope = database_and_collection(args)?;
    let wait_seconds = int_arg(args, "waitSeconds", [10.0, 0.0, 25.0])?;
    let max_events = int_arg(args, "maxEvents", [50.0, 1.0, 200.0])?;
    let since = match since {
        Some(since) => Some(time_arg(&since, "since", now)?),
        None => None,
    };
    Ok(WatchArgs {
        database: scope.database,
        collection: scope.collection,
        wait_seconds,
        max_events,
        resume_after,
        since,
        operation_types: list_arg(args, "operationTypes", &CHANGE_EVENTS)?,
        filter: filter.filter(|filter| !filter.is_empty()),
        full: bool_arg(args, "fullDocument", true)?,
    })
}

/// A count of the arguments as the request carries it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(value: f64) -> u64 {
    value.max(0.0) as u64
}

/// The request of the change stream: its `$match` and its options.
#[must_use]
pub fn watch_request(place: &MongoPlace, asked: &WatchArgs, major: f64) -> ConnectionRequest {
    let mut matched: Vec<Json> = vec![];
    if !asked.operation_types.is_empty() {
        matched.push(json!({ "operationType": { "$in": asked.operation_types } }));
    }
    if let Some(filter) = &asked.filter {
        matched.push(Json::Object(filter.clone()));
    }
    let pipeline: Vec<Json> = match matched.as_slice() {
        [] => vec![],
        [only] => vec![json!({ "$match": only })],
        _ => vec![json!({ "$match": { "$and": matched } })],
    };
    let mut options = JsonObject::new();
    if asked.full {
        options.insert("fullDocument".to_owned(), json!("updateLookup"));
    }
    if asked.full && major >= 6.0 {
        options.insert("fullDocumentBeforeChange".to_owned(), json!("whenAvailable"));
    }
    if asked.operation_types.iter().any(|each| EXPANDED_EVENTS.contains(&each.as_str())) {
        options.insert("showExpandedEvents".to_owned(), json!(true));
    }
    if let Some(token) = &asked.resume_after {
        options.insert("resumeAfter".to_owned(), token.json());
    }
    if let Some(since) = asked.since {
        options.insert(
            "startAtOperationTime".to_owned(),
            json!({ "$timestamp": { "t": js_number((since / 1000.0).floor()), "i": 0 } }),
        );
    }
    if asked.database.is_none() {
        options.insert("allChangesForCluster".to_owned(), json!(true));
    }
    let mut call =
        mongo_call(place, "watch", vec![Json::Array(pipeline), Json::Object(options)], Some(whole(asked.max_events)));
    if let EngineRequest::Mongodb(request) = &mut call.request {
        request.time_limit_ms = Some(whole(asked.wait_seconds * 1000.0));
    }
    call
}

/// How long the MCP server waits for the reply of a `watch` request: its `waitSeconds` and [`MAX_TIME_MS`] more,
/// because opening a change stream from an old `since` reads the oplog from there for as long as it takes, while an
/// open stream ends the request after `waitSeconds`. Given up, the request's reply is a `TimedOutReply`, which
/// `watch_changes` says as [`not_opened_sentence`]. `None` for any other request, which is waited for as usual.
#[must_use]
pub fn watch_wait_ms(request: &MongoRequest) -> Option<u64> {
    (request.method == "watch").then(|| request.time_limit_ms.unwrap_or(0) + MAX_TIME_MS)
}

/// `Prod did not open the change stream within 40 seconds.`; with `since`, it says why and what to do.
#[must_use]
pub fn not_opened_sentence(name: &str, asked: &WatchArgs) -> String {
    #[allow(clippy::cast_precision_loss)]
    let seconds = math_round((asked.wait_seconds * 1000.0 + MAX_TIME_MS as f64) / 1000.0);
    let why = if asked.since.is_some() {
        ": there may be too much of the oplog to read from `since`, give a later time"
    } else {
        ""
    };
    format!("{name} did not open the change stream within {} seconds{why}.", js_number_text(seconds))
}

fn collection_notes(session: &mut ToolSession<'_>, place: &MongoPlace, asked: &WatchArgs) -> ToolResult<Vec<String>> {
    let Some(collection) = &asked.collection else {
        return Ok(vec![]);
    };
    let database = MongoPlace::database(&place.connection, &place.database);
    let replies = session.send(vec![mongo_call(
        &database,
        "listCollections",
        vec![json!({ "name": collection }), json!({})],
        None,
    )])?;
    let reply = reply_at(&replies, 0);
    if is_failed(reply) {
        return Ok(vec![]);
    }
    let Some(entry) = list_of(Some(reply)).first() else {
        return Ok(vec![format!(
            "{}.{collection} doesn't exist (yet): the stream sees it once created.",
            place.database
        )]);
    };
    let options = record_of(record_of(Some(entry)).get("options"));
    let images = record_of(options.get("changeStreamPreAndPostImages"));
    Ok(if asked.full && images.get("enabled") != Some(&Json::Bool(true)) {
        vec![
            "The collection does not record pre-images (changeStreamPreAndPostImages), so updates and deletes have no before-image."
                .to_owned(),
        ]
    } else {
        vec![]
    })
}

/// Why the stream stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stopped {
    Max,
    Wait,
    Invalidate,
}

#[allow(clippy::cast_precision_loss)]
fn why_stopped(stop: Stopped, cut: usize, asked: &WatchArgs) -> String {
    if stop == Stopped::Invalidate {
        return "the stream was invalidated (the collection or database was dropped or renamed): start a new watch without resumeAfter".to_owned();
    }
    if cut > 0 {
        return format!(
            "{} didn't fit in the output: call again with resumeAfter to get them",
            counted(cut as f64, "more event", None)
        );
    }
    if stop == Stopped::Max {
        format!(
            "stopped at maxEvents ({}): more changes may be waiting, call again with resumeAfter",
            js_number_text(asked.max_events)
        )
    } else {
        format!("waited {} s", js_number_text(asked.wait_seconds))
    }
}

/// `watch_changes`.
///
/// # Errors
/// `Stop::Problem` for a wrong argument, a standalone server or a refusal of the server; `Stop::Waiting` while
/// reading; a failure when an event's time cannot be written.
#[allow(clippy::cast_precision_loss)]
pub fn watch_changes(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let asked = watch_args(session)?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let name = connection.saved.name.clone();
    let deployment = deployment_of(session, &connection)?;
    if deployment.kind == DeploymentKind::Standalone {
        let refusal = json!({ "kind": "error", "message": "", "code": 40573 });
        return Err(problem(watch_problem(&refusal, &name, WatchHow::default())));
    }
    let expanded: Vec<&str> =
        asked.operation_types.iter().map(String::as_str).filter(|each| EXPANDED_EVENTS.contains(each)).collect();
    if !expanded.is_empty() && deployment.major > 0.0 && deployment.major < 6.0 {
        return Err(problem(format!("{} events need MongoDB 6.0 or later.", expanded.join(", "))));
    }
    let place = MongoPlace {
        connection: connection.saved.id.clone(),
        database: asked.database.clone().unwrap_or_else(|| "admin".to_owned()),
        collection: asked.collection.clone(),
    };
    let notes = collection_notes(session, &place, &asked)?;
    let replies = session.send(vec![watch_request(&place, &asked, deployment.major)])?;
    let reply = reply_at(&replies, 0);
    if is_timed_out(reply) {
        return Err(problem(not_opened_sentence(&name, &asked)));
    }
    if is_failed(reply) {
        let how = WatchHow { resumed: asked.resume_after.is_some(), since: asked.since.is_some() };
        return Err(problem(watch_problem(reply, &name, how)));
    }
    let reply_record = record_of(Some(reply));
    let events: Vec<JsonObject> =
        list_of(reply_record.get("events")).iter().map(|each| record_of(Some(each))).collect();
    let stop = match events.last() {
        Some(last) if last.get("operationType").and_then(Json::as_str) == Some("invalidate") => Stopped::Invalidate,
        _ if events.len() as f64 >= asked.max_events => Stopped::Max,
        _ => Stopped::Wait,
    };
    let texts = events.iter().map(event_text).collect::<Result<Vec<_>, _>>()?;
    let fitted = fitted_items(&texts, ITEMS_ROOM);
    let token = if fitted.left > 0 {
        fitted.shown.len().checked_sub(1).and_then(|last| events.get(last)).and_then(|event| event.get("_id"))
    } else {
        reply_record.get("resumeToken")
    };
    let data = text_in(record_of(token).get("_data")).map(str::to_owned);
    let from = match (asked.since, &asked.resume_after) {
        (Some(since), _) => {
            let date = json!({ "$date": { "$numberLong": js_number_text(since) } });
            format!(" since {}", time_of(Some(&date), None)?)
        }
        (None, Some(_)) => " after the resume token".to_owned(),
        (None, None) => String::new(),
    };
    let head = format!(
        "Changes of {}{from}: {}, {}.",
        scope_text(&name, asked.database.as_deref(), asked.collection.as_deref()),
        counted(fitted.shown.len() as f64, "event", None),
        why_stopped(stop, fitted.left, &asked)
    );
    let mut lines = vec![head];
    lines.extend(notes);
    if !fitted.shown.is_empty() {
        lines.push(String::new());
        lines.push(fitted.shown.join("\n\n"));
    }
    if let (false, Some(data)) = (stop == Stopped::Invalidate, data) {
        lines.push(String::new());
        lines.push(format!("Resume token: {data}"));
        lines.push("(pass it as resumeAfter to get the changes after these)".to_owned());
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_debugging_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, date, drive, failed, failure_of, hello, mcp_state, name_of,
            timestamp, tool_step,
        };
        use datardo_shared::engine_request::MongoRequest;

        /// 1 January 2026, 00:00 UTC.
        const AT: i64 = 1_767_225_600_000;

        fn deployment(kind: &str, version: &str, request: &MongoRequest) -> Option<Json> {
            match name_of(request).as_str() {
                "runCommand:hello" => Some(hello(kind)),
                "runCommand:buildInfo" => Some(json!({ "version": version, "ok": 1 })),
                _ => None,
            }
        }

        fn with_deployment<'a>(
            kind: &'a str,
            rest: impl Fn(&MongoRequest) -> Option<Json> + 'a,
            version: &'a str,
        ) -> Replies<'a> {
            Replies::mongo(move |request| {
                deployment(kind, version, request)
                    .or_else(|| rest(request))
                    .or_else(|| Some(failed(&format!("unexpected {}", name_of(request)), None)))
            })
        }

        fn event(n: i64) -> Json {
            json!({
                "_id": { "_data": format!("82{n}") },
                "operationType": "insert",
                "clusterTime": timestamp(1_767_225_600 + n, 1),
                "wallTime": date(AT + n * 1000),
                "ns": { "db": "shop", "coll": "orders" },
                "documentKey": { "_id": n },
                "fullDocument": { "_id": n, "total": n },
            })
        }

        fn shop_orders(more: Json) -> Json {
            let mut args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            if let (Some(args), Json::Object(more)) = (args.as_object_mut(), more) {
                args.extend(more);
            }
            args
        }

        fn listed(request: &MongoRequest) -> Option<Json> {
            (request.method == "listCollections")
                .then(|| json!([{ "name": "orders", "type": "collection", "options": {} }]))
        }

        fn watch_of(reply: Json) -> impl Fn(&MongoRequest) -> Option<Json> {
            move |request| listed(request).or_else(|| (request.method == "watch").then(|| reply.clone()))
        }

        fn run(args: Json, replies: &Replies<'_>) -> Driven {
            drive(tool_step, "watch_changes", args, replies, mcp_state(StateOptions::default()))
        }

        fn sent_watch(driven: &Driven) -> MongoRequest {
            driven
                .sent
                .iter()
                .find_map(|each| match &each.request {
                    EngineRequest::Mongodb(request) if request.method == "watch" => Some(request.clone()),
                    _ => None,
                })
                .unwrap()
        }

        #[test]
        fn watches_the_changes_says_how_long_it_waited_and_ends_with_the_resume_token() {
            let reply = json!({ "events": [event(1), event(2), event(3)], "resumeToken": { "_data": "82ff" } });
            let driven =
                run(shop_orders(json!({ "waitSeconds": 4 })), &with_deployment("primary", watch_of(reply), "8.0.4"));
            let text = answer_of(&driven);
            assert_eq!(text.split('\n').next().unwrap(), "Changes of shop.orders: 3 events, waited 4 s.");
            assert!(text.contains("Resume token: 82ff\n(pass it as resumeAfter to get the changes after these)"));
            let watch = sent_watch(&driven);
            assert_eq!(watch.time_limit_ms, Some(4000));
            let options = watch.arguments.get(1).unwrap();
            assert_eq!(options.get("fullDocument"), Some(&json!("updateLookup")));
            assert_eq!(options.get("fullDocumentBeforeChange"), Some(&json!("whenAvailable")));
        }

        #[test]
        fn stops_at_max_events_and_continues_after_the_resume_token() {
            let reply = json!({ "events": [event(1), event(2)], "resumeToken": { "_data": "82bb" } });
            let driven = run(
                shop_orders(json!({ "maxEvents": 2, "resumeAfter": "82aa" })),
                &with_deployment("primary", watch_of(reply), "8.0.4"),
            );
            let text = answer_of(&driven);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Changes of shop.orders after the resume token: 2 events, stopped at maxEvents (2): more changes may be waiting, call again with resumeAfter."
            );
            let watch = sent_watch(&driven);
            assert_eq!(watch.arguments.get(1).unwrap().get("resumeAfter"), Some(&json!({ "_data": "82aa" })));
        }

        #[test]
        fn says_an_invalidated_stream() {
            let reply = json!({
                "events": [event(1), { "_id": { "_data": "83" }, "operationType": "invalidate" }],
                "resumeToken": null,
            });
            let text = answer_of(&run(shop_orders(json!({})), &with_deployment("primary", watch_of(reply), "8.0.4")));
            assert!(text.contains("the stream was invalidated"));
            assert!(!text.contains("Resume token"));
        }

        #[test]
        fn refuses_a_standalone_server_both_starting_points_and_expanded_events_before_6_0() {
            assert!(
                failure_of(&run(shop_orders(json!({})), &with_deployment("standalone", |_| None, "8.0.4")))
                    .starts_with(
                        "Change streams need a replica set or a sharded cluster: Local is a standalone server."
                    )
            );
            assert_eq!(
                failure_of(&run(shop_orders(json!({ "resumeAfter": "82aa", "since": "5m" })), &Replies::default())),
                "Use resumeAfter or since, not both."
            );
            assert_eq!(
                failure_of(&run(
                    shop_orders(json!({ "operationTypes": ["createIndexes"] })),
                    &with_deployment("primary", |_| None, "5.0.9"),
                )),
                "createIndexes events need MongoDB 6.0 or later."
            );
        }

        #[test]
        fn gives_up_a_change_stream_that_does_not_open_within_its_wait_and_30_seconds_more() {
            let late = json!({ "kind": "timed-out" });
            let state = || {
                let connections = Some(vec![crate::mcp::testing::prod()]);
                mcp_state(StateOptions { connections, ..StateOptions::default() })
            };
            let prod = |more: Json| {
                let mut args = shop_orders(more);
                args["connection"] = json!("Prod");
                args
            };
            let replies = with_deployment("primary", watch_of(late), "8.0.4");
            let driven = drive(tool_step, "watch_changes", prod(json!({})), &replies, state());
            assert_eq!(failure_of(&driven), "Prod did not open the change stream within 40 seconds.");
            assert_eq!(watch_wait_ms(&sent_watch(&driven)), Some(40_000));
            let driven =
                drive(tool_step, "watch_changes", prod(json!({ "waitSeconds": 25, "since": "1d" })), &replies, state());
            assert_eq!(
                failure_of(&driven),
                "Prod did not open the change stream within 55 seconds: there may be too much of the oplog to read from `since`, give a later time."
            );
            assert_eq!(watch_wait_ms(&sent_watch(&driven)), Some(55_000));
            let listing = driven.sent.iter().find_map(|each| match &each.request {
                EngineRequest::Mongodb(request) if request.method == "listCollections" => Some(request.clone()),
                _ => None,
            });
            assert_eq!(listing.as_ref().and_then(watch_wait_ms), None);
        }

        #[test]
        fn gives_the_servers_refusals_as_their_sentences() {
            let refusing = |reply: Json, args: Json| {
                failure_of(&run(shop_orders(args), &with_deployment("primary", watch_of(reply), "8.0.4")))
            };
            assert!(
                refusing(
                    failed("Resume of change stream was not possible", Some(286)),
                    json!({ "resumeAfter": "82aa" })
                )
                .starts_with("The resume token is older than the oplog: ")
            );
            assert!(
                refusing(failed("Invalid resume token", Some(9)), json!({ "resumeAfter": "82aa" }))
                    .starts_with("Invalid resume token: ")
            );
            assert!(
                refusing(failed("not authorized on shop", Some(13)), json!({}))
                    .starts_with("Not authorized to open a change stream on Local: ")
            );
        }
    }
}
