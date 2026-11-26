//! Ported from `src/features/mcp/tool/advice.ts`
//! The text of `index_advice` (`mcp.performance-tools`). The main process answers the app action `advisor.analyze`
//! `{ connection, database, collection? }` with an [`AdvisorReply`]: it reads the indexes, their uses, their sizes
//! and the slow operations as the Index advisor does (`advisor.read-indexes`, `advisor.read-slow-operations`), and
//! `advice-reply.ts` puts the advice (`advisor.analyze`) in this shape; this writes it.

use super::changes::iso_text;
use super::explain::{create_index_command, locale_text};
use super::mongo::shell_text;
use super::units::size_text;
use crate::mcp::output_limits::counted;
use datardo_shared::feature::Failure;
use datardo_shared::js::{is_js_space, math_round, serialize_opt_js_number};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};

/// An index as the advice names it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct AdvisedIndex {
    /// Its name.
    pub name: String,
    /// Its keys.
    pub key: JsonObject,
    /// Its size.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub bytes: Option<f64>,
    /// Its uses.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub ops: Option<f64>,
    /// When its statistics started, in milliseconds.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub since: Option<f64>,
}

/// A query shape an index to create serves.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServedShape {
    /// The kind of the operation.
    pub kind: String,
    /// Its shape.
    pub shape: String,
    /// The operations of the shape.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// Their average time.
    #[serde(serialize_with = "serialize_js_number")]
    pub avg_ms: f64,
    /// Their longest time.
    #[serde(serialize_with = "serialize_js_number")]
    pub max_ms: f64,
    /// The documents they examined.
    #[serde(serialize_with = "serialize_js_number")]
    pub docs_examined: f64,
    /// The documents they returned.
    #[serde(serialize_with = "serialize_js_number")]
    pub nreturned: f64,
    /// Whether one read the whole collection.
    pub collscan: bool,
    /// Whether one sorted in memory.
    pub sort_stage: bool,
}

/// One piece of advice.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Advice {
    /// An index to create.
    Create {
        /// Its database.
        database: String,
        /// Its collection.
        collection: String,
        /// Its keys, `1` or `-1` each.
        keys: JsonObject,
        /// The shapes it serves.
        queries: Vec<ServedShape>,
        /// The operations it serves.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
        /// Their time in total.
        #[serde(serialize_with = "serialize_js_number")]
        total_ms: f64,
    },
    /// An index another serves.
    Redundant {
        /// Its database.
        database: String,
        /// Its collection.
        collection: String,
        /// The index.
        index: AdvisedIndex,
        /// The index that serves its queries.
        by: AdvisedIndex,
    },
    /// An index no query used.
    Unused {
        /// Its database.
        database: String,
        /// Its collection.
        collection: String,
        /// The index.
        index: AdvisedIndex,
    },
    /// A hidden index.
    Hidden {
        /// Its database.
        database: String,
        /// Its collection.
        collection: String,
        /// The index.
        index: AdvisedIndex,
    },
}

impl Advice {
    /// Its database and its collection.
    fn place(&self) -> (&str, &str) {
        match self {
            Self::Create { database, collection, .. }
            | Self::Redundant { database, collection, .. }
            | Self::Unused { database, collection, .. }
            | Self::Hidden { database, collection, .. } => (database, collection),
        }
    }
}

/// Where the slow operations were read, or why they could not be.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AdvisorOperations {
    /// They were read.
    Read {
        /// How many.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
        /// `profiler` or `log`.
        source: OperationsSource,
        /// Since when.
        #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
        since: Option<f64>,
    },
    /// They could not be.
    Error {
        /// Why.
        error: String,
    },
}

/// Where the slow operations were read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum OperationsSource {
    Profiler,
    Log,
}

/// The reply of `advisor.analyze`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorReply {
    /// The collections read.
    #[serde(serialize_with = "serialize_js_number")]
    pub collections: f64,
    /// Their indexes.
    #[serde(serialize_with = "serialize_js_number")]
    pub indexes: f64,
    /// The bytes of their indexes.
    #[serde(serialize_with = "serialize_js_number")]
    pub index_bytes: f64,
    /// Where the slow operations were read, or why they could not be.
    pub operations: AdvisorOperations,
    /// The sentences of the reading: the profiler off, `$indexStats` refused, collections not read.
    pub notes: Vec<String>,
    /// The advice.
    pub advice: Vec<Advice>,
    /// Indexes not used yet whose statistics started less than 24 hours ago.
    #[serde(serialize_with = "serialize_js_number")]
    pub too_recent: f64,
}

fn ms(value: f64) -> String {
    format!("{} ms", locale_text(math_round(value)))
}

fn since_text(since: Option<f64>) -> Result<String, Failure> {
    since.map_or_else(|| Ok(String::new()), |since| Ok(format!(" since {}", iso_text(since)?)))
}

fn key_text(key: &JsonObject) -> String {
    shell_text(Some(&Json::Object(key.clone())))
}

fn index_label(index: &AdvisedIndex) -> Result<String, Failure> {
    let mut extra = vec![];
    if let Some(bytes) = index.bytes {
        extra.push(size_text(bytes));
    }
    if let Some(ops) = index.ops {
        extra.push(format!("{}{}", counted(ops, "use", None), since_text(index.since)?));
    }
    let extra = if extra.is_empty() { String::new() } else { format!(" ({})", extra.join(", ")) };
    Ok(format!("{} {}{extra}", index.name, key_text(&index.key)))
}

fn shape_line(query: &ServedShape) -> String {
    let mut flags = vec![];
    if query.collscan {
        flags.push("COLLSCAN");
    }
    if query.sort_stage {
        flags.push("in-memory sort");
    }
    let flags = if flags.is_empty() { String::new() } else { format!(", {}", flags.join(", ")) };
    let head = format!("   - {} {}", query.kind, query.shape);
    format!(
        "{}: {}, avg {}, max {}, {} examined for {} returned{flags}",
        head.trim_end_matches(is_js_space),
        counted(query.count, "operation", None),
        ms(query.avg_ms),
        ms(query.max_ms),
        counted(query.docs_examined, "document", None),
        locale_text(query.nreturned)
    )
}

#[allow(clippy::cast_precision_loss)]
fn create_lines(advice: &[&Advice]) -> Vec<String> {
    if advice.is_empty() {
        return vec![];
    }
    let mut lines = vec![
        String::new(),
        "Indexes to create (for the slow operations; equality fields, then the sort, then range fields):".to_owned(),
    ];
    for (index, each) in advice.iter().enumerate() {
        let Advice::Create { database, collection, keys, queries, count, total_ms } = each else {
            continue;
        };
        lines.push(format!(
            "{}. {database}.{collection} {}: serves {}, {}, {} in total",
            index + 1,
            key_text(keys),
            counted(queries.len() as f64, "query shape", None),
            counted(*count, "operation", None),
            ms(*total_ms)
        ));
        lines.push(format!("   {}", create_index_command(collection, keys)));
        lines.extend(queries.iter().map(shape_line));
    }
    lines
}

fn list_lines(
    title: &str,
    advice: &[&Advice],
    line: impl Fn(&Advice) -> Result<String, Failure>,
) -> Result<Vec<String>, Failure> {
    if advice.is_empty() {
        return Ok(vec![]);
    }
    let mut lines = vec![String::new(), title.to_owned()];
    for each in advice {
        lines.push(line(each)?);
    }
    Ok(lines)
}

fn where_of(each: &Advice) -> String {
    let (database, collection) = each.place();
    format!("- {database}.{collection}")
}

/// The advice as text; empty when there is none.
///
/// # Errors
/// When `Date` cannot hold the time an index's statistics started.
pub fn advice_lines(advice: &[Advice], too_recent: f64) -> Result<Vec<String>, Failure> {
    let of = |test: fn(&Advice) -> bool| advice.iter().filter(|each| test(each)).collect::<Vec<_>>();
    let mut lines = create_lines(&of(|each| matches!(each, Advice::Create { .. })));
    lines.extend(list_lines(
        "Redundant indexes (another index starts with the same keys and serves the same queries; dropping one saves writes and memory):",
        &of(|each| matches!(each, Advice::Redundant { .. })),
        |each| match each {
            Advice::Redundant { index, by, .. } => {
                Ok(format!("{} {}: served by {} {}", where_of(each), index_label(index)?, by.name, key_text(&by.key)))
            }
            _ => Ok(String::new()),
        },
    )?);
    lines.extend(list_lines(
        "Unused indexes (no query used them since their statistics started; check periodic jobs and other members before dropping):",
        &of(|each| matches!(each, Advice::Unused { .. })),
        |each| match each {
            Advice::Unused { index, .. } => Ok(format!("{} {}", where_of(each), index_label(index)?)),
            _ => Ok(String::new()),
        },
    )?);
    lines.extend(list_lines(
        "Hidden indexes (kept up to date but not used by queries: unhide or drop them):",
        &of(|each| matches!(each, Advice::Hidden { .. })),
        |each| match each {
            Advice::Hidden { index, .. } => Ok(format!("{} {}", where_of(each), index_label(index)?)),
            _ => Ok(String::new()),
        },
    )?);
    if too_recent > 0.0 {
        lines.push(String::new());
        lines.push(format!(
            "{} not used yet, whose statistics started less than 24 hours ago (a new index or a server restart): too early to call them unused.",
            counted(too_recent, "index", Some("indexes"))
        ));
    }
    Ok(lines)
}

/// The text of `index_advice`.
///
/// # Errors
/// When `Date` cannot hold a time of the reply.
pub fn advice_text(scope: &str, reply: &AdvisorReply) -> Result<String, Failure> {
    let read = match &reply.operations {
        AdvisorOperations::Error { error } => format!("Slow operations not read: {error}"),
        AdvisorOperations::Read { count, source, since } => format!(
            "Slow operations read: {} on these collections from {}{}.",
            counted(*count, "operation", None),
            match source {
                OperationsSource::Profiler => "the profiler",
                OperationsSource::Log => "the server log",
            },
            since_text(*since)?
        ),
    };
    let body = advice_lines(&reply.advice, reply.too_recent)?;
    let mut lines = vec![
        format!(
            "Index advice for {scope}: {}, {}, {} of indexes.",
            counted(reply.collections, "collection", None),
            counted(reply.indexes, "index", Some("indexes")),
            size_text(reply.index_bytes)
        ),
        read,
    ];
    lines.extend(reply.notes.iter().cloned());
    if body.is_empty() {
        lines.push(String::new());
        lines.push("No advice: no missing, redundant, unused or hidden index found.".to_owned());
    } else {
        lines.extend(body);
    }
    Ok(lines.join("\n"))
}
