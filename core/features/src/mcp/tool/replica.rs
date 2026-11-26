//! Ported from `src/features/mcp/tool/replica.ts`
//! The text of `replica_set_status` (`mcp.deployment-tools`): each member from `replSetGetStatus` and
//! `replSetGetConfig`, and the oplog window and size from the first and last entries of `local.oplog.rs` and its
//! `$collStats`. Hosts and replica set names only, never a connection string.

use super::changes::{iso_text, time_of, timestamp_seconds};
use super::mongo::{date_in, list_of, number_in, record_of, shell_text, text_in};
use super::server_status::{count_text, percent_text};
use super::units::{short_duration, size_text};
use crate::mcp::output_limits::counted;
use datardo_shared::feature::Failure;
use datardo_shared::js::{js_number_text, json_quoted, math_max, math_round, string_of, to_fixed};
use datardo_shared::json::{Json, JsonObject};

fn seconds(value: f64) -> String {
    if value < 10.0 { to_fixed(value, 1) } else { js_number_text(math_round(value)) }
}

fn config_of(config: &[JsonObject], name: &str) -> JsonObject {
    config.iter().find(|each| each.get("host").and_then(Json::as_str) == Some(name)).cloned().unwrap_or_default()
}

fn member_parts(member: &JsonObject, config: &JsonObject, primary_at: Option<f64>) -> Result<Vec<String>, Failure> {
    let state = text_in(member.get("stateStr")).unwrap_or("?");
    let applied = date_in(member.get("optimeDate"));
    let delay =
        number_in(config.get("secondaryDelaySecs").filter(|delay| !delay.is_null()).or(config.get("slaveDelay")));
    let message = text_in(member.get("lastHeartbeatMessage")).or_else(|| text_in(member.get("infoMessage")));
    let lag = match (applied, primary_at) {
        (Some(applied), Some(primary_at)) => Some((primary_at - applied) / 1000.0),
        _ => None,
    };
    let mut parts = vec![];
    if number_in(member.get("health")) == Some(0.0) {
        parts.push("NOT REACHABLE".to_owned());
    }
    if let Some(uptime) = number_in(member.get("uptime")) {
        parts.push(format!("up {}", short_duration(uptime)));
    }
    if let Some(applied) = applied {
        parts.push(format!("last applied {}", iso_text(applied)?));
    }
    if let Some(lag) = lag.filter(|_| state != "PRIMARY") {
        parts.push(format!("lag {} s behind the primary", seconds(lag)));
    }
    if let Some(heartbeat) = date_in(member.get("lastHeartbeat")) {
        parts.push(format!("last heartbeat {}", iso_text(heartbeat)?));
    }
    if let Some(ping) = number_in(member.get("pingMs")) {
        parts.push(format!("ping {} ms", js_number_text(ping)));
    }
    if let Some(sync) = text_in(member.get("syncSourceHost")).filter(|sync| !sync.is_empty()) {
        parts.push(format!("syncs from {sync}"));
    }
    if let Some(priority) = number_in(config.get("priority")) {
        parts.push(format!("priority {}", js_number_text(priority)));
    }
    #[allow(clippy::float_cmp)]
    if let Some(votes) = number_in(config.get("votes")) {
        parts.push(format!("{} vote{}", js_number_text(votes), if votes == 1.0 { "" } else { "s" }));
    }
    if config.get("hidden") == Some(&Json::Bool(true)) {
        parts.push("hidden".to_owned());
    }
    if config.get("arbiterOnly") == Some(&Json::Bool(true)) && state != "ARBITER" {
        parts.push("arbiter".to_owned());
    }
    if let Some(delay) = delay.filter(|delay| *delay != 0.0 && !delay.is_nan()) {
        parts.push(format!("delayed {} s", js_number_text(delay)));
    }
    if config.get("buildIndexes") == Some(&Json::Bool(false)) {
        parts.push("builds no indexes".to_owned());
    }
    if let Some(tags) = config.get("tags").filter(|tags| !record_of(Some(tags)).is_empty()) {
        parts.push(format!("tags {}", shell_text(Some(tags))));
    }
    if let Some(message) = message.filter(|message| !message.is_empty()) {
        parts.push(json_quoted(message));
    }
    Ok(parts)
}

/// The members as lines, from `replSetGetStatus` and, when it could be read, `replSetGetConfig`.
///
/// # Errors
/// When `Date` cannot hold a time of a member.
pub fn member_lines(status: &JsonObject, config: Option<&JsonObject>) -> Result<Vec<String>, Failure> {
    let members: Vec<JsonObject> = list_of(status.get("members")).iter().map(|each| record_of(Some(each))).collect();
    let configured: Vec<JsonObject> =
        list_of(config.and_then(|config| config.get("members"))).iter().map(|each| record_of(Some(each))).collect();
    let primary = members.iter().find(|each| each.get("stateStr").and_then(Json::as_str) == Some("PRIMARY"));
    let primary_at = date_in(primary.and_then(|primary| primary.get("optimeDate")));
    members
        .iter()
        .map(|member| {
            let name = text_in(member.get("name")).unwrap_or("?");
            let parts = member_parts(member, &config_of(&configured, name), primary_at)?;
            Ok(format!(
                "- {name} {}{}{}",
                text_in(member.get("stateStr")).unwrap_or("?"),
                if member.get("self") == Some(&Json::Bool(true)) { " (connected)" } else { "" },
                if parts.is_empty() { String::new() } else { format!(": {}", parts.join(", ")) }
            ))
        })
        .collect()
}

/// The members from `hello` alone: their names and which one is the primary.
#[must_use]
pub fn hello_member_lines(hello: &JsonObject) -> Vec<String> {
    let primary = text_in(hello.get("primary"));
    let me = text_in(hello.get("me"));
    let arbiters = list_of(hello.get("arbiters"));
    list_of(hello.get("hosts"))
        .iter()
        .chain(list_of(hello.get("passives")))
        .chain(arbiters)
        .map(|each| {
            let name = string_of(Some(each));
            let state = if Some(name.as_str()) == primary {
                "PRIMARY"
            } else if arbiters.iter().any(|arbiter| arbiter.as_str() == Some(name.as_str())) {
                "ARBITER"
            } else {
                "SECONDARY"
            };
            format!("- {name} {state}{}", if Some(name.as_str()) == me { " (connected)" } else { "" })
        })
        .collect()
}

/// `Settings: election timeout 10,000 ms, heartbeat every 2,000 ms, chaining allowed, protocol version 1.`
#[must_use]
pub fn settings_line(config: Option<&JsonObject>) -> Vec<String> {
    let settings = record_of(config.and_then(|config| config.get("settings")));
    let mut parts = vec![];
    if settings.contains_key("electionTimeoutMillis") {
        parts.push(format!("election timeout {} ms", count_text(settings.get("electionTimeoutMillis"))));
    }
    if settings.contains_key("heartbeatIntervalMillis") {
        parts.push(format!("heartbeat every {} ms", count_text(settings.get("heartbeatIntervalMillis"))));
    }
    if let Some(Json::Bool(chaining)) = settings.get("chainingAllowed") {
        parts.push(format!("chaining {}", if *chaining { "allowed" } else { "not allowed" }));
    }
    if let Some(version) = config.and_then(|config| config.get("protocolVersion")) {
        parts.push(format!("protocol version {}", count_text(Some(version))));
    }
    if parts.is_empty() { vec![] } else { vec![format!("Settings: {}.", parts.join(", "))] }
}

/// The oplog window and size: `Oplog: first entry …, last entry …: a window of 3.20 hours (…). 1.2 GB used of …`.
///
/// # Errors
/// When `Date` cannot hold the time of an entry.
pub fn oplog_line(stats: &Json, first: &Json, last: &Json) -> Result<String, Failure> {
    let one = record_of(list_of(Some(first)).first());
    let other = record_of(list_of(Some(last)).first());
    if !one.contains_key("ts") || !other.contains_key("ts") {
        return Ok("Oplog: empty.".to_owned());
    }
    let storage = record_of(record_of(list_of(Some(stats)).first()).get("storageStats"));
    let span = math_max(
        0.0,
        timestamp_seconds(other.get("ts")).unwrap_or(0.0) - timestamp_seconds(one.get("ts")).unwrap_or(0.0),
    );
    let size = number_in(storage.get("size"));
    let most = number_in(storage.get("maxSize"));
    let entries = number_in(storage.get("count")).unwrap_or(0.0);
    let configured = match most {
        Some(most) if most != 0.0 && !most.is_nan() => {
            format!(" of {} configured ({})", size_text(most), percent_text(size.unwrap_or(0.0), most))
        }
        _ => String::new(),
    };
    Ok(format!(
        "Oplog: first entry {}, last entry {}: a window of {} hours (a member that falls further behind needs a full resync). {} used{configured}, {}.",
        time_of(one.get("wall"), one.get("ts"))?,
        time_of(other.get("wall"), other.get("ts"))?,
        to_fixed(span / 3600.0, if span < 36_000.0 { 2 } else { 1 }),
        size.map_or_else(|| "?".to_owned(), size_text),
        counted(entries, "entry", Some("entries"))
    ))
}
