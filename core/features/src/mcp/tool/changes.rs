//! Ported from `src/features/mcp/tool/changes.ts`
//! The text of `watch_changes` and `write_history` (`mcp.debugging-tools`): a change stream's events, the oplog's
//! entries, the updates' fields set and unset, and the sentences of the server's refusals. Values arrive as canonical
//! Extended JSON: a timestamp is `{ $timestamp: { t, i } }`, a date `{ $date: … }`.
//!
//! A time `Date` cannot hold (beyond ±8.64e15 ms) makes JavaScript's `toISOString` throw: it is a [`Failure`] here.

use super::deployment::{code_of, not_authorized};
use super::mongo::{date_in, list_of, number_in, record_of, shell_text, text_in};
use crate::javascript::{math_round, to_fixed};
use crate::mcp::output_limits::{LONGEST_VALUE, clipped_value};
use crate::mcp::types::failed_reply;
use crate::query::mongosh::ejson::{js_entries, js_iso_string, js_to_string};
use datardo_shared::feature::Failure;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use serde_json::json;

/// The events of a change stream that only MongoDB 6.0 and later send, with `showExpandedEvents`.
pub const EXPANDED_EVENTS: [&str; 7] = [
    "create",
    "createIndexes",
    "dropIndexes",
    "modify",
    "shardCollection",
    "refineCollectionShardKey",
    "reshardCollection",
];

/// The operations `operationTypes` may name: those of every version, then the [`EXPANDED_EVENTS`].
pub const CHANGE_EVENTS: [&str; 15] = [
    "insert",
    "update",
    "replace",
    "delete",
    "drop",
    "rename",
    "dropDatabase",
    "invalidate",
    "create",
    "createIndexes",
    "dropIndexes",
    "modify",
    "shardCollection",
    "refineCollectionShardKey",
    "reshardCollection",
];

/// The operations `write_history` may name, with their letter in the oplog.
pub const OPLOG_OPERATIONS: [(&str, &str); 4] = [("insert", "i"), ("update", "u"), ("delete", "d"), ("command", "c")];

/// A value on one line, cut at `LONGEST_VALUE` (or `most`) characters; a value missing is written `null`.
#[must_use]
pub fn clipped(value: Option<&Json>, most: Option<usize>) -> String {
    clipped_value(&shell_text(Some(value.unwrap_or(&Json::Null))), most.unwrap_or(LONGEST_VALUE))
}

/// The seconds of a `{ $timestamp: { t, i } }`, or `None`.
#[must_use]
pub fn timestamp_seconds(value: Option<&Json>) -> Option<f64> {
    let timestamp = record_of(record_of(value).get("$timestamp"));
    number_in(timestamp.get("t"))
}

/// A time to the millisecond, in UTC: `2026-11-17T10:20:30.123Z`.
///
/// # Errors
/// When `Date` cannot hold the time (`Invalid time value`).
pub fn iso_text(milliseconds: f64) -> Result<String, Failure> {
    js_iso_string(milliseconds).ok_or_else(|| Failure::new("Invalid time value"))
}

/// The time of an event or of an oplog entry: its wall clock, else its timestamp's seconds; `?` when it has neither.
///
/// # Errors
/// When `Date` cannot hold the time.
pub fn time_of(wall: Option<&Json>, timestamp: Option<&Json>) -> Result<String, Failure> {
    if let Some(date) = date_in(wall) {
        return iso_text(date);
    }
    match timestamp_seconds(timestamp) {
        None => Ok("?".to_owned()),
        Some(seconds) => iso_text(seconds * 1000.0),
    }
}

/// The fields an update sets and unsets, from its oplog entry (`$v: 2` diff, or `$set` and `$unset`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct UpdateChanges {
    /// The fields set, by path, with their values.
    pub set: JsonObject,
    /// The fields unset.
    pub unset: Vec<String>,
    /// The arrays truncated: `tags to 2`.
    pub truncated: Vec<String>,
}

/// Whether a key is `/^u\d+$/u`.
fn is_array_update(key: &str) -> bool {
    key.strip_prefix('u').is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A key without its first letter (`key.slice(1)`; the keys of a diff start with an ASCII letter).
fn after_first(key: &str) -> &str {
    let mut characters = key.chars();
    characters.next();
    characters.as_str()
}

fn walk_diff(diff: &JsonObject, prefix: &str, into: &mut UpdateChanges) {
    for (key, value) in js_entries(diff) {
        if key == "u" || key == "i" {
            for (field, set) in js_entries(&record_of(Some(value))) {
                into.set.insert(format!("{prefix}{field}"), set.clone());
            }
        } else if key == "d" {
            into.unset
                .extend(js_entries(&record_of(Some(value))).into_iter().map(|(field, _)| format!("{prefix}{field}")));
        } else if key == "l" {
            let mut path = prefix.chars();
            path.next_back();
            into.truncated.push(format!(
                "{} to {}",
                path.as_str(),
                js_number_text(number_in(Some(value)).unwrap_or(0.0))
            ));
        } else if is_array_update(key) {
            into.set.insert(format!("{prefix}{}", after_first(key)), value.clone());
        } else if key.starts_with('s') {
            walk_diff(&record_of(Some(value)), &format!("{prefix}{}.", after_first(key)), into);
        }
    }
}

/// The changes of an update's `o`; `None` for a replacement.
#[must_use]
pub fn update_changes(o: &JsonObject) -> Option<UpdateChanges> {
    let mut into = UpdateChanges::default();
    // `typeof o.diff === 'object'`: an array is one too, and reads as no change.
    if let Some(diff @ (Json::Object(_) | Json::Array(_))) = o.get("diff") {
        walk_diff(&record_of(Some(diff)), "", &mut into);
    } else if o.contains_key("$set") || o.contains_key("$unset") {
        for (field, value) in js_entries(&record_of(o.get("$set"))) {
            into.set.insert(field.clone(), value.clone());
        }
        into.unset.extend(js_entries(&record_of(o.get("$unset"))).into_iter().map(|(field, _)| field.clone()));
    } else {
        return None;
    }
    Some(into)
}

fn namespace_of(ns: Option<&Json>) -> String {
    let record = record_of(ns);
    [text_in(record.get("db")), text_in(record.get("coll"))].into_iter().flatten().collect::<Vec<_>>().join(".")
}

/// `String(value)`, `undefined` for a value missing.
fn string_of(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), js_to_string)
}

fn update_description_lines(description: &JsonObject) -> Vec<String> {
    let set = record_of(description.get("updatedFields"));
    let removed: Vec<String> = list_of(description.get("removedFields")).iter().map(js_to_string).collect();
    let truncated: Vec<JsonObject> =
        list_of(description.get("truncatedArrays")).iter().map(|each| record_of(Some(each))).collect();
    let mut lines = vec![];
    if !set.is_empty() {
        lines.push(format!("  set: {}", clipped(Some(&Json::Object(set)), None)));
    }
    if !removed.is_empty() {
        lines.push(format!("  unset: {}", removed.join(", ")));
    }
    if !truncated.is_empty() {
        let arrays: Vec<String> = truncated
            .iter()
            .map(|each| {
                format!(
                    "{} to {}",
                    string_of(each.get("field")),
                    js_number_text(number_in(each.get("newSize")).unwrap_or(0.0))
                )
            })
            .collect();
        lines.push(format!("  truncated: {}", arrays.join(", ")));
    }
    lines
}

/// One event of a change stream: time, operation, namespace, `_id`, then what changed.
///
/// # Errors
/// When `Date` cannot hold its time.
pub fn event_text(change: &JsonObject) -> Result<String, Failure> {
    let op = text_in(change.get("operationType")).unwrap_or("?");
    let key = record_of(change.get("documentKey"));
    let id = key.get("_id").map_or_else(String::new, |id| format!(" _id: {}", clipped(Some(id), Some(200))));
    let mut lines = vec![format!(
        "{} {op} {}{id}",
        time_of(change.get("wallTime"), change.get("clusterTime"))?,
        namespace_of(change.get("ns"))
    )];
    if let Some(description) = change.get("updateDescription") {
        lines.extend(update_description_lines(&record_of(Some(description))));
    }
    if let Some(to) = change.get("to") {
        lines.push(format!("  to: {}", namespace_of(Some(to))));
    }
    if let Some(description) = change.get("operationDescription") {
        lines.push(format!("  description: {}", clipped(Some(description), None)));
    }
    if let Some(before) = change.get("fullDocumentBeforeChange").filter(|before| !before.is_null()) {
        lines.push(format!("  before: {}", clipped(Some(before), None)));
    }
    match change.get("fullDocument") {
        Some(Json::Null) if op == "update" => lines.push("  after: (the document no longer exists)".to_owned()),
        Some(Json::Null) | None => {}
        Some(document) => {
            lines.push(format!(
                "  {}: {}",
                if op == "update" { "after" } else { "document" },
                clipped(Some(document), None)
            ));
        }
    }
    Ok(lines.join("\n"))
}

/// How a change stream was started: after a resume token, or from a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct WatchHow {
    /// After a resume token.
    pub resumed: bool,
    /// From `since`.
    pub since: bool,
}

/// Characters as a regular expression with `iu` compares them: either case, `ſ` as `s` and `K` as `k`.
fn folded_text(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            'ſ' => 's',
            '\u{212A}' => 'k',
            _ => character.to_ascii_lowercase(),
        })
        .collect()
}

/// `/history.*lost/iu`: `history`, then `lost` further on the same line.
fn history_lost(folded: &str) -> bool {
    folded.split(['\n', '\r', '\u{2028}', '\u{2029}']).any(|line| {
        line.find("history")
            .is_some_and(|at| line.get(at + "history".len()..).is_some_and(|rest| rest.contains("lost")))
    })
}

/// The sentence of a change stream that failed, for the model to act on.
#[must_use]
pub fn watch_problem(reply: &Json, name: &str, how: WatchHow) -> String {
    let text = failed_reply(reply).map_or_else(|| js_to_string(reply), |failure| failure.message);
    let code = code_of(reply);
    let folded = folded_text(&text);
    if code == Some(40573.0) || folded.contains("only supported on replica sets") {
        return format!(
            "Change streams need a replica set or a sharded cluster: {name} is a standalone server. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)"
        );
    }
    if code == Some(286.0)
        || code == Some(280.0)
        || folded.contains("no longer be in the oplog")
        || history_lost(&folded)
    {
        let start = if how.resumed {
            "The resume token is"
        } else if how.since {
            "since is"
        } else {
            "The starting point is"
        };
        let again = if how.resumed { "resumeAfter" } else { "since" };
        return format!(
            "{start} older than the oplog: those changes are no longer there. Call again without {again} to watch from now on (write_history shows what the oplog still has). ({text})"
        );
    }
    if not_authorized(reply) {
        return format!(
            "Not authorized to open a change stream on {name}: it needs the changeStream and find actions on the watched collections (e.g. the read role on the database; readAnyDatabase for the whole deployment). ({text})"
        );
    }
    if how.resumed && code.is_some() {
        return format!(
            "Invalid resume token: the change stream could not start after it. Pass the token exactly as watch_changes returned it. ({text})"
        );
    }
    format!("The change stream failed: {text}")
}

/// The sentence of an oplog that cannot be read for want of a role.
#[must_use]
pub fn oplog_auth_sentence(name: &str) -> String {
    format!(
        "Not authorized to read the oplog of {name}: reading local.oplog.rs needs a role such as clusterMonitor or readAnyDatabase (or read on the local database). Atlas shared tiers (M0, Flex) don't allow it at all; watch_changes may still work."
    )
}

/// A text with the characters of regular expressions escaped: `/[.*+?^${}()|[\]\\]/gu` as `\$&`.
fn escaped(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for character in text.chars() {
        if ".*+?^${}()|[]\\".contains(character) {
            written.push('\\');
        }
        written.push(character);
    }
    written
}

/// Where the writes of [`writes_filter`] are: a database, a collection of it, one document of it (by `_id`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WritesWhere {
    /// The database.
    pub database: Option<String>,
    /// The collection.
    pub collection: Option<String>,
    /// The `_id` of the document.
    pub id: Option<Json>,
}

/// The oplog filter of the writes (`codes`: i, u, d, c) to a database, a collection or one document of it (by `_id`,
/// in `o._id` or `o2._id`): the entries themselves, or the `applyOps` of a transaction containing them.
#[must_use]
pub fn writes_filter(codes: &[&str], place: &WritesWhere) -> Json {
    let WritesWhere { database, collection, id } = place;
    let namespace: Option<Json> = match (database, collection) {
        (Some(database), Some(collection)) => Some(Json::from(format!("{database}.{collection}"))),
        (None, _) => None,
        (Some(database), None) => Some(json!({ "$regex": format!("^{}\\.", escaped(database)) })),
    };
    let mut op = JsonObject::new();
    if let Some(namespace) = namespace {
        let ns = if collection.is_some() && codes.contains(&"c") {
            json!({ "$in": [namespace, format!("{}.$cmd", database.as_deref().unwrap_or_default())] })
        } else {
            namespace
        };
        op.insert("ns".to_owned(), ns);
    }
    if let Some(id) = id {
        op.insert("$or".to_owned(), json!([{ "o._id": id }, { "o2._id": id }]));
    }
    let with_op = |first: JsonObject| {
        let mut object = first;
        object.extend(op.clone());
        Json::Object(object)
    };
    let codes: Vec<Json> = codes.iter().map(|code| Json::from(*code)).collect();
    let mut entry = JsonObject::new();
    entry.insert("op".to_owned(), json!({ "$in": codes.clone() }));
    let mut applied = JsonObject::new();
    applied.insert("op".to_owned(), json!({ "$in": codes }));
    let mut transaction = JsonObject::new();
    transaction.insert("op".to_owned(), json!("c"));
    transaction.insert("o.applyOps".to_owned(), json!({ "$elemMatch": with_op(applied) }));
    json!({ "$or": [with_op(entry), Json::Object(transaction)] })
}

/// `3.2 h`, `45 min`, `12.0 days`, `30 s` between two times in milliseconds.
#[must_use]
pub fn span_text(from: f64, to: f64) -> String {
    let seconds = ((to - from) / 1000.0).max(0.0);
    if seconds < 120.0 {
        return format!("{} s", js_number_text(math_round(seconds)));
    }
    if seconds < 3600.0 {
        return format!("{} min", js_number_text(math_round(seconds / 60.0)));
    }
    if seconds < 3.0 * 86_400.0 {
        format!("{} h", to_fixed(seconds / 3600.0, 1))
    } else {
        format!("{} days", to_fixed(seconds / 86_400.0, 1))
    }
}

fn op_word(op: &str) -> &str {
    match op {
        "i" => "insert",
        "u" => "update",
        "d" => "delete",
        "c" => "command",
        "n" => "noop",
        other => other,
    }
}

fn update_lines(o: &JsonObject, sub: &str) -> Vec<String> {
    let Some(change) = update_changes(o) else {
        return vec![format!("{sub}replaced with: {}", clipped(Some(&Json::Object(o.clone())), None))];
    };
    let mut lines = vec![];
    if !change.set.is_empty() {
        lines.push(format!("{sub}set: {}", clipped(Some(&Json::Object(change.set)), None)));
    }
    if !change.unset.is_empty() {
        lines.push(format!("{sub}unset: {}", change.unset.join(", ")));
    }
    if !change.truncated.is_empty() {
        lines.push(format!("{sub}truncated: {}", change.truncated.join(", ")));
    }
    if lines.is_empty() { vec![format!("{sub}no change")] } else { lines }
}

/// One operation of the oplog: time, operation, namespace, `_id`, then the document, the change or the command.
///
/// # Errors
/// When `Date` cannot hold its time.
pub fn oplog_row_text(entry: &JsonObject, in_transaction: bool) -> Result<String, Failure> {
    let op = text_in(entry.get("op")).unwrap_or("?");
    let o = record_of(entry.get("o"));
    let o2 = record_of(entry.get("o2"));
    let id = match op {
        "u" => o2.get("_id"),
        "c" => None,
        _ => o.get("_id"),
    };
    let indent = if in_transaction { "  " } else { "" };
    let time =
        if in_transaction { String::new() } else { format!("{} ", time_of(entry.get("wall"), entry.get("ts"))?) };
    let sub = format!("{indent}  ");
    let id = id.map_or_else(String::new, |id| format!(" _id: {}", clipped(Some(id), Some(200))));
    let head = format!("{indent}{time}{} {}{id}", op_word(op), text_in(entry.get("ns")).unwrap_or_default());
    let o_json = Json::Object(o.clone());
    let body = match op {
        "i" => vec![format!("{sub}document: {}", clipped(Some(&o_json), None))],
        "u" => update_lines(&o, &sub),
        "c" => vec![format!("{sub}{}", clipped(Some(&o_json), None))],
        _ => vec![],
    };
    let mut lines = vec![head];
    lines.extend(body);
    Ok(lines.join("\n"))
}

/// The heading of the operations of one `applyOps` entry: a transaction, or a batched write.
#[must_use]
pub fn transaction_heading(entry: &JsonObject) -> String {
    let lsid = record_of(entry.get("lsid"));
    let previous = record_of(entry.get("prevOpTime"));
    let partial = entry.get("partialTxn") == Some(&Json::Bool(true))
        || timestamp_seconds(previous.get("ts")).unwrap_or(0.0) > 0.0;
    let transaction = entry.contains_key("txnNumber") || entry.contains_key("lsid");
    let mut parts =
        vec![if transaction { "transaction" } else { "batched write (one command applied as applyOps)" }.to_owned()];
    if let Some(id) = lsid.get("id") {
        parts.push(format!("lsid {}", shell_text(Some(id))));
    }
    if let Some(number) = entry.get("txnNumber") {
        parts.push(format!("txnNumber {}", shell_text(Some(number))));
    }
    if partial {
        parts.push("part of a larger transaction".to_owned());
    }
    parts.join(", ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_debugging_tools {
        use super::super::*;

        #[test]
        fn writes_a_span_of_the_oplog_window() {
            assert_eq!(span_text(0.0, 11_520_000.0), "3.2 h");
            assert_eq!(span_text(0.0, 45_000.0), "45 s");
        }
    }
}
