//! Ported from `src/features/server/read-info.ts`
//! Feature: server.read-info
//!
//! What the server reports about itself (`INFO`, or `INFO replication` for that one section), as named values the
//! Overview and the Replication sections show. Every value is kept as text and read as a number only where a card says
//! so; fields and sections that are not known are kept, for the inspector island.

use super::types::{NamedValue, PartRead, number_of_text, server_command, text_arg, text_of};
use super::unavailable::part_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{serialize_opt_js_number, string_to_number};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::Serialize;

/// A section of `INFO`, `# Memory`, with its fields in the order the server wrote them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct InfoSection {
    /// Its name, `Memory`; empty for fields before any section.
    pub name: String,
    /// Its fields.
    pub fields: Vec<NamedValue>,
}

/// A line of `# Keyspace`: `db0:keys=1204,expires=310,avg_ttl=86400000`. A number the line lacks is missing.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyspaceDatabase {
    /// The number of the database.
    #[serde(serialize_with = "serialize_js_number")]
    pub database: f64,
    /// As the server names it: `db0`.
    pub name: String,
    /// Every pair of the line, `subexpiry` and those not known included.
    pub pairs: Vec<NamedValue>,
    /// Its keys.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub keys: Option<f64>,
    /// Its keys with an expiry.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub expires: Option<f64>,
    /// The average time to live of those keys, in ms.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub average_ttl_ms: Option<f64>,
}

/// A line `slave0:ip=10.0.0.6,port=6379,state=online,offset=1234,lag=0` of `# Replication`: a replica.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ReplicaLine {
    /// As the server names it: `slave0`.
    pub name: String,
    /// Every pair of the line.
    pub pairs: Vec<NamedValue>,
    /// Its address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    /// Its port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// Its state: `online`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Its replication offset.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub offset: Option<f64>,
    /// Seconds since it last answered.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub lag: Option<f64>,
}

/// What `INFO` gave: its sections, the databases of `# Keyspace` and the replicas of `# Replication`.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct InfoReport {
    /// The sections, in the order of the reply.
    pub sections: Vec<InfoSection>,
    /// The databases of `# Keyspace`.
    pub databases: Vec<KeyspaceDatabase>,
    /// The replicas of `# Replication`.
    pub replicas: Vec<ReplicaLine>,
}

/// What is read: every default section, `# Replication` alone, or `# Keyspace` alone (the **Database** menu of the
/// largest keys, and the number after *about*).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InfoPart {
    /// `all`.
    All,
    /// `replication`.
    Replication,
    /// `keyspace`.
    Keyspace,
}

fn part_of_args(args: &Json) -> InfoPart {
    match text_arg(Some(args), "part").as_str() {
        "replication" => InfoPart::Replication,
        "keyspace" => InfoPart::Keyspace,
        _ => InfoPart::All,
    }
}

/// The command as `server.unavailable` names it: `INFO`, whose section is an argument, not a subcommand.
pub const INFO_COMMAND: &str = "INFO";

/// Feature: server.read-info — `INFO`, or `INFO replication` with `{ connection, part: 'replication' }`.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let words: &[&str] = match part_of_args(args) {
        InfoPart::All => &["INFO"],
        InfoPart::Replication => &["INFO", "replication"],
        InfoPart::Keyspace => &["INFO", "keyspace"],
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(Some(args), "connection")),
            request: EngineRequest::Redis(server_command(words)),
        }],
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The pairs of a line, `keys=1204,expires=310`, each split at its first `=`.
fn pairs_of_line(value: &str) -> Vec<NamedValue> {
    value
        .split(',')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            None => (part.to_owned(), String::new()),
            Some((name, value)) => (name.to_owned(), value.to_owned()),
        })
        .collect()
}

fn pair_value<'a>(pairs: &'a [NamedValue], name: &str) -> Option<&'a str> {
    pairs.iter().rev().find(|(each, _)| each == name).map(|(_, value)| value.as_str())
}

/// The digits after `prefix` when the whole name is the prefix and ASCII digits, as `/^db(\d+)$/u` matches it.
fn digits_after<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    name.strip_prefix(prefix).filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

fn keyspace_of(fields: &[NamedValue]) -> Vec<KeyspaceDatabase> {
    fields
        .iter()
        .filter_map(|(name, value)| {
            let digits = digits_after(name, "db")?;
            let pairs = pairs_of_line(value);
            let keys = number_of_text(pair_value(&pairs, "keys"));
            let expires = number_of_text(pair_value(&pairs, "expires"));
            let average_ttl_ms = number_of_text(pair_value(&pairs, "avg_ttl"));
            Some(KeyspaceDatabase {
                database: string_to_number(digits),
                name: name.clone(),
                pairs,
                keys,
                expires,
                average_ttl_ms,
            })
        })
        .collect()
}

fn replicas_of(fields: &[NamedValue]) -> Vec<ReplicaLine> {
    fields
        .iter()
        .filter_map(|(name, value)| {
            digits_after(name, "slave")?;
            let pairs = pairs_of_line(value);
            let text = |name: &str| pair_value(&pairs, name).map(str::to_owned);
            let (ip, port, state) = (text("ip"), text("port"), text("state"));
            let offset = number_of_text(pair_value(&pairs, "offset"));
            let lag = number_of_text(pair_value(&pairs, "lag"));
            Some(ReplicaLine { name: name.clone(), pairs, ip, port, state, offset, lag })
        })
        .collect()
}

/// The sections of the text of `INFO`: `# Name` opens one, `field:value` is split at its first `:`.
#[must_use]
pub fn info_sections(info: &str) -> Vec<InfoSection> {
    let mut sections: Vec<InfoSection> = Vec::new();
    for line in info.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if datardo_shared::js::js_trim(line).is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("# ") {
            sections.push(InfoSection { name: datardo_shared::js::js_trim(name).to_owned(), fields: Vec::new() });
            continue;
        }
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        if sections.is_empty() {
            sections.push(InfoSection { name: String::new(), fields: Vec::new() });
        }
        if let Some(section) = sections.last_mut() {
            // A field met again keeps its place and takes the new value, as a `Map` does.
            match section.fields.iter_mut().find(|(each, _)| each == name) {
                Some(field) => value.clone_into(&mut field.1),
                None => section.fields.push((name.to_owned(), value.to_owned())),
            }
        }
    }
    sections
}

/// The report of the text of `INFO`.
#[must_use]
pub fn info_report(info: &str) -> InfoReport {
    let sections = info_sections(info);
    let databases = keyspace_of(&section_fields_of(&sections, "Keyspace"));
    let replicas = replicas_of(&section_fields_of(&sections, "Replication"));
    InfoReport { sections, databases, replicas }
}

fn section_fields_of(sections: &[InfoSection], name: &str) -> Vec<NamedValue> {
    sections.iter().filter(|section| section.name == name).flat_map(|section| section.fields.iter().cloned()).collect()
}

/// Feature: server.read-info — the report, or the sentence of `server.unavailable` when `INFO` was refused.
#[must_use]
pub fn parse_part(replies: &[Reply]) -> PartRead<InfoReport> {
    part_of(INFO_COMMAND, replies.first(), |reply| info_report(&text_of(reply)))
}

/// Feature: server.read-info — the report as its JSON.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_part(replies)))
}

/// The value of a field, from the last section that has it; `None` when no section does.
#[must_use]
pub fn info_field<'a>(report: &'a InfoReport, name: &str) -> Option<&'a str> {
    report
        .sections
        .iter()
        .rev()
        .find_map(|section| section.fields.iter().rev().find(|(each, _)| each == name))
        .map(|(_, value)| value.as_str())
}

/// The value of a field read as a number; `None` when it is missing or is not a number (shown as `—`).
#[must_use]
pub fn info_number(report: &InfoReport, name: &str) -> Option<f64> {
    number_of_text(info_field(report, name))
}

/// The fields of a section, for the inspector island; none when the server did not give it.
#[must_use]
pub fn section_fields(report: &InfoReport, name: &str) -> Vec<NamedValue> {
    section_fields_of(&report.sections, name)
}

#[cfg(test)]
mod tests {
    mod server_read_info {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::server::testing::{bytes, cache_local, commands_of, context_on_local, failed, recorded_text};
        use serde_json::json;

        fn report_of(info: &str) -> InfoReport {
            info_report(info)
        }

        #[test]
        fn sends_info_or_info_replication_for_the_replication_section() {
            let context = context_on_local("server.read-info");
            let connection = cache_local().saved.id.to_string();
            assert_eq!(commands_of(&request(&context, &json!({ "connection": connection }))), ["INFO"]);
            assert_eq!(
                commands_of(&request(&context, &json!({ "connection": connection, "part": "replication" }))),
                ["INFO replication"]
            );
        }

        #[test]
        fn redis_version_7_2_4_in_server_gives_the_field_redis_version_with_the_value_7_2_4() {
            let report = report_of("# Server\r\nredis_version:7.2.4\r\n");
            assert_json(&report.sections, &json!([{ "name": "Server", "fields": [["redis_version", "7.2.4"]] }]));
            assert_eq!(info_field(&report, "redis_version"), Some("7.2.4"));
        }

        #[test]
        fn db0_keys_1204_expires_310_avg_ttl_86400000_gives_db0_with_1_204_keys_310_with_an_expiry_and_86_400_000_ms() {
            let report = report_of("# Keyspace\r\ndb0:keys=1204,expires=310,avg_ttl=86400000,subexpiry=0\r\n");
            assert_json(
                &report.databases,
                &json!([{
                    "database": 0,
                    "name": "db0",
                    "keys": 1204,
                    "expires": 310,
                    "averageTtlMs": 86_400_000,
                    "pairs": [["keys", "1204"], ["expires", "310"], ["avg_ttl", "86400000"], ["subexpiry", "0"]],
                }]),
            );
        }

        #[test]
        fn executable_and_config_file_keep_everything_after_their_first_colon() {
            let report =
                report_of("# Server\r\nexecutable:/usr/bin/redis-server\r\nconfig_file:C:\\redis\\redis.conf\r\n");
            assert_eq!(info_field(&report, "executable"), Some("/usr/bin/redis-server"));
            assert_eq!(info_field(&report, "config_file"), Some("C:\\redis\\redis.conf"));
        }

        #[test]
        fn a_reply_with_no_keyspace_lines_gives_no_databases() {
            // The Overview's "No keys." is of `server/overview.ts`, a view that stays in TypeScript.
            let info = parse_part(&[bytes("# Server\r\nredis_version:7.4.1\r\n\r\n# Keyspace\r\n")]);
            assert_eq!(info.value().map(|report| report.databases.len()), Some(0));
        }

        #[test]
        fn info_replication_gives_only_the_fields_of_replication_recorded_from_redis_7_4() {
            let info = parse_part(&[recorded_text("redis-7.4-server-info-replication.txt")]);
            let names: Vec<&str> = info
                .value()
                .map(|report| report.sections.iter().map(|section| section.name.as_str()).collect())
                .unwrap();
            assert_eq!(names, ["Replication"]);
            assert_eq!(info.value().and_then(|report| info_field(report, "role")), Some("master"));
        }

        #[test]
        fn the_whole_info_of_redis_7_4_gives_its_sections_numbers_where_a_card_reads_them_and_the_slaves_as_replicas() {
            let info = parse_part(&[recorded_text("redis-7.4-server-info.txt")]);
            let report = info.value().cloned().unwrap_or_else(|| report_of(""));
            assert!(info.value().is_some());
            let names: Vec<&str> = report.sections.iter().map(|section| section.name.as_str()).collect();
            for name in ["Server", "Clients", "Memory", "Persistence", "Stats", "Replication", "Keyspace"] {
                assert!(names.contains(&name), "{name} is missing");
            }
            assert!(info_field(&report, "redis_version").unwrap().starts_with("7.4."));
            assert!(info_number(&report, "connected_clients").unwrap() > 0.0);
            assert_eq!(info_number(&report, "redis_mode"), None);
            let with_slave = report_of(
                "# Replication\r\nrole:master\r\nslave0:ip=10.0.0.6,port=6379,state=online,offset=1234,lag=0\r\n",
            );
            assert_json(
                &with_slave.replicas,
                &json!([{
                    "name": "slave0",
                    "ip": "10.0.0.6",
                    "port": "6379",
                    "state": "online",
                    "offset": 1234,
                    "lag": 0,
                    "pairs": [["ip", "10.0.0.6"], ["port", "6379"], ["state", "online"], ["offset", "1234"], ["lag", "0"]],
                }]),
            );
        }

        #[test]
        fn a_field_met_twice_keeps_its_last_value() {
            assert_eq!(
                info_field(&report_of("# Stats\r\nexpired_keys:1\r\nexpired_keys:2\r\n"), "expired_keys"),
                Some("2")
            );
        }

        #[test]
        fn a_server_that_refuses_info_gives_the_sentence_of_server_unavailable_and_no_values() {
            // The sections' views (`overview.ts`, `replication.ts`) stay in TypeScript: the read's sentence is checked.
            let refused = failed("NOPERM User app has no permissions to run the 'info' command");
            let info = parse_part(std::slice::from_ref(&refused));
            assert!(info.value().is_none());
            assert_eq!(
                info.unavailable().map(|unavailable| unavailable.sentence.as_str()),
                Some("INFO needs a user that may run it: NOPERM User app has no permissions to run the 'info' command")
            );
            assert_eq!(parse(&[refused], &Json::Null).unwrap()["kind"], json!("unavailable"));
        }

        #[test]
        fn the_json_of_a_read_leaves_out_what_a_line_lacks() {
            let info = parse(
                &[bytes("# Keyspace\r\ndb3:expires=0\r\n# Replication\r\nslave1:state=wait_bgsave\r\n")],
                &Json::Null,
            );
            assert_json(
                &info.unwrap(),
                &json!({
                    "kind": "read",
                    "value": {
                        "sections": [
                            { "name": "Keyspace", "fields": [["db3", "expires=0"]] },
                            { "name": "Replication", "fields": [["slave1", "state=wait_bgsave"]] },
                        ],
                        "databases": [{ "database": 3, "name": "db3", "pairs": [["expires", "0"]], "expires": 0 }],
                        "replicas": [{ "name": "slave1", "pairs": [["state", "wait_bgsave"]], "state": "wait_bgsave" }],
                    },
                }),
            );
        }
    }
}
