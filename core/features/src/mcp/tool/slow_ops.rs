//! Ported from `src/features/mcp/tool/slow-ops.ts`
//! The slow operations `slow_queries` groups by query shape (`mcp.performance-tools`), read from a profiler document
//! (`system.profile`) or a line of the server log (`getLog: "global"`, the `Slow query` lines). The monitor's cards
//! that read them (`monitor.profiler`, M30) are not on this branch: this is a stand-in that reads the same fields, to
//! be replaced by theirs. The shapes keep the keys and the operators, never a value: `{ a: ?, s: { $gt: ? } }`.

use super::explain::{IndexKeys, create_index_command, locale_text, suggest_index};
use super::mongo::{date_in, field_of, list_of, number_in, shell_text, text_in};
use crate::mcp::output_limits::counted;
use crate::mcp::read_data::HIDDEN_VALUE;
use crate::query::mongosh::ejson::{BsonType, subdocument, wrapper_type};
use datardo_shared::feature::Failure;
use datardo_shared::js::math_round;
use datardo_shared::js::{iso_string, js_entries, json_quoted, string_of};
use datardo_shared::json::{Json, JsonObject};
use std::cmp::Ordering;
use std::collections::HashMap;

/// One slow operation.
#[derive(Clone, PartialEq, Debug)]
pub struct SlowOp {
    /// When it ended, in milliseconds.
    pub at: f64,
    /// Its kind: `find`, `aggregate`, `update`…
    pub kind: String,
    /// Whether it is a `getMore` of a cursor.
    pub get_more: bool,
    /// Its namespace: `shop.orders`.
    pub ns: String,
    /// How long it took.
    pub millis: f64,
    /// The documents it examined.
    pub docs_examined: f64,
    /// The keys it examined.
    pub keys_examined: f64,
    /// The documents it returned.
    pub nreturned: f64,
    /// Its plan: `COLLSCAN`, `IXSCAN { a: 1 }`.
    pub plan: Option<String>,
    /// Whether it sorted in memory.
    pub sort_stage: bool,
    /// The application that sent it.
    pub app: Option<String>,
    /// Its filter.
    pub filter: Option<JsonObject>,
    /// Its sort.
    pub sort: Option<JsonObject>,
    /// Its shape, without a value.
    pub shape: String,
}

/// The fields of a command that are not its query.
const NOISE: [&str; 24] = [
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
    "apiStrict",
    "apiDeprecationErrors",
    "$audit",
    "$client",
    "mayBypassWriteBlocking",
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

fn is_noise_key(key: &str) -> bool {
    NOISE.contains(&key)
}

/// A command without the fields of its session and of its driver.
#[must_use]
pub fn without_noise(command: Option<&Json>) -> JsonObject {
    let Some(command) = command.and_then(Json::as_object) else {
        return JsonObject::new();
    };
    js_entries(command)
        .into_iter()
        .filter(|(key, _)| !is_noise_key(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// A key as it is written in a shape: bare when it is an identifier (`/^[A-Za-z_$][\w$]*$/u`), quoted otherwise.
fn key_text(key: &str) -> String {
    let mut characters = key.chars();
    let identifier = characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$');
    if identifier { key.to_owned() } else { json_quoted(key) }
}

/// Whether a string has the form of a field path (`"$total"`, `"$items.qty"`) or of a variable (`"$$ROOT"`):
/// `/^\$\$?[A-Za-z_][\w.]*$/u`, the only strings that are part of a shape. A value may start with `$` too (a password
/// hash such as `"$2b$10$…"`, a price such as `"$19.99"`), and is then no path.
#[must_use]
pub fn is_field_path(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('$') else {
        return false;
    };
    let rest = rest.strip_prefix('$').unwrap_or(rest);
    let mut characters = rest.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '.')
}

/// Whether a number is what a sort or a projection says of a field: 1, -1 or 0.
#[allow(clippy::float_cmp)]
fn is_field_direction(number: f64) -> bool {
    number == 1.0 || number == -1.0 || number == 0.0
}

/// The shape of a value: `?` for every value, the keys, operators and field paths (`"$total"`) kept. With
/// `keep_numbers` (a sort, a projection, at any depth), what they say of a field stays too: `1`, `-1`, `0`, `true`
/// and `false`; any other number is a value (`{ $literal: 4242 }`). A command the server cut short for its size
/// (`{ $truncated: "…" }`) is the text of the command with its values in it: `{ $truncated: ? }`.
#[must_use]
pub fn query_shape(value: &Json, keep_numbers: bool) -> String {
    match value {
        Json::Array(items) => {
            let mut parts: Vec<String> = vec![];
            for shape in items.iter().map(|each| query_shape(each, keep_numbers)) {
                if !parts.contains(&shape) {
                    parts.push(shape);
                }
            }
            match parts.as_slice() {
                [] => "[]".to_owned(),
                [only] if only == HIDDEN_VALUE => "[?]".to_owned(),
                _ => format!("[{}]", parts.join(", ")),
            }
        }
        Json::Object(object) => {
            if wrapper_type(object).is_some() {
                return if wrapper_type(object) == Some(BsonType::Regex) {
                    "/?/".to_owned()
                } else if keep_numbers && number_in(Some(value)).is_some_and(is_field_direction) {
                    shell_text(Some(value))
                } else {
                    HIDDEN_VALUE.to_owned()
                };
            }
            let entries = js_entries(object);
            if entries.is_empty() {
                return "{}".to_owned();
            }
            let keep = |key: &str| keep_numbers || ["$sort", "$project", "sort", "projection"].contains(&key);
            let shown: Vec<String> = entries
                .into_iter()
                .map(|(key, each)| {
                    let shape =
                        if key == "$truncated" { HIDDEN_VALUE.to_owned() } else { query_shape(each, keep(key)) };
                    format!("{}: {shape}", key_text(key))
                })
                .collect();
            format!("{{ {} }}", shown.join(", "))
        }
        Json::String(text) if is_field_path(text) => json_quoted(text),
        Json::Number(number) if keep_numbers && number.as_f64().is_some_and(is_field_direction) => {
            string_of(Some(value))
        }
        Json::Bool(_) if keep_numbers => string_of(Some(value)),
        _ => HIDDEN_VALUE.to_owned(),
    }
}

/// What a command is: its kind, its filter and sort, and its shape.
#[derive(Clone, PartialEq, Debug)]
pub struct CommandRead {
    /// Its kind.
    pub kind: String,
    /// Its filter.
    pub filter: Option<JsonObject>,
    /// Its sort.
    pub sort: Option<JsonObject>,
    /// Its shape.
    pub shape: String,
}

fn object_of(value: Option<&Json>) -> Option<JsonObject> {
    subdocument(value).cloned()
}

/// The parts of a command its shape shows.
#[derive(Default)]
struct Parts<'a> {
    filter: Option<&'a JsonObject>,
    sort: Option<&'a JsonObject>,
    projection: Option<&'a JsonObject>,
    /// `None` when the command has no update, or when it is `undefined`.
    update: Option<&'a Json>,
}

fn shape_of_parts(kind: &str, parts: &Parts<'_>) -> String {
    let object = |value: &JsonObject| Json::Object(value.clone());
    let mut shown = vec![];
    if let Some(filter) = parts.filter {
        shown.push(query_shape(&object(filter), false));
    }
    if let Some(sort) = parts.sort {
        shown.push(format!("sort {}", query_shape(&object(sort), true)));
    }
    if let Some(projection) = parts.projection {
        shown.push(format!("project {}", query_shape(&object(projection), true)));
    }
    if let Some(update) = parts.update {
        shown.push(format!("update {}", query_shape(update, false)));
    }
    if !shown.is_empty() {
        shown.join(" · ")
    } else if ["find", "count", "distinct"].contains(&kind) {
        "{}".to_owned()
    } else {
        String::new()
    }
}

/// The kind of a command and its query, as its shape.
#[must_use]
pub fn read_command(command: Option<&Json>, op: Option<&str>) -> CommandRead {
    let empty = JsonObject::new();
    let c = command.and_then(Json::as_object).unwrap_or(&empty);
    if op == Some("update") || op == Some("remove") {
        let filter = object_of(c.get("q"));
        let kind = if op == Some("update") { "update" } else { "delete" };
        let update = if op == Some("update") { c.get("u") } else { None };
        let shape = shape_of_parts(kind, &Parts { filter: filter.as_ref(), update, ..Parts::default() });
        return CommandRead { kind: kind.to_owned(), filter, sort: None, shape };
    }
    let first = js_entries(c).into_iter().map(|(key, _)| key.as_str()).find(|key| !is_noise_key(key)).unwrap_or("");
    if first == "aggregate" {
        let pipeline: Vec<Json> = list_of(c.get("pipeline"))
            .iter()
            .map(|stage| Json::Object(stage.as_object().cloned().unwrap_or_default()))
            .collect();
        let matched = object_of(field_of(pipeline.first(), "$match"));
        let sorting = if matched.is_none() { pipeline.first() } else { pipeline.get(1) };
        let sort = object_of(field_of(sorting, "$sort"));
        return CommandRead {
            kind: "aggregate".to_owned(),
            filter: matched,
            sort,
            shape: query_shape(&Json::Array(pipeline), false),
        };
    }
    let key = match first {
        "find" => Some("filter"),
        "count" | "distinct" | "findAndModify" | "findandmodify" => Some("query"),
        _ => None,
    };
    let Some(key) = key else {
        let kind = if first.is_empty() { op.unwrap_or("command") } else { first };
        return CommandRead {
            kind: kind.to_owned(),
            filter: None,
            sort: None,
            shape: shape_of_parts(kind, &Parts::default()),
        };
    };
    let kind = if first == "findandmodify" { "findAndModify" } else { first };
    let filter = object_of(c.get(key));
    let sort = object_of(c.get("sort"));
    let projection = object_of(c.get("projection"));
    let update = if kind == "findAndModify" { c.get("update") } else { None };
    let shape = shape_of_parts(
        kind,
        &Parts { filter: filter.as_ref(), sort: sort.as_ref(), projection: projection.as_ref(), update },
    );
    CommandRead { kind: kind.to_owned(), filter, sort, shape }
}

/// The fields of a slow operation read from its document or its line, before its command is read.
struct OpFields {
    at: f64,
    ns: String,
    millis: f64,
    docs_examined: f64,
    keys_examined: f64,
    nreturned: f64,
    plan: Option<String>,
    sort_stage: bool,
    app: Option<String>,
}

fn slow_op(fields: OpFields, command: Option<&Json>, op: Option<&str>, originating: Option<&Json>) -> SlowOp {
    let get_more = field_of(command, "getMore").is_some();
    let read = read_command(if get_more && originating.is_some() { originating } else { command }, op);
    SlowOp {
        at: fields.at,
        kind: read.kind,
        get_more,
        ns: fields.ns,
        millis: fields.millis,
        docs_examined: fields.docs_examined,
        keys_examined: fields.keys_examined,
        nreturned: fields.nreturned,
        plan: fields.plan,
        sort_stage: fields.sort_stage,
        app: fields.app,
        filter: read.filter,
        sort: read.sort,
        shape: read.shape,
    }
}

fn owned(text: Option<&str>) -> Option<String> {
    text.map(str::to_owned)
}

/// An operation of `system.profile`.
#[must_use]
pub fn from_profile_document(document: &Json) -> SlowOp {
    let field = |name: &str| field_of(Some(document), name);
    slow_op(
        OpFields {
            at: date_in(field("ts")).unwrap_or(0.0),
            ns: text_in(field("ns")).unwrap_or("").to_owned(),
            millis: number_in(field("millis")).unwrap_or(0.0),
            docs_examined: number_in(field("docsExamined")).unwrap_or(0.0),
            keys_examined: number_in(field("keysExamined")).unwrap_or(0.0),
            nreturned: number_in(field("nreturned")).unwrap_or(0.0),
            plan: owned(text_in(field("planSummary"))),
            sort_stage: field("hasSortStage") == Some(&Json::Bool(true)),
            app: owned(text_in(field("appName"))),
        },
        field("command").filter(|command| !command.is_null()).or_else(|| field("query")),
        text_in(field("op")),
        field("originatingCommand"),
    )
}

/// A line of the log read as JSON; one that is not JSON (MongoDB before 4.4) is not a slow operation that can be read.
fn parsed_line(line: &str) -> Json {
    serde_json::from_str::<Json>(line).ok().filter(Json::is_object).unwrap_or_else(|| Json::Object(JsonObject::new()))
}

/// A `Slow query` line of the server log (MongoDB 4.4 and later), or `None` for any other line.
#[must_use]
pub fn from_log_line(line: &str) -> Option<SlowOp> {
    let entry = parsed_line(line);
    let attr = field_of(Some(&entry), "attr");
    if field_of(Some(&entry), "msg").and_then(Json::as_str) != Some("Slow query") {
        return None;
    }
    let field = |name: &str| field_of(attr, name);
    let ns = text_in(field("ns")).unwrap_or("").to_owned();
    let command = Json::Object(field("command").and_then(Json::as_object).cloned().unwrap_or_default());
    if ns.ends_with(".$cmd")
        && (field_of(Some(&command), "update").is_some() || field_of(Some(&command), "delete").is_some())
    {
        return None;
    }
    let kind = text_in(field("type")).filter(|kind| *kind == "update" || *kind == "remove");
    Some(slow_op(
        OpFields {
            at: date_in(field_of(Some(&entry), "t")).unwrap_or(0.0),
            ns,
            millis: number_in(field("durationMillis")).unwrap_or(0.0),
            docs_examined: number_in(field("docsExamined")).unwrap_or(0.0),
            keys_examined: number_in(field("keysExamined")).unwrap_or(0.0),
            nreturned: number_in(field("nreturned")).unwrap_or(0.0),
            plan: owned(text_in(field("planSummary"))),
            sort_stage: field("hasSortStage") == Some(&Json::Bool(true)),
            app: owned(text_in(field("appName"))),
        },
        Some(&command),
        kind,
        field("originatingCommand"),
    ))
}

/// Whether an operation is one of the monitoring tools' own (this tool's `profile` and `getLog` among them).
#[must_use]
pub fn is_noise(op: &SlowOp) -> bool {
    ["hello", "isMaster", "ismaster", "ping", "profile", "getLog", "currentOp", "serverStatus", "buildInfo"]
        .contains(&op.kind.as_str())
        || op.ns.starts_with("admin.")
        || op.ns.starts_with("local.")
        || op.ns.starts_with("config.")
}

/// The operations of one shape.
#[derive(Clone, PartialEq, Debug)]
pub struct SlowOpGroup {
    /// Their kind.
    pub kind: String,
    /// Their namespace.
    pub ns: String,
    /// Their shape.
    pub shape: String,
    /// How many there are, next batches included.
    pub count: u64,
    /// How many are next batches of a cursor.
    pub get_mores: u64,
    /// Their time in all.
    pub total_ms: f64,
    /// The longest.
    pub max_ms: f64,
    /// The documents they examined.
    pub docs_examined: f64,
    /// The keys they examined.
    pub keys_examined: f64,
    /// The documents they returned.
    pub nreturned: f64,
    /// Their plans, each once.
    pub plans: Vec<String>,
    /// Whether one sorted in memory.
    pub sort_stage: bool,
    /// When the last ended.
    pub last: f64,
    /// The applications that sent them, each once.
    pub apps: Vec<String>,
    /// An index that could help.
    pub suggestion: Option<IndexKeys>,
}

fn merged(group: Option<SlowOpGroup>, op: &SlowOp) -> SlowOpGroup {
    let mut group = group.unwrap_or_else(|| SlowOpGroup {
        kind: op.kind.clone(),
        ns: op.ns.clone(),
        shape: op.shape.clone(),
        count: 0,
        get_mores: 0,
        total_ms: 0.0,
        max_ms: 0.0,
        docs_examined: 0.0,
        keys_examined: 0.0,
        nreturned: 0.0,
        plans: vec![],
        sort_stage: false,
        last: 0.0,
        apps: vec![],
        suggestion: None,
    });
    group.count += 1;
    group.get_mores += u64::from(op.get_more);
    group.total_ms += op.millis;
    group.max_ms = group.max_ms.max(op.millis);
    group.docs_examined += op.docs_examined;
    group.keys_examined += op.keys_examined;
    group.nreturned += op.nreturned;
    if let Some(plan) = &op.plan
        && !group.plans.contains(plan)
    {
        group.plans.push(plan.clone());
    }
    group.sort_stage = group.sort_stage || op.sort_stage;
    group.last = group.last.max(op.at);
    if let Some(app) = &op.app
        && !group.apps.contains(app)
    {
        group.apps.push(app.clone());
    }
    group
}

/// The operations grouped by namespace, kind and shape, the slowest in total first, with an index that could help.
#[must_use]
pub fn group_ops(ops: &[SlowOp]) -> Vec<SlowOpGroup> {
    let mut groups: Vec<(SlowOpGroup, &SlowOp)> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for op in ops {
        let key = format!("{}\u{0}{}\u{0}{}", op.ns, op.kind, op.shape);
        match at.get(&key).and_then(|index| groups.get_mut(*index)) {
            Some((group, example)) => {
                *group = merged(Some(group.clone()), op);
                if (example.get_more && !op.get_more) || (!op.get_more && op.millis > example.millis) {
                    *example = op;
                }
            }
            None => {
                at.insert(key, groups.len());
                groups.push((merged(None, op), op));
            }
        }
    }
    let empty = JsonObject::new();
    let mut groups: Vec<SlowOpGroup> = groups
        .into_iter()
        .map(|(group, example)| {
            let scanned = group.docs_examined / group.nreturned.max(1.0);
            let helps = group.plans.iter().any(|plan| plan.contains("COLLSCAN")) || group.sort_stage || scanned >= 10.0;
            let suggestion = if helps {
                suggest_index(example.filter.as_ref().unwrap_or(&empty), example.sort.as_ref())
            } else {
                None
            };
            SlowOpGroup { suggestion, ..group }
        })
        .collect();
    groups.sort_by(|one, other| {
        other.total_ms.partial_cmp(&one.total_ms).unwrap_or(Ordering::Equal).then(other.count.cmp(&one.count))
    });
    groups
}

fn ms(value: f64) -> String {
    format!("{} ms", locale_text(math_round(value)))
}

#[allow(clippy::cast_precision_loss)]
fn number(count: u64) -> f64 {
    count as f64
}

/// A group as text, its values left out.
///
/// # Errors
/// A failure when the time of its last operation cannot be written (`RangeError: Invalid time value`).
pub fn group_text(group: &SlowOpGroup, index: usize) -> Result<String, Failure> {
    let collection = group.ns.find('.').map_or(group.ns.as_str(), |at| group.ns.get(at + 1..).unwrap_or(""));
    let runs = group.count - group.get_mores;
    let per_returned = math_round(group.docs_examined / group.nreturned.max(1.0));
    let mut plan = vec![];
    if !group.plans.is_empty() {
        plan.push(format!("plan {}", group.plans.join(" | ")));
    }
    if group.sort_stage {
        plan.push("in-memory sort".to_owned());
    }
    let last = iso_string(group.last).ok_or_else(|| Failure::new("Invalid time value"))?;
    let mut lines = vec![
        format!(
            "{index}. {} {}{}",
            group.kind,
            group.ns,
            if group.shape.is_empty() { String::new() } else { format!(": {}", group.shape) }
        ),
        format!(
            "   {}{}, total {}, avg {}, max {}",
            counted(number(if runs == 0 { group.count } else { runs }), "operation", None),
            if group.get_mores == 0 {
                String::new()
            } else {
                format!(" + {}", counted(number(group.get_mores), "next batch", Some("next batches")))
            },
            ms(group.total_ms),
            ms(group.total_ms / number(group.count)),
            ms(group.max_ms)
        ),
        format!(
            "   examined {} and {} for {} returned{}",
            counted(group.docs_examined, "document", None),
            counted(group.keys_examined, "key", None),
            locale_text(group.nreturned),
            if group.docs_examined >= group.nreturned.max(1.0) * 10.0 {
                format!(" ({} per document returned)", locale_text(per_returned))
            } else {
                String::new()
            }
        ),
    ];
    if !plan.is_empty() {
        lines.push(format!("   {}", plan.join(", ")));
    }
    if let Some(suggestion) = &group.suggestion {
        lines.push(format!(
            "   index that could help: {}  →  {}",
            shell_text(Some(&Json::Object(suggestion.clone()))),
            create_index_command(collection, suggestion)
        ));
    }
    lines.push(format!(
        "   last {last}{}",
        if group.apps.is_empty() { String::new() } else { format!(", apps: {}", group.apps.join(", ")) }
    ));
    Ok(lines.join("\n"))
}

/// Whether a namespace is in the filter: a database (`shop`) or a collection (`shop.orders`).
#[must_use]
pub fn in_namespace(ns: &str, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    if filter.contains('.') { ns == filter } else { ns.split('.').next().unwrap_or(ns) == filter }
}
