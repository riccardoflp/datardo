//! Ported from `src/features/mcp/performance-tools.ts`
//! Feature: mcp.performance-tools
//!
//! Find what makes a database slow: how a query runs (`explain_query`), the slow operations by query shape
//! (`slow_queries`), what the server runs now (`current_operations`), the indexes to create or drop (`index_advice`),
//! and the size of a collection and of its indexes (`collection_stats`). They only read: the profiler is read with
//! `profile: -1`, which never changes its level; no operation is killed; the `createIndex` commands are only text.

use super::arguments::{
    MAX_SAFE_INTEGER, bool_arg, collection_args, int_arg, one_of_arg, refuse_system_collection, required_arg,
    string_arg, tool_connection,
};
use super::output_limits::{MAX_TIME_MS, counted};
use super::read_data::{definition_text, mcp_settings};
use super::tool::advice::{AdvisorReply, advice_text};
use super::tool::deployment::not_authorized;
use super::tool::explain::{explain_text, locale_text, suggest_index, summarize_explain};
use super::tool::mongo::{MongoPlace, list_of, mongo_call, record_of, text_in};
use super::tool::operations::{StatsRead, micros_of, operation_text, stats_text};
use super::tool::program::{ToolResult, ToolSession, problem, reply_at, reply_or_problem};
use super::tool::query::{pipeline_arg, query_args};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, boolean_prop, collection_prop, connection_prop, database_prop, end_of, filter_prop,
    group_of, integer_prop, names_prop, pipeline_prop, projection_prop, sort_prop, step_in, string_prop,
};
use super::tool::slow_ops::{group_ops, group_text, in_namespace};
use super::tool::slow_read::{SlowAsked, SlowSource, SlowUsed, read_slow_ops, refused_sentence};
use super::types::{PropertySchema, PropertyType, ToolCall, ToolEnd, ToolGroup, ToolStep, failed_reply, is_failed};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::{js_number_text, json_to_number};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;
use std::cmp::Ordering;

/// The app action the main process answers with the advice of the Index advisor (`advisor.analyze`).
pub const ADVISOR_ACTION: &str = "advisor.analyze";

/// The filter and the sort an index could serve in a pipeline: its first `$match`, and the `$sort` right after.
fn indexable_of(pipeline: &[Json]) -> (JsonObject, Option<JsonObject>) {
    let first = pipeline.first().map(|each| record_of(Some(each)));
    let second = pipeline.get(1).map(|each| record_of(Some(each)));
    let found = first.as_ref().and_then(|first| first.get("$match"));
    let sort = match found {
        None => first.as_ref(),
        Some(_) => second.as_ref(),
    }
    .and_then(|stage| stage.get("$sort"));
    (record_of(found), sort.map(|sort| record_of(Some(sort))))
}

#[allow(clippy::cast_precision_loss)]
fn explain_query(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let args = session.args;
    let is_pipeline = string_arg(args, "pipeline")?.is_some();
    let limit = int_arg(args, "limit", [0.0, 0.0, MAX_SAFE_INTEGER])?;
    let mut find_parts = false;
    for key in ["filter", "sort", "projection"] {
        if string_arg(args, key)?.is_some() {
            find_parts = true;
            break;
        }
    }
    if is_pipeline && (find_parts || limit > 0.0) {
        return Err(problem(
            "Give either a pipeline or filter/sort/projection/limit, not both: put a $match, $sort, $project or $limit stage in the pipeline instead.",
        ));
    }
    let pipeline = if is_pipeline { Some(pipeline_arg(session)?) } else { None };
    let query = if is_pipeline { None } else { Some(query_args(session)?) };
    let target = collection_args(session)?;
    let (database, collection) = (&target.database, &target.collection);
    let inner = match (&pipeline, &query) {
        (Some(pipeline), _) => json!({
            "aggregate": collection,
            "pipeline": pipeline.pipeline,
            "cursor": {},
            "allowDiskUse": true,
            "maxTimeMS": MAX_TIME_MS,
        }),
        (None, query) => {
            let mut find = JsonObject::new();
            find.insert("find".to_owned(), Json::String(collection.clone()));
            find.insert(
                "filter".to_owned(),
                Json::Object(query.as_ref().map(|query| query.filter.clone()).unwrap_or_default()),
            );
            if let Some(sort) = query.as_ref().and_then(|query| query.sort.clone()) {
                find.insert("sort".to_owned(), Json::Object(sort));
            }
            if let Some(projection) = query.as_ref().and_then(|query| query.projection.clone()) {
                find.insert("projection".to_owned(), Json::Object(projection));
            }
            if limit > 0.0 {
                find.insert("limit".to_owned(), js_number(limit));
            }
            find.insert("maxTimeMS".to_owned(), Json::from(MAX_TIME_MS));
            Json::Object(find)
        }
    };
    let place = MongoPlace::database(&target.connection.saved.id, database);
    let replies = session.send(vec![mongo_call(
        &place,
        "runCommand",
        vec![json!({ "explain": inner, "verbosity": "executionStats" })],
        None,
    )])?;
    let summary = summarize_explain(reply_or_problem(reply_at(&replies, 0), "Explain failed: ")?);
    let (filter, sort) = match (&pipeline, &query) {
        (Some(pipeline), _) => indexable_of(&pipeline.pipeline),
        (None, query) => (
            query.as_ref().map(|query| query.filter.clone()).unwrap_or_default(),
            query.as_ref().and_then(|query| query.sort.clone()),
        ),
    };
    let suggestion =
        if summary.collscan || summary.in_memory_sort { suggest_index(&filter, sort.as_ref()) } else { None };
    let what = match (&pipeline, &query) {
        (Some(pipeline), _) => format!(
            "aggregate ({}: {})",
            counted(pipeline.names.len() as f64, "stage", None),
            pipeline.names.join(", ")
        ),
        (None, query) => {
            let (filter, sort) = query.as_ref().map_or(("", ""), |query| (&query.text.filter, &query.text.sort));
            format!(
                "find {}{}{}",
                if filter.is_empty() { "{}" } else { filter },
                if sort.is_empty() { String::new() } else { format!(" sort {sort}") },
                if limit > 0.0 { format!(" limit {}", js_number_text(limit)) } else { String::new() }
            )
        }
    };
    Ok(explain_text(
        &format!("{database}.{collection} {what}, explain(\"executionStats\"):"),
        collection,
        &summary,
        suggestion.as_ref(),
    ))
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn slow_queries(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let (args, context) = (session.args, session.context);
    let source = one_of_arg(args, "source", &["auto", "profiler", "log"])?.unwrap_or("auto");
    let namespace = string_arg(args, "namespace")?;
    let database = match string_arg(args, "database")? {
        Some(database) => Some(database),
        None => namespace.as_ref().map(|namespace| namespace.split('.').next().unwrap_or_default().to_owned()),
    };
    if source == "profiler" && database.is_none() {
        return Err(problem("database is required with source \"profiler\": each database has its own profiler."));
    }
    let since_minutes = int_arg(args, "sinceMinutes", [60.0, 0.0, 10_000_000.0])?;
    let limit = int_arg(args, "limit", [20.0, 1.0, 200.0])?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let since = if since_minutes == 0.0 { None } else { Some(context.now - since_minutes * 60_000.0) };
    let asked = SlowAsked {
        source: match source {
            "profiler" => SlowSource::Profiler,
            "log" => SlowSource::Log,
            _ => SlowSource::Auto,
        },
        database: database.clone(),
        since,
    };
    let read = read_slow_ops(session, &connection, &asked)?;
    let ops: Vec<_> = read.ops.iter().filter(|op| in_namespace(&op.ns, namespace.as_deref())).cloned().collect();
    let groups = group_ops(&ops);
    let from = match read.used {
        SlowUsed::Profiler => format!(
            "the profiler of {} (level {}{})",
            database.as_deref().unwrap_or("?"),
            read.level.map_or_else(|| "?".to_owned(), js_number_text),
            read.slowms.map_or_else(String::new, |slowms| format!(", slowms {}", js_number_text(slowms)))
        ),
        SlowUsed::Log => format!(
            "the server log (operations slower than {} ms{})",
            js_number_text(read.slowms.unwrap_or(100.0)),
            database.as_ref().map_or_else(String::new, |database| format!(", database {database}"))
        ),
    };
    let mut lines = vec![format!(
        "Slow operations {} from {from}{}: {} in {}{}.",
        if since_minutes == 0.0 {
            "recorded".to_owned()
        } else {
            format!("of the last {}", counted(since_minutes, "minute", None))
        },
        namespace.as_ref().map_or_else(String::new, |namespace| format!(" in {namespace}")),
        counted(ops.len() as f64, "operation", None),
        counted(groups.len() as f64, "query shape", None),
        if groups.is_empty() { "" } else { ", slowest in total first" }
    )];
    lines.extend(read.notes.iter().cloned());
    if !groups.is_empty() {
        lines.push(String::new());
        for (index, group) in groups.iter().take(limit as usize).enumerate() {
            lines.push(group_text(group, index + 1)?);
        }
    }
    if groups.len() as f64 > limit {
        lines.push(String::new());
        lines.push(format!(
            "… {}: raise limit or narrow with namespace.",
            counted(groups.len() as f64 - limit, "more query shape", None)
        ));
    }
    Ok(lines.join("\n"))
}

fn min_seconds_arg(value: Option<&Json>) -> ToolResult<f64> {
    match value {
        None | Some(Json::Null) => return Ok(0.0),
        Some(Json::String(text)) if text.is_empty() => return Ok(0.0),
        _ => {}
    }
    let seconds = json_to_number(value);
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(problem("minSeconds must be a number of seconds, 0 or more."));
    }
    Ok(seconds)
}

/// The operations `currentOp` lists, and whether they are the user's own only.
fn current_ops(session: &mut ToolSession<'_>, place: &MongoPlace, all: bool) -> ToolResult<(Vec<Json>, bool)> {
    let replies =
        session.send(vec![mongo_call(place, "runCommand", vec![json!({ "currentOp": 1, "$all": all })], None)])?;
    let reply = reply_at(&replies, 0);
    let Some(failure) = failed_reply(reply) else {
        return Ok((list_of(record_of(Some(reply)).get("inprog")).to_vec(), false));
    };
    if !not_authorized(reply) {
        return Err(problem(format!("currentOp failed: {}", failure.message)));
    }
    let own = session.send(vec![mongo_call(
        place,
        "runCommand",
        vec![json!({ "currentOp": 1, "$all": all, "$ownOps": true })],
        None,
    )])?;
    let own = reply_at(&own, 0);
    if is_failed(own) {
        return Err(problem(refused_sentence(reply, "list the operations (currentOp)", "clusterMonitor")));
    }
    Ok((list_of(record_of(Some(own)).get("inprog")).to_vec(), true))
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn current_operations(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let (args, context) = (session.args, session.context);
    let min_seconds = min_seconds_arg(args.get("minSeconds"))?;
    let namespace = string_arg(args, "namespace")?;
    let waiting = bool_arg(args, "waitingForLock", false)?;
    let include_idle = bool_arg(args, "includeIdle", false)?;
    let limit = int_arg(args, "limit", [50.0, 1.0, 500.0])?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let (inprog, own) = current_ops(session, &MongoPlace::database(&connection.saved.id, "admin"), include_idle)?;
    let all: Vec<JsonObject> = inprog
        .iter()
        .map(|op| record_of(Some(op)))
        .filter(|op| !record_of(op.get("command")).contains_key("currentOp"))
        .collect();
    let mut ops: Vec<&JsonObject> = all
        .iter()
        .filter(|op| micros_of(op) >= min_seconds * 1e6)
        .filter(|op| {
            let ns = text_in(op.get("ns")).unwrap_or_default();
            in_namespace(ns, namespace.as_deref())
                || in_namespace(ns.strip_suffix(".$cmd").unwrap_or(ns), namespace.as_deref())
        })
        .filter(|op| !waiting || op.get("waitingForLock") == Some(&Json::Bool(true)))
        .collect();
    let active = |op: &JsonObject| op.get("active") == Some(&Json::Bool(true));
    ops.sort_by(|one, other| {
        active(other)
            .cmp(&active(one))
            .then_with(|| (micros_of(other) - micros_of(one)).partial_cmp(&0.0).unwrap_or(Ordering::Equal))
    });
    let mut filters = vec![];
    if min_seconds > 0.0 {
        filters.push(format!("running {} s or more", js_number_text(min_seconds)));
    }
    if let Some(namespace) = &namespace {
        filters.push(format!("in {namespace}"));
    }
    if waiting {
        filters.push("waiting for a lock".to_owned());
    }
    let read_data = mcp_settings(&context.state.settings).read_data;
    let mut lines = vec![format!(
        "{}{} (of {} {}){}.",
        counted(ops.len() as f64, "operation", None),
        if filters.is_empty() { String::new() } else { format!(" {}", filters.join(", ")) },
        locale_text(all.len() as f64),
        if include_idle { "including idle ones" } else { "active" },
        if ops.len() as f64 > limit { format!(", the first {}", js_number_text(limit)) } else { String::new() }
    )];
    if own {
        lines.push(
            "Only the user's own operations: seeing all of them needs the clusterMonitor role (inprog).".to_owned(),
        );
    }
    if !ops.is_empty() {
        lines.push(String::new());
        for op in ops.iter().take(limit as usize) {
            lines.push(operation_text(op, read_data)?);
        }
    }
    Ok(lines.join("\n"))
}

fn index_advice(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let database = required_arg(session.args, "database")?;
    let only = string_arg(session.args, "collection")?;
    if let Some(only) = &only {
        refuse_system_collection(&database, only)?;
    }
    let connection = tool_connection(session, EngineName::Mongodb)?;
    if let Some(only) = &only {
        let place = MongoPlace::database(&connection.saved.id, &database);
        let replies = session.send(vec![mongo_call(
            &place,
            "listCollections",
            vec![json!({ "name": only }), json!({})],
            None,
        )])?;
        let entry = record_of(list_of(Some(reply_or_problem(reply_at(&replies, 0), "")?)).first());
        if entry.is_empty() {
            return Err(problem(format!(
                "{database}.{only} doesn't exist on {}: use list_collections.",
                connection.saved.name
            )));
        }
        if entry.get("type").and_then(Json::as_str) == Some("view") {
            let options = record_of(entry.get("options"));
            let source = text_in(options.get("viewOn")).unwrap_or("?");
            return Ok(format!(
                "{database}.{only} is a view: it has no indexes of its own (the indexes of {source} serve it)."
            ));
        }
    }
    let mut asked = JsonObject::new();
    asked.insert("connection".to_owned(), Json::String(connection.saved.id.as_str().to_owned()));
    asked.insert("database".to_owned(), Json::String(database.clone()));
    if let Some(only) = &only {
        asked.insert("collection".to_owned(), Json::String(only.clone()));
    }
    let reply = session.app(ADVISOR_ACTION, Json::Object(asked))?.unwrap_or(Json::Null);
    let advice = record_of(Some(reply_or_problem(&reply, "The advisor failed: ")?));
    let advice: AdvisorReply = serde_json::from_value(Json::Object(advice)).map_err(Failure::from)?;
    let scope = only.as_ref().map_or_else(|| database.clone(), |only| format!("{database}.{only}"));
    advice_text(&scope, &advice).map_err(Into::into)
}

fn collection_stats(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let target = collection_args(session)?;
    let name = format!("{}.{}", target.database, target.collection);
    let options = record_of(target.entry.get("options"));
    let read_data = mcp_settings(&session.context.state.settings).read_data;
    let kind = target.entry.get("type").and_then(Json::as_str);
    if kind == Some("view") {
        let source = text_in(options.get("viewOn")).unwrap_or("?");
        let pipeline = definition_text(
            options.get("pipeline").filter(|pipeline| !pipeline.is_null()).unwrap_or(&Json::Array(vec![])),
            read_data,
        );
        return Ok(format!(
            "{name} is a view on {source} with the pipeline {pipeline}: it stores no documents and has no indexes of its own; use collection_stats on {source}."
        ));
    }
    let place = MongoPlace::collection(&target.connection.saved.id, &target.database, &target.collection);
    let replies = session.send(vec![
        mongo_call(&place, "aggregate", vec![json!([{ "$collStats": { "storageStats": {} } }]), json!({})], None),
        mongo_call(&place, "listIndexes", vec![json!({})], None),
        mongo_call(&place, "aggregate", vec![json!([{ "$indexStats": {} }]), json!({})], None),
    ])?;
    let (storage, indexes, stats) = (reply_at(&replies, 0), reply_at(&replies, 1), reply_at(&replies, 2));
    if is_failed(storage) {
        return Err(problem(refused_sentence(
            storage,
            &format!("read the statistics of {name} ($collStats)"),
            "read (collStats action) or clusterMonitor",
        )));
    }
    let shards: Vec<JsonObject> = list_of(Some(storage))
        .iter()
        .map(|each| record_of(Some(each)))
        .filter(|each| each.contains_key("storageStats"))
        .map(|each| record_of(each.get("storageStats")))
        .collect();
    let listed: Vec<JsonObject> = list_of(Some(reply_or_problem(indexes, "listIndexes failed: ")?))
        .iter()
        .map(|each| record_of(Some(each)))
        .collect();
    let uses: Vec<Json> = if is_failed(stats) { vec![] } else { list_of(Some(stats)).to_vec() };
    let building: Vec<JsonObject> = uses
        .iter()
        .map(|each| record_of(Some(each)))
        .filter(|each| {
            each.get("building") == Some(&Json::Bool(true))
                && !listed.iter().any(|index| index.get("name") == each.get("name"))
        })
        .map(|each| record_of(each.get("spec")))
        .collect();
    let mut all = listed;
    all.extend(building);
    let text = stats_text(
        &name,
        kind == Some("timeseries"),
        &StatsRead { storage: shards, indexes: all, stats: uses },
        read_data,
    )?;
    let note = failed_reply(stats).map(|failure| {
        if not_authorized(stats) {
            "Index uses were not read: $indexStats needs the clusterMonitor role.".to_owned()
        } else {
            format!("Index uses were not read: {}", failure.message)
        }
    });
    Ok(match note {
        None => text,
        Some(note) => format!("{text}\n\n{note}"),
    })
}

fn collection_target() -> Vec<(&'static str, PropertySchema)> {
    vec![("connection", connection_prop()), ("database", database_prop()), ("collection", collection_prop())]
}

fn with(
    mut properties: Vec<(&'static str, PropertySchema)>,
    more: Vec<(&'static str, PropertySchema)>,
) -> Vec<(&'static str, PropertySchema)> {
    properties.extend(more);
    properties
}

/// A property of a type with its lowest value, its default when it has one, and its description.
fn bounded(kind: PropertyType, otherwise: Option<Json>, description: &str) -> PropertySchema {
    PropertySchema { kind, minimum: Some(json!(0)), default: otherwise, ..string_prop(description) }
}

fn declarations() -> Vec<ToolDeclaration> {
    let pipeline = pipeline_prop();
    let pipeline_description = format!(
        "{} Give either a pipeline or filter/sort/projection/limit.",
        pipeline.description.clone().unwrap_or_default()
    );
    vec![
        ToolDeclaration {
            name: "explain_query",
            title: "Explain a query".to_owned(),
            description: "How MongoDB runs a find (filter, sort, projection, limit) or an aggregation pipeline: explain(\"executionStats\") as text, with the plan (COLLSCAN or the index, in-memory sort, rejected plans), keys and documents examined against returned, time, the stages after the query layer, and the index to create by the ESR rule. executionStats runs the query to measure it (reads only; $out and $merge are refused).".to_owned(),
            properties: with(collection_target(), vec![
                ("filter", filter_prop()),
                ("sort", sort_prop()),
                ("projection", projection_prop()),
                ("limit", bounded(PropertyType::Integer, None, "Limit of the find; 0 or absent for none.")),
                ("pipeline", PropertySchema { description: Some(pipeline_description), ..pipeline }),
            ]),
            required: vec!["connection", "database", "collection"],
            // The plan quotes the bounds of the query, a failed explain the values it failed on, and documents
            // examined against returned is a count per filter: offered only with `datardo.mcp.readData`
            // (`mcp.read-data`).
            reads_data: true,
            run: explain_query,
        },
        ToolDeclaration {
            name: "slow_queries",
            title: "Slow queries".to_owned(),
            description: "The slow operations grouped by query shape (values replaced by ?), slowest in total first: count, total, average and maximum time, documents and keys examined against returned, plan, in-memory sort, an index that could help, last time, apps. Read from the profiler (system.profile) or the server log's Slow query lines; the profiler's level is never changed.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", string_prop("Database whose profiler is read; with the log, only its operations.")),
                (
                    "source",
                    names_prop(
                        &["auto", "profiler", "log"],
                        "auto: the profiler of database when it is on or has entries, otherwise the server log (its last 1,024 lines). profiler needs database.",
                    ),
                ),
                ("sinceMinutes", bounded(PropertyType::Integer, Some(json!(60)), "Operations of the last minutes; 0 for all.")),
                ("namespace", string_prop("Only this database (\"shop\") or collection (\"shop.orders\").")),
                ("limit", integer_prop(1.0, 200.0, 20.0, "Query shapes returned.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: slow_queries,
        },
        ToolDeclaration {
            name: "current_operations",
            title: "Current operations".to_owned(),
            description: "The operations running on the server now (currentOp), active and longest first: opid, time, type, namespace, the command on one line, index used, client, app, user, locks, transaction. Never kills anything.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("minSeconds", bounded(PropertyType::Number, Some(json!(0)), "Only operations running at least this long.")),
                ("namespace", string_prop("Only this database (\"shop\") or collection (\"shop.orders\").")),
                ("waitingForLock", boolean_prop(false, Some("Only the operations waiting for a lock."))),
                ("includeIdle", boolean_prop(false, Some("Also idle connections, cursors and sessions."))),
                ("limit", integer_prop(1.0, 500.0, 50.0, "Operations returned.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: current_operations,
        },
        ToolDeclaration {
            name: "index_advice",
            title: "Index advice".to_owned(),
            description: "The index advisor for a database or one collection: the indexes to create for the slow operations with their createIndex command and the shapes they serve, the redundant indexes and the one that serves them, the unused and hidden ones, with sizes. Only reads.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", string_prop("Only this collection.")),
            ],
            required: vec!["connection", "database"],
            reads_data: false,
            run: index_advice,
        },
        ToolDeclaration {
            name: "collection_stats",
            title: "Collection statistics".to_owned(),
            description: "Documents, data size, storage size and compression, free space, average document, capped, and each index with its size, uses since when, unique, sparse, TTL, partial, hidden, building.".to_owned(),
            properties: collection_target(),
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: collection_stats,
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
    group_of(ToolGroup::PerformanceTools, &declarations(), step)
}

/// Feature: mcp.performance-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.performance-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_performance_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, drive, failed, failure_of, mcp_state, name_of, ported_step,
        };
        use crate::mcp::tool::advice::{AdvisorReply, advice_text};
        use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
        use datardo_shared::state::AppState;

        fn shop_orders(more: Json) -> Json {
            let mut args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            if let (Some(args), Json::Object(more)) = (args.as_object_mut(), more) {
                args.extend(more);
            }
            args
        }

        fn collections(request: &MongoRequest) -> Option<Json> {
            if request.method != "listCollections" {
                return None;
            }
            let name = request.arguments.first().and_then(|filter| filter.get("name")).and_then(Json::as_str);
            Some(if name == Some("paid") {
                json!([{ "name": "paid", "type": "view", "options": { "viewOn": "orders", "pipeline": [] } }])
            } else {
                json!([{ "name": "orders", "type": "collection", "options": {} }])
            })
        }

        fn unexpected(request: &MongoRequest) -> Json {
            failed(&format!("unexpected {}", name_of(request)), None)
        }

        fn requests_of(sent: &[ConnectionRequest]) -> Vec<MongoRequest> {
            sent.iter()
                .filter_map(|each| match &each.request {
                    EngineRequest::Mongodb(request) => Some(request.clone()),
                    EngineRequest::Redis(_) => None,
                })
                .collect()
        }

        fn commands_of(sent: &[ConnectionRequest]) -> Vec<String> {
            requests_of(sent).iter().map(name_of).collect()
        }

        fn run(tool: &str, args: Json, replies: &Replies<'_>) -> Driven {
            drive(ported_step, tool, args, replies, mcp_state(StateOptions::default()))
        }

        fn run_in(tool: &str, args: Json, replies: &Replies<'_>, state: AppState) -> Driven {
            drive(ported_step, tool, args, replies, state)
        }

        fn collscan() -> Json {
            json!({
                "queryPlanner": { "winningPlan": { "stage": "COLLSCAN", "filter": { "status": { "$eq": "paid" } } }, "rejectedPlans": [] },
                "executionStats": { "nReturned": 3, "executionTimeMillis": 12, "totalKeysExamined": 0, "totalDocsExamined": 1000 },
                "ok": 1,
            })
        }

        #[test]
        fn explains_a_find_with_a_collection_scan_and_suggests_the_index_to_create_without_creating_it() {
            let driven = run(
                "explain_query",
                shop_orders(json!({ "filter": "{ status: \"paid\" }" })),
                &Replies::mongo(|request| {
                    collections(request).or_else(|| {
                        Some(if name_of(request) == "runCommand:explain" { collscan() } else { unexpected(request) })
                    })
                }),
            );
            let text = answer_of(&driven);
            assert!(
                text.contains("Plan: COLLSCAN (every document of the collection is read: no index serves the filter).")
            );
            assert!(text.contains("db.getCollection(\"orders\").createIndex({ status: 1 })"));
            assert!(!commands_of(&driven.sent).contains(&"runCommand:createIndexes".to_owned()));
            let explain = requests_of(&driven.sent).into_iter().find(|each| each.method == "runCommand").unwrap();
            let command = explain.arguments.first().unwrap();
            assert_eq!(command["verbosity"], json!("executionStats"));
            assert_eq!(command["explain"]["find"], json!("orders"));
        }

        #[test]
        fn refuses_a_pipeline_with_a_filter_sort_projection_or_limit() {
            let sentence = "Give either a pipeline or filter/sort/projection/limit, not both: put a $match, $sort, $project or $limit stage in the pipeline instead.";
            assert_eq!(
                failure_of(&run(
                    "explain_query",
                    shop_orders(json!({ "pipeline": "[ { $match: {} } ]", "filter": "{ a: 1 }" })),
                    &Replies::default()
                )),
                sentence
            );
            assert_eq!(
                failure_of(&run(
                    "explain_query",
                    shop_orders(json!({ "pipeline": "[ { $match: {} } ]", "limit": 5 })),
                    &Replies::default()
                )),
                sentence
            );
        }

        #[test]
        fn gives_the_slow_queries_as_shapes_reading_the_profiler_without_changing_it() {
            let profile = json!({
                "op": "query",
                "ns": "shop.orders",
                "command": { "find": "orders", "filter": { "a": "secret-value", "s": 5 }, "sort": { "b": 1 } },
                "millis": 250,
                "docsExamined": 5000,
                "keysExamined": 0,
                "nreturned": 2,
                "planSummary": "COLLSCAN",
                "ts": { "$date": { "$numberLong": "1763399000000" } },
            });
            let driven = run(
                "slow_queries",
                json!({ "connection": "Local", "database": "shop" }),
                &Replies::mongo(|request| {
                    Some(if name_of(request) == "runCommand:profile" {
                        json!({ "was": 2, "slowms": 100, "ok": 1 })
                    } else if request.method == "findOne" {
                        json!({ "_id": 1 })
                    } else if request.method == "find" {
                        json!([profile.clone()])
                    } else {
                        unexpected(request)
                    })
                }),
            );
            let text = answer_of(&driven);
            assert!(text.contains("find shop.orders: { a: ?, s: ? } · sort { b: 1 }"));
            assert!(!text.contains("secret-value"));
            let profiles: Vec<Json> = requests_of(&driven.sent)
                .iter()
                .filter(|each| name_of(each) == "runCommand:profile")
                .map(|each| each.arguments[0].clone())
                .collect();
            assert_eq!(profiles, vec![json!({ "profile": -1 })]);
        }

        #[test]
        fn reads_the_server_log_when_the_profiler_is_off_and_empty_and_says_how_to_turn_it_on() {
            let line = serde_json::to_string(&json!({
                "t": { "$date": "2025-11-17T17:10:00.000Z" },
                "msg": "Slow query",
                "attr": {
                    "ns": "shop.orders",
                    "command": { "find": "orders", "filter": { "a": 1 } },
                    "durationMillis": 300,
                    "planSummary": "COLLSCAN",
                    "docsExamined": 900,
                    "nreturned": 1,
                },
            }))
            .unwrap();
            let text = answer_of(&run(
                "slow_queries",
                json!({ "connection": "Local", "database": "shop" }),
                &Replies::mongo(|request| {
                    let name = name_of(request);
                    Some(if name == "runCommand:profile" {
                        json!({ "was": 0, "slowms": 100, "ok": 1 })
                    } else if request.method == "findOne" {
                        Json::Null
                    } else if name == "runCommand:getLog" {
                        json!({ "log": [line.clone()], "totalLinesWritten": 1 })
                    } else {
                        unexpected(request)
                    })
                }),
            ));
            assert!(text.contains("from the server log"));
            assert!(text.contains(
                "it can be turned on in Datardo's Monitor page (Profiler) or with db.setProfilingLevel(1, { slowms: 100 })"
            ));
            assert!(text.contains("find shop.orders: { a: ? }"));
        }

        #[test]
        fn refuses_the_profiler_without_a_database() {
            assert_eq!(
                failure_of(&run(
                    "slow_queries",
                    json!({ "connection": "Local", "source": "profiler" }),
                    &Replies::default()
                )),
                "database is required with source \"profiler\": each database has its own profiler."
            );
        }

        fn ops() -> Json {
            let mut inprog = vec![json!({
                "opid": 1,
                "active": true,
                "op": "command",
                "ns": "admin.$cmd",
                "command": { "currentOp": 1 },
                "secs_running": 0,
                "microsecs_running": 10,
            })];
            inprog.extend((0..12).map(|index| {
                json!({
                    "opid": index + 2,
                    "active": true,
                    "op": "query",
                    "ns": "shop.orders",
                    "command": {
                        "find": "orders",
                        "filter": { "email": "ada@example.com", "note": "n".repeat(400) },
                        "lsid": { "id": 1 },
                        "$clusterTime": {},
                    },
                    "secs_running": 2,
                    "microsecs_running": 2_000_000,
                    "client": "127.0.0.1:5000",
                })
            }));
            json!({ "inprog": inprog, "ok": 1 })
        }

        #[test]
        fn lists_the_operations_running_without_its_own_with_filters_in_the_head() {
            let text = answer_of(&run(
                "current_operations",
                json!({ "connection": "Local", "minSeconds": 3600, "namespace": "shop" }),
                &Replies::mongo(|_| Some(ops())),
            ));
            assert_eq!(text, "0 operations running 3600 s or more, in shop (of 12 active).");
        }

        #[test]
        fn cuts_each_command_at_300_characters_with_values_only_with_read_data_on_and_without_the_session_fields() {
            let on = answer_of(&run(
                "current_operations",
                json!({ "connection": "Local", "limit": 1 }),
                &Replies::mongo(|_| Some(ops())),
            ));
            assert!(on.contains("ada@example.com"));
            assert!(!on.contains("lsid"));
            let command = on.split('\n').find(|each| each.contains("ada@example.com")).unwrap_or("");
            assert!(command.trim().encode_utf16().count() <= 301);
            let off = answer_of(&run_in(
                "current_operations",
                json!({ "connection": "Local", "limit": 1 }),
                &Replies::mongo(|_| Some(ops())),
                mcp_state(StateOptions {
                    settings: Some(json!({ "datardo.mcp.readData": false })),
                    ..StateOptions::default()
                }),
            ));
            assert!(off.contains("email: ?"));
            assert!(!off.contains("ada@example.com"));
        }

        #[test]
        fn shows_the_user_s_own_operations_without_the_inprog_privilege() {
            let driven = run(
                "current_operations",
                json!({ "connection": "Local" }),
                &Replies::mongo(|request| {
                    let own = request
                        .arguments
                        .first()
                        .and_then(Json::as_object)
                        .is_some_and(|command| command.contains_key("$ownOps"));
                    Some(if own {
                        json!({ "inprog": [], "ok": 1 })
                    } else {
                        failed("not authorized on admin", Some(13))
                    })
                }),
            );
            assert!(answer_of(&driven).contains(
                "Only the user's own operations: seeing all of them needs the clusterMonitor role (inprog)."
            ));
        }

        #[test]
        fn answers_that_a_view_has_no_indexes_and_asks_the_advisor_otherwise() {
            assert_eq!(
                answer_of(&run(
                    "index_advice",
                    json!({ "connection": "Local", "database": "shop", "collection": "paid" }),
                    &Replies::mongo(collections)
                )),
                "shop.paid is a view: it has no indexes of its own (the indexes of orders serve it)."
            );
            let none = json!({
                "collections": 1,
                "indexes": 1,
                "indexBytes": 4096,
                "operations": { "count": 0, "source": "profiler" },
                "notes": [],
                "advice": [],
                "tooRecent": 0,
            });
            let answer = none.clone();
            let driven = run(
                "index_advice",
                json!({ "connection": "Local", "database": "shop" }),
                &Replies::app(move |_, _| Some(answer.clone())),
            );
            assert!(answer_of(&driven).contains("No advice: no missing, redundant, unused or hidden index found."));
            assert_eq!(driven.apps.iter().map(|each| each.action.as_str()).collect::<Vec<_>>(), ["advisor.analyze"]);
            let mut recent = none;
            recent["tooRecent"] = json!(2);
            let reply: AdvisorReply = serde_json::from_value(recent).unwrap();
            assert!(advice_text("shop", &reply).unwrap().contains(
                "2 indexes not used yet, whose statistics started less than 24 hours ago (a new index or a server restart): too early to call them unused."
            ));
        }
    }
}
