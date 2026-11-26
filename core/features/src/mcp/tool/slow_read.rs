//! Ported from `src/features/mcp/tool/slow-read.ts`
//! How `slow_queries` reads the slow operations (`mcp.performance-tools`): the profiler of a database (`profile: -1`,
//! which only reads its level, then `system.profile`), or the `Slow query` lines of the server log (`getLog`). The
//! profiler's level is never changed: when it is off, the text says how the user can turn it on.

use super::deployment::not_authorized;
use super::explain::locale_text;
use super::mongo::{MongoPlace, field_of, list_of, mongo_call, number_in};
use super::program::{ToolResult, ToolSession, problem, reply_at};
use super::slow_ops::{SlowOp, from_log_line, from_profile_document, is_noise};
use crate::mcp::types::{failed_reply, is_failed};
use crate::query::mongosh::ejson::js_to_string;
use datardo_shared::connection::ConnectionView;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde_json::json;

/// The profiler documents read per database, the most recent.
pub const PROFILE_LIMIT: u64 = 5000;

/// Where the operations are read from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlowSource {
    /// The profiler when it is on or has recorded something, the server log otherwise.
    Auto,
    /// The profiler.
    Profiler,
    /// The server log.
    Log,
}

/// Where the operations were read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlowUsed {
    /// The profiler.
    Profiler,
    /// The server log.
    Log,
}

/// The operations read, and where.
#[derive(Clone, PartialEq, Debug)]
pub struct SlowRead {
    /// The operations.
    pub ops: Vec<SlowOp>,
    /// Where they were read.
    pub used: SlowUsed,
    /// The profiler's level.
    pub level: Option<f64>,
    /// The threshold of a slow operation, in milliseconds.
    pub slowms: Option<f64>,
    /// What the text says first.
    pub notes: Vec<String>,
}

/// What [`read_slow_ops`] is asked: the source, the database, and the time the operations end from.
#[derive(Clone, PartialEq, Debug)]
pub struct SlowAsked {
    /// Where to read.
    pub source: SlowSource,
    /// The database.
    pub database: Option<String>,
    /// From when, in milliseconds.
    pub since: Option<f64>,
}

/// `Not authorized to <action>: the user needs the <role> role (…).`, or `Could not <action>: …`.
#[must_use]
pub fn refused_sentence(reply: &Json, action: &str, role: &str) -> String {
    let message = failed_reply(reply).map_or_else(|| js_to_string(reply), |failure| failure.message);
    if not_authorized(reply) {
        format!("Not authorized to {action}: the user needs the {role} role ({message}).")
    } else {
        format!("Could not {action}: {message}")
    }
}

fn turn_on(database: &str) -> String {
    format!(
        "it can be turned on in Datardo's Monitor page (Profiler) or with db.setProfilingLevel(1, {{ slowms: 100 }}) on {database}"
    )
}

struct Profiler {
    status: Json,
    entry: Json,
    level: Option<f64>,
    slowms: Option<f64>,
}

fn profile_place(place: &MongoPlace) -> MongoPlace {
    MongoPlace::collection(&place.connection, &place.database, "system.profile")
}

fn profiler_of(session: &mut ToolSession<'_>, place: &MongoPlace) -> ToolResult<Profiler> {
    let replies = session.send(vec![
        mongo_call(place, "runCommand", vec![json!({ "profile": -1 })], None),
        mongo_call(&profile_place(place), "findOne", vec![json!({}), json!({ "projection": { "_id": 1 } })], None),
    ])?;
    let status = reply_at(&replies, 0).clone();
    let entry = reply_at(&replies, 1).clone();
    let read = |name: &str| if is_failed(&status) { None } else { number_in(field_of(Some(&status), name)) };
    let (level, slowms) = (read("was"), read("slowms"));
    Ok(Profiler { status, entry, level, slowms })
}

fn from_profiler(
    session: &mut ToolSession<'_>,
    place: &MongoPlace,
    profiler: &Profiler,
    since: Option<f64>,
) -> ToolResult<SlowRead> {
    let database = &place.database;
    let filter = since.map_or_else(
        || json!({}),
        |since| json!({ "ts": { "$gte": { "$date": { "$numberLong": js_number_text(since) } } } }),
    );
    let replies = session.send(vec![mongo_call(
        &profile_place(place),
        "find",
        vec![filter, json!({ "sort": { "ts": -1 } })],
        Some(PROFILE_LIMIT + 1),
    )])?;
    let found = reply_at(&replies, 0);
    if is_failed(found) {
        return Err(problem(refused_sentence(found, &format!("read {database}.system.profile"), "dbAdmin")));
    }
    let documents = list_of(Some(found));
    let entries = !profiler.entry.is_null() && !is_failed(&profiler.entry);
    let mut notes = vec![];
    #[allow(clippy::float_cmp)]
    let off = profiler.level == Some(0.0);
    if off {
        notes.push(if entries {
            format!(
                "The profiler of {database} is off now: these are the operations it recorded before; {}.",
                turn_on(database)
            )
        } else {
            format!(
                "The profiler of {database} is off (level 0), so it records nothing: {}. Without it, source \"log\" reads the slow operations of the server log.",
                turn_on(database)
            )
        });
    }
    let limit = usize::try_from(PROFILE_LIMIT).unwrap_or(usize::MAX);
    if documents.len() > limit {
        #[allow(clippy::cast_precision_loss)]
        let most = PROFILE_LIMIT as f64;
        notes.push(format!("Only the {} most recent profiler entries were read.", locale_text(most)));
    }
    Ok(SlowRead {
        ops: documents.iter().take(limit).map(from_profile_document).filter(|op| !is_noise(op)).collect(),
        used: SlowUsed::Profiler,
        level: profiler.level,
        slowms: profiler.slowms,
        notes,
    })
}

struct LogRead {
    ops: Vec<SlowOp>,
    limited: bool,
    slowms: Option<f64>,
}

fn from_log(
    session: &mut ToolSession<'_>,
    connection: &ConnectionView,
    database: Option<&str>,
    since: Option<f64>,
) -> ToolResult<LogRead> {
    let id = &connection.saved.id;
    let replies = session.send(vec![
        mongo_call(&MongoPlace::database(id, "admin"), "runCommand", vec![json!({ "getLog": "global" })], None),
        mongo_call(
            &MongoPlace::database(id, database.unwrap_or("admin")),
            "runCommand",
            vec![json!({ "profile": -1 })],
            None,
        ),
    ])?;
    let log = reply_at(&replies, 0);
    let status = reply_at(&replies, 1);
    if is_failed(log) {
        return Err(problem(refused_sentence(log, "read the server log (getLog)", "clusterMonitor")));
    }
    let lines: Vec<&str> = list_of(field_of(Some(log), "log")).iter().filter_map(Json::as_str).collect();
    let mut ops: Vec<SlowOp> = lines
        .iter()
        .filter_map(|line| from_log_line(line))
        .filter(|op| since.is_none_or(|since| op.at >= since))
        .filter(|op| !is_noise(op) && database.is_none_or(|database| op.ns.starts_with(&format!("{database}."))))
        .collect();
    ops.reverse();
    let slowms = if is_failed(status) { None } else { number_in(field_of(Some(status), "slowms")) };
    #[allow(clippy::cast_precision_loss)]
    let written = lines.len() as f64;
    Ok(LogRead { ops, limited: number_in(field_of(Some(log), "totalLinesWritten")).unwrap_or(0.0) > written, slowms })
}

/// The slow operations from the profiler of `database` or the server log, as `source` asks.
///
/// # Errors
/// [`super::program::Stop::Waiting`] while the replies are not in; [`super::program::Stop::Problem`] when what was
/// asked cannot be read.
pub fn read_slow_ops(
    session: &mut ToolSession<'_>,
    connection: &ConnectionView,
    asked: &SlowAsked,
) -> ToolResult<SlowRead> {
    let SlowAsked { source, database, since } = asked;
    let mut notes = vec![];
    if let Some(database) = database
        && *source != SlowSource::Log
    {
        let place = MongoPlace::database(&connection.saved.id, database);
        let profiler = profiler_of(session, &place)?;
        if *source == SlowSource::Profiler && is_failed(&profiler.status) {
            return Err(problem(refused_sentence(
                &profiler.status,
                &format!("read the profiler status of {database}"),
                "dbAdmin",
            )));
        }
        let read_error = is_failed(&profiler.entry);
        if *source == SlowSource::Profiler && read_error {
            return Err(problem(refused_sentence(
                &profiler.entry,
                &format!("read {database}.system.profile"),
                "dbAdmin",
            )));
        }
        let entries = !read_error && !profiler.entry.is_null();
        if !read_error && (*source == SlowSource::Profiler || profiler.level.unwrap_or(0.0) > 0.0 || entries) {
            return from_profiler(session, &place, &profiler, *since);
        }
        notes.push(if is_failed(&profiler.status) || read_error {
            format!(
                "The profiler of {database} couldn't be read (it needs the dbAdmin role): showing the slow operations of the server log."
            )
        } else {
            format!(
                "The profiler of {database} is off (level 0) and has recorded nothing: showing the slow operations of the server log; {}.",
                turn_on(database)
            )
        });
    }
    let log = from_log(session, connection, database.as_deref(), *since)?;
    if log.limited {
        notes.push(
            "The server keeps only its most recent 1,024 log lines in memory: older slow operations are not in them."
                .to_owned(),
        );
    }
    Ok(SlowRead { ops: log.ops, used: SlowUsed::Log, level: None, slowms: log.slowms, notes })
}
