//! Ported from `src/features/mcp/tool/operations.ts`
//! The text of `current_operations` and `collection_stats` (`mcp.performance-tools`): an entry of `currentOp`, and the
//! sizes and uses of a collection's indexes. With `datardo.mcp.readData` off, a command and a partial filter expression
//! are written as their shapes.

use super::changes::iso_text;
use super::explain::locale_text;
use super::mongo::{date_in, list_of, number_in, record_of, shell_text, text_in};
use super::slow_ops::{query_shape, without_noise};
use super::units::size_text;
use crate::mcp::output_limits::{LONGEST_LINE, clipped_line, counted};
use crate::mcp::read_data::definition_text;
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_number_text, json_quoted, math_max, math_round, string_of, to_fixed};
use datardo_shared::json::{Json, JsonObject};
use std::collections::BTreeMap;

/// Whether a number is truthy in JavaScript: given, not 0 and not `NaN`.
fn truthy(value: Option<f64>) -> bool {
    value.is_some_and(|number| number != 0.0 && !number.is_nan())
}

/// A duration in microseconds: `12.3 s`, `450 ms`, `80 µs`.
#[must_use]
pub fn micros_text(micros: Option<f64>) -> String {
    let Some(micros) = micros else {
        return "?".to_owned();
    };
    if micros >= 1e6 {
        return format!("{} s", to_fixed(micros / 1e6, 1));
    }
    if micros >= 1e3 {
        format!("{} ms", js_number_text(math_round(micros / 1e3)))
    } else {
        format!("{} µs", js_number_text(math_round(micros)))
    }
}

/// How long an operation has run, in microseconds.
#[must_use]
pub fn micros_of(op: &JsonObject) -> f64 {
    if let Some(micros) = number_in(op.get("microsecs_running")) {
        return micros;
    }
    number_in(op.get("secs_running")).unwrap_or(0.0) * 1e6
}

/// The command of an operation on one line without its session fields, cut at 300; its shape without `readData`.
#[must_use]
pub fn command_line(command: Option<&Json>, read_data: bool) -> String {
    let Some(command) = command.filter(|command| command.is_object() || command.is_array()) else {
        return String::new();
    };
    let kept = Json::Object(without_noise(Some(command)));
    clipped_line(&if read_data { shell_text(Some(&kept)) } else { query_shape(&kept, false) }, LONGEST_LINE)
}

fn who_line(op: &JsonObject) -> String {
    let users = list_of(op.get("effectiveUsers"))
        .iter()
        .map(|user| {
            let user = record_of(Some(user));
            format!("{}@{}", string_of(user.get("user")), string_of(user.get("db")))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let client = text_in(op.get("client")).or_else(|| text_in(op.get("client_s")));
    let mut parts = vec![client.map_or_else(|| "internal (no client)".to_owned(), |client| format!("client {client}"))];
    if let Some(desc) = text_in(op.get("desc")) {
        parts.push(format!("({desc})"));
    }
    if let Some(app) = text_in(op.get("appName")) {
        parts.push(format!("app {}", json_quoted(app)));
    }
    if !users.is_empty() {
        parts.push(format!("user {users}"));
    }
    parts.join(" ")
}

fn state_parts(op: &JsonObject) -> Vec<String> {
    let locks = record_of(op.get("locks"));
    let progress = record_of(op.get("progress"));
    let total = number_in(progress.get("total"));
    let mut parts = vec![];
    if op.get("waitingForLock") == Some(&Json::Bool(true)) {
        parts.push("WAITING FOR A LOCK".to_owned());
    }
    if !locks.is_empty() {
        parts.push(format!("locks {}", shell_text(Some(&Json::Object(locks)))));
    }
    if let Some(message) = text_in(op.get("msg")) {
        let progress = match total {
            Some(total) if truthy(Some(total)) => format!(
                " ({}/{})",
                js_number_text(number_in(progress.get("done")).unwrap_or(0.0)),
                js_number_text(total)
            ),
            _ => String::new(),
        };
        parts.push(format!("{message}{progress}"));
    }
    if op.get("killPending") == Some(&Json::Bool(true)) {
        parts.push("kill pending".to_owned());
    }
    parts
}

fn transaction_line(op: &JsonObject) -> Result<Vec<String>, Failure> {
    if op.get("transaction").is_none() {
        return Ok(vec![]);
    }
    let transaction = record_of(op.get("transaction"));
    let parameters = record_of(transaction.get("parameters"));
    let mut parts = vec![];
    if let Some(number) = parameters.get("txnNumber") {
        parts.push(format!("txnNumber {}", shell_text(Some(number))));
    }
    if let Some(open) = number_in(transaction.get("timeOpenMicros")) {
        parts.push(format!("open {}", micros_text(Some(open))));
    }
    if let Some(active) = number_in(transaction.get("timeActiveMicros")) {
        parts.push(format!("active {}", micros_text(Some(active))));
    }
    if let Some(expiry) = date_in(transaction.get("expiryTime")) {
        parts.push(format!("expires {}", iso_text(expiry)?));
    }
    Ok(vec![format!("  transaction {}", parts.join(", "))])
}

/// An entry of `currentOp` as text.
///
/// # Errors
/// When `Date` cannot hold the expiry of its transaction.
pub fn operation_text(op: &JsonObject, read_data: bool) -> Result<String, Failure> {
    let mut head = vec![
        format!("opid {}", shell_text(Some(op.get("opid").filter(|id| !id.is_null()).unwrap_or(&Json::Null)))),
        if op.get("active") == Some(&Json::Bool(true)) { "active" } else { "idle" }.to_owned(),
        micros_text(Some(micros_of(op))),
        text_in(op.get("op")).or_else(|| text_in(op.get("type"))).unwrap_or("?").to_owned(),
    ];
    if text_in(op.get("ns")).is_some_and(|ns| !ns.is_empty()) {
        head.push(string_of(op.get("ns")));
    }
    if let Some(plan) = text_in(op.get("planSummary")) {
        head.push(format!("plan {plan}"));
    }
    let command = command_line(op.get("command").filter(|command| !command.is_null()).or(op.get("query")), read_data);
    let state = state_parts(op);
    let mut lines = vec![format!("- {}", head.join(" · "))];
    if !command.is_empty() {
        lines.push(format!("  {command}"));
    }
    lines.push(format!("  {}", who_line(op)));
    if !state.is_empty() {
        lines.push(format!("  {}", state.join(" · ")));
    }
    lines.extend(transaction_line(op)?);
    Ok(lines.join("\n"))
}

/// The uses of an index from `$indexStats`, summed over the hosts and shards.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct IndexUse {
    /// The uses.
    pub ops: f64,
    /// Since when, in milliseconds: the latest start of the hosts' statistics.
    pub since: Option<f64>,
    /// The hosts that gave its statistics.
    pub hosts: f64,
    /// Whether it is being built.
    pub building: bool,
}

/// The uses of each index, by name.
#[must_use]
pub fn index_uses(stats: &[Json]) -> BTreeMap<String, IndexUse> {
    let mut uses: BTreeMap<String, IndexUse> = BTreeMap::new();
    for stat in stats.iter().map(|each| record_of(Some(each))) {
        let name = string_of(stat.get("name"));
        let used = uses.get(&name).copied().unwrap_or_default();
        let accesses = record_of(stat.get("accesses"));
        let since = date_in(accesses.get("since"));
        let latest = match since {
            None => used.since,
            Some(since) => Some(math_max(used.since.unwrap_or(since), since)),
        };
        uses.insert(
            name,
            IndexUse {
                ops: used.ops + number_in(accesses.get("ops")).unwrap_or(0.0),
                hosts: used.hosts + if stat.contains_key("accesses") { 1.0 } else { 0.0 },
                building: used.building || stat.get("building") == Some(&Json::Bool(true)),
                since: latest,
            },
        );
    }
    uses
}

fn sum_of(storage: &[JsonObject], field: &str) -> Option<f64> {
    storage
        .iter()
        .any(|each| each.contains_key(field))
        .then(|| storage.iter().fold(0.0, |total, each| total + number_in(each.get(field)).unwrap_or(0.0)))
}

fn size_or_unknown(bytes: Option<f64>) -> String {
    bytes.map_or_else(|| "?".to_owned(), size_text)
}

fn index_line(
    index: &JsonObject,
    storage: &[JsonObject],
    uses: &BTreeMap<String, IndexUse>,
    read_data: bool,
) -> Result<String, Failure> {
    let name = string_of(index.get("name"));
    let sizes: Vec<f64> =
        storage.iter().filter_map(|each| number_in(record_of(each.get("indexSizes")).get(&name))).collect();
    let used = uses.get(&name);
    let building = storage
        .iter()
        .any(|each| list_of(each.get("indexBuilds")).iter().any(|build| build.as_str() == Some(name.as_str())))
        || used.is_some_and(|used| used.building);
    let mut parts = vec![if sizes.is_empty() {
        "size ?".to_owned()
    } else {
        size_text(sizes.iter().fold(0.0, |sum, each| sum + each))
    }];
    if let Some(used) = used.filter(|used| used.hosts != 0.0) {
        let since = match used.since {
            None => String::new(),
            Some(since) => format!(" since {}", iso_text(since)?),
        };
        let hosts =
            if used.hosts > 1.0 { format!(" (sum over {} hosts)", js_number_text(used.hosts)) } else { String::new() };
        parts.push(format!("{}{since}{hosts}", counted(used.ops, "use", None)));
    }
    if index.get("unique") == Some(&Json::Bool(true)) {
        parts.push("unique".to_owned());
    }
    if index.get("sparse") == Some(&Json::Bool(true)) {
        parts.push("sparse".to_owned());
    }
    if let Some(ttl) = number_in(index.get("expireAfterSeconds")) {
        parts.push(format!("TTL {}s", js_number_text(ttl)));
    }
    if let Some(partial) = index.get("partialFilterExpression") {
        parts.push(format!("partial {}", definition_text(partial, read_data)));
    }
    if index.get("hidden") == Some(&Json::Bool(true)) {
        parts.push("hidden".to_owned());
    }
    if building {
        parts.push("BUILDING".to_owned());
    }
    let key = index.get("key").filter(|key| !key.is_null()).cloned().unwrap_or_else(|| Json::Object(JsonObject::new()));
    Ok(format!("- {name} {}: {}", shell_text(Some(&key)), parts.join(", ")))
}

/// What `collection_stats` read: `$collStats` (one per shard), `listIndexes` and `$indexStats`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StatsRead {
    /// The `storageStats` of each shard.
    pub storage: Vec<JsonObject>,
    /// The indexes.
    pub indexes: Vec<JsonObject>,
    /// The entries of `$indexStats`.
    pub stats: Vec<Json>,
}

/// The text of `collection_stats`, from `$collStats` (one per shard), `listIndexes` and `$indexStats`; without
/// `readData` a partial filter expression is given as its shape.
///
/// # Errors
/// When `Date` cannot hold the time an index's statistics started.
#[allow(clippy::cast_precision_loss)]
pub fn stats_text(name: &str, timeseries: bool, read: &StatsRead, read_data: bool) -> Result<String, Failure> {
    let StatsRead { storage, indexes, stats } = read;
    let uses = index_uses(stats);
    let documents = sum_of(storage, "count");
    let size = sum_of(storage, "size");
    let on_disk = sum_of(storage, "storageSize");
    let free = sum_of(storage, "freeStorageSize");
    let index_size = sum_of(storage, "totalIndexSize");
    let empty = JsonObject::new();
    let first = storage.first().unwrap_or(&empty);
    let max_size = number_in(first.get("maxSize"));
    let most = number_in(first.get("max"));
    let average = match documents {
        Some(documents) if truthy(Some(documents)) => size_text(math_round(size.unwrap_or(0.0) / documents)),
        _ => "–".to_owned(),
    };
    let compression = match (size, on_disk) {
        (Some(size), Some(on_disk)) if truthy(Some(size)) && truthy(Some(on_disk)) => {
            format!(", {}x compression", to_fixed(size / on_disk, 1))
        }
        _ => String::new(),
    };
    let capped = if first.get("capped") == Some(&Json::Bool(true)) {
        let max_size = match max_size {
            Some(bytes) if truthy(Some(bytes)) => format!(", max {}", size_text(bytes)),
            _ => String::new(),
        };
        let most = match most {
            Some(count) if truthy(Some(count)) => format!(", max {}", counted(count, "document", None)),
            _ => String::new(),
        };
        format!("yes{max_size}{most}")
    } else {
        "no".to_owned()
    };
    let share = match (size, index_size) {
        (Some(size), Some(index_size)) if truthy(Some(size)) && truthy(Some(index_size)) => {
            format!(" ({}% of the data size)", js_number_text(math_round((index_size / size) * 100.0)))
        }
        _ => String::new(),
    };
    let mut lines = vec![
        format!(
            "{name}{}{}:",
            if timeseries { " (time series collection)" } else { "" },
            if storage.len() > 1 {
                format!(" on {}", counted(storage.len() as f64, "shard", None))
            } else {
                String::new()
            }
        ),
        format!("- documents: {}", documents.map_or_else(|| "?".to_owned(), locale_text)),
        format!("- data size: {} (uncompressed), average document {average}", size_or_unknown(size)),
        format!(
            "- storage size: {} on disk{compression}{}",
            size_or_unknown(on_disk),
            free.map_or_else(String::new, |free| format!(", of which {} free and reusable", size_text(free)))
        ),
        format!("- capped: {capped}"),
        format!("- indexes: {}, total size {}{share}", indexes.len(), size_or_unknown(index_size)),
        String::new(),
        "Indexes:".to_owned(),
    ];
    for index in indexes {
        lines.push(index_line(index, storage, &uses, read_data)?);
    }
    Ok(lines.join("\n"))
}
