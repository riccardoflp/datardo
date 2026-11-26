//! Ported from `src/features/monitor/parts/slow-query-records.ts`
//! The reading of one slow operation, from a document of `system.profile` or from a "Slow query" line of the server
//! log (`monitor.read-slow-queries`, rules 1 to 6): its numbers, its kind, its query parts and its shape. The Index
//! advisor reads its slow operations with the same rules (`advisor.read-slow-operations`). Ported from Mongoster's
//! `src/shared/profile.ts` (`fromProfileDoc`, `fromLogLine`, `readCommand`, `isNoise`).

use super::ejson::{
    JsonRecord, date_of, first_present, is_record, is_typed_value, list_of, number_of, record_of, text_of,
};
use crate::monitor::query_shape::query_shape;
use crate::monitor::types::{QueryParts, SlowQuery, SlowQuerySource};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::js::js_entries;
use datardo_shared::json::Json;

/// The fields of a command that are not its query, left out of the command on one line (`monitor.read-operations`).
pub const OPERATION_NOISE: [&str; 13] = [
    "lsid",
    "$clusterTime",
    "$db",
    "$readPreference",
    "txnNumber",
    "autocommit",
    "startTransaction",
    "readConcern",
    "writeConcern",
    "apiVersion",
    "$audit",
    "$client",
    "mayBypassWriteBlocking",
];

/// The fields left out when the command of a slow operation is read (rule 5), beside [`OPERATION_NOISE`].
const SLOW_QUERY_MORE_NOISE: [&str; 11] = [
    "apiStrict",
    "apiDeprecationErrors",
    "cursor",
    "batchSize",
    "comment",
    "maxTimeMS",
    "allowDiskUse",
    "ordered",
    "bypassDocumentValidation",
    "shardVersion",
    "databaseVersion",
];

/// The fields left out when the command of a slow operation is read (rule 5).
#[must_use]
pub fn slow_query_noise() -> Vec<&'static str> {
    OPERATION_NOISE.iter().chain(SLOW_QUERY_MORE_NOISE.iter()).copied().collect()
}

/// The longest command on one line, in characters, before `…`.
pub const LONGEST_COMMAND: usize = 300;

/// A document of the query, or `None` when the value is not one.
fn document_of(value: Option<&Json>) -> Option<Json> {
    value.filter(|value| is_record(*value) && !is_typed_value(*value)).cloned()
}

/// The kind of a command and its query parts (rule 3); `statement` is `update` or `remove` for one statement.
#[must_use]
pub fn read_command(command: Option<&Json>, statement: Option<&str>) -> (String, QueryParts) {
    let empty = JsonRecord::new();
    let fields = record_of(command).unwrap_or(&empty);
    if statement == Some("update") {
        let query = QueryParts {
            filter: document_of(fields.get("q")),
            update: fields.get("u").cloned(),
            ..QueryParts::default()
        };
        return ("update".to_owned(), query);
    }
    if statement == Some("remove") {
        return ("delete".to_owned(), QueryParts { filter: document_of(fields.get("q")), ..QueryParts::default() });
    }
    let noise = slow_query_noise();
    let first = js_entries(fields)
        .into_iter()
        .map(|(key, _)| key.as_str())
        .find(|key| !noise.contains(key))
        .unwrap_or_default();
    match first {
        "find" => (
            "find".to_owned(),
            QueryParts {
                filter: document_of(fields.get("filter")),
                sort: document_of(fields.get("sort")),
                projection: document_of(fields.get("projection")),
                ..QueryParts::default()
            },
        ),
        "aggregate" => (
            "aggregate".to_owned(),
            QueryParts {
                pipeline: Some(
                    list_of(fields.get("pipeline")).iter().filter(|stage| is_record(*stage)).cloned().collect(),
                ),
                ..QueryParts::default()
            },
        ),
        "count" | "distinct" => {
            (first.to_owned(), QueryParts { filter: document_of(fields.get("query")), ..QueryParts::default() })
        }
        "findAndModify" | "findandmodify" => (
            "findAndModify".to_owned(),
            QueryParts {
                filter: document_of(fields.get("query")),
                sort: document_of(fields.get("sort")),
                update: fields.get("update").cloned(),
                ..QueryParts::default()
            },
        ),
        "" => (statement.unwrap_or("command").to_owned(), QueryParts::default()),
        other => (other.to_owned(), QueryParts::default()),
    }
}

/// A command on one line in mongosh syntax, without the `left` fields, cut at 300 characters with `…`.
#[must_use]
pub fn command_line(command: Option<&Json>, left: &[&str]) -> String {
    let Some(command) = record_of(command) else {
        return String::new();
    };
    let kept: JsonRecord = js_entries(command)
        .into_iter()
        .filter(|(key, _)| !left.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let text = formatted_value(&Json::Object(kept), Layout::OneLine, None);
    if text.chars().count() > LONGEST_COMMAND {
        let mut cut: String = text.chars().take(LONGEST_COMMAND).collect();
        cut.push('…');
        cut
    } else {
        text
    }
}

/// The users of an operation as `name@database` joined by `, `.
#[must_use]
pub fn users_text(value: Option<&Json>) -> Option<String> {
    let users: Vec<String> = list_of(value)
        .iter()
        .filter_map(|each| {
            let record = record_of(each)?;
            let name = text_of(record.get("user"))?;
            Some(format!("{name}@{}", text_of(record.get("db")).unwrap_or_default()))
        })
        .collect();
    if users.is_empty() { None } else { Some(users.join(", ")) }
}

/// What a profiler document or a log line says beside its command.
struct RecordFields<'a> {
    source: SlowQuerySource,
    time: f64,
    namespace: String,
    millis: f64,
    numbers: &'a JsonRecord,
    application: Option<String>,
    client: Option<String>,
    users: Option<String>,
    record: Json,
}

/// A slow operation from its fields, its command, the statement it is of, and the command that opened its cursor.
fn slow_query_of(
    fields: RecordFields<'_>,
    command: Option<&Json>,
    statement: Option<&str>,
    origin: Option<&Json>,
) -> SlowQuery {
    let get_more = record_of(command).is_some_and(|record| record.contains_key("getMore"));
    let read = if get_more && is_record(origin) { origin } else { command };
    let (kind, query) = read_command(read, if get_more { None } else { statement });
    let numbers = fields.numbers;
    SlowQuery {
        source: fields.source,
        time: fields.time,
        namespace: fields.namespace,
        get_more,
        millis: fields.millis,
        docs_examined: number_of(numbers.get("docsExamined")),
        keys_examined: number_of(numbers.get("keysExamined")),
        returned: number_of(numbers.get("nreturned")),
        plan: text_of(numbers.get("planSummary")).map(str::to_owned),
        in_memory_sort: numbers.get("hasSortStage") == Some(&Json::Bool(true)),
        application: fields.application,
        client: fields.client,
        users: fields.users,
        shape: query_shape(&kind, &query),
        kind,
        query,
        command: command_line(read, &slow_query_noise()),
        record: fields.record,
    }
}

/// A document of `system.profile` as a slow operation (rule 1).
#[must_use]
pub fn from_profile_document(document: &Json) -> SlowQuery {
    let empty = JsonRecord::new();
    let fields = record_of(document).unwrap_or(&empty);
    slow_query_of(
        RecordFields {
            source: SlowQuerySource::Profiler,
            time: date_of(fields.get("ts")).unwrap_or(0.0),
            namespace: text_of(fields.get("ns")).unwrap_or_default().to_owned(),
            millis: number_of(fields.get("millis")).unwrap_or(0.0),
            numbers: fields,
            application: text_of(fields.get("appName")).map(str::to_owned),
            client: text_of(fields.get("client")).map(str::to_owned),
            users: users_text(fields.get("allUsers")),
            record: Json::Object(fields.clone()),
        },
        first_present(Some(fields), &["command", "query"]),
        text_of(fields.get("op")),
        fields.get("originatingCommand"),
    )
}

/// A line as JSON, when it is an object; a line that is not JSON is not a slow query: it gives nothing (rule 2).
fn parsed_line(line: &str) -> Option<JsonRecord> {
    let parsed = serde_json::from_str::<Json>(line).ok()?;
    record_of(&parsed).cloned()
}

/// Whether a line is the command of a batch of updates or deletes, whose statements have lines of their own.
fn is_batch_of_writes(namespace: &str, command: &JsonRecord) -> bool {
    namespace.ends_with(".$cmd") && (command.contains_key("update") || command.contains_key("delete"))
}

/// A "Slow query" line of the server log as a slow operation, or `None` when it is not one (rule 2).
#[must_use]
pub fn from_log_line(line: &str) -> Option<SlowQuery> {
    let entry = parsed_line(line)?;
    if entry.get("msg").and_then(Json::as_str) != Some("Slow query") {
        return None;
    }
    let attributes = record_of(entry.get("attr"))?;
    let namespace = text_of(attributes.get("ns")).unwrap_or_default().to_owned();
    let command = Json::Object(record_of(attributes.get("command")).cloned().unwrap_or_default());
    if record_of(&command).is_some_and(|command| is_batch_of_writes(&namespace, command)) {
        return None;
    }
    let statement = text_of(attributes.get("type")).filter(|kind| *kind == "update" || *kind == "remove");
    Some(slow_query_of(
        RecordFields {
            source: SlowQuerySource::Log,
            time: date_of(entry.get("t")).unwrap_or(0.0),
            namespace,
            millis: number_of(attributes.get("durationMillis")).unwrap_or(0.0),
            numbers: attributes,
            application: text_of(attributes.get("appName")).map(str::to_owned),
            client: text_of(attributes.get("remote")).map(str::to_owned),
            users: None,
            record: Json::Object(entry.clone()),
        },
        Some(&command),
        statement,
        attributes.get("originatingCommand"),
    ))
}

/// The commands of the profiler, of the monitor and of the drivers, left out of the result (rule 6).
const MONITORING_KINDS: [&str; 17] = [
    "profile",
    "getLog",
    "hello",
    "isMaster",
    "ismaster",
    "ping",
    "currentOp",
    "serverStatus",
    "dbStats",
    "collStats",
    "listDatabases",
    "buildInfo",
    "getParameter",
    "endSessions",
    "saslStart",
    "saslContinue",
    "killCursors",
];

/// Whether an operation is the profiler's own, the monitor's or a driver's: left out of the result (rule 6).
#[must_use]
pub fn is_noise(operation: &SlowQuery) -> bool {
    operation.namespace.ends_with(".system.profile")
        || operation.namespace.starts_with("local.")
        || operation.namespace.starts_with("config.")
        || MONITORING_KINDS.contains(&operation.kind.as_str())
}
