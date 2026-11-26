//! Ported from `src/features/mcp/redis-server-tools.ts`
//! Feature: mcp.redis-server-tools
//!
//! The state of a Redis server, for when the problem is the server rather than the keys: its information
//! (`redis_server_info`), its slow log (`redis_slow_log`), its clients (`redis_clients`) and its memory
//! (`redis_memory`). They send only `INFO`, `SLOWLOG GET`, `SLOWLOG LEN`, `CONFIG GET slowlog-log-slower-than`, `CLIENT
//! LIST`, `MEMORY STATS` and `MEMORY DOCTOR`, with the readings of the Server page (`server.show`, `server.slow-log`):
//! the passwords of a slow command are masked before anything is written, and with `datardo.mcp.readData` off every
//! argument of a slow command is `?`.

use super::arguments::{int_arg, one_of_arg, tool_connection};
use super::output_limits::{LONGEST_LINE, clipped_line, counted};
use super::read_data::{command_shape, mcp_settings};
use super::tool::mongo::utc_text;
use super::tool::program::{ToolResult, ToolSession, reply_at, reply_or_problem};
use super::tool::redis::{RedisWhere, redis_reply, redis_text_call, reply_items, reply_text};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, connection_prop, end_of, group_of, integer_prop, names_prop, step_in,
};
use super::tool::units::{short_duration, size_text};
use super::types::{ToolCall, ToolEnd, ToolGroup, ToolStep, is_failed};
use crate::server::read_clients::clients_of;
use crate::server::read_info::{InfoReport, info_field, info_number, info_report, section_fields};
use crate::server::read_memory::{memory_stats, stat_number};
use crate::server::read_slow_log::entry_of;
use crate::server::slow_log::{duration_text, threshold_time};
use crate::server::types::{number_of_reply, pairs_of};
use crate::value::types::reply_of_json;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::{js_number_text, js_trim, string_to_number};
use datardo_shared::json::Json;
use datardo_shared::text_units::group_thousands;

/// The sections `redis_server_info` gives as the server writes them.
pub const INFO_SECTIONS: [&str; 8] =
    ["server", "clients", "memory", "persistence", "stats", "replication", "cpu", "keyspace"];

fn send_to(session: &mut ToolSession<'_>, connection: &ConnectionView, words: &[&[&str]]) -> ToolResult<Vec<Json>> {
    session.send(words.iter().map(|each| redis_text_call(&connection.saved.id, 0, each)).collect())
}

fn checked<'a>(reply: &'a Json, connection: &ConnectionView) -> ToolResult<&'a Json> {
    redis_reply(reply, &RedisWhere { connection_name: connection.saved.name.clone(), database: 0 })
}

/// `Keys: db0 12,345 (1,200 with an expiry); db1 3.`, or `Keys: none.`
#[must_use]
pub fn keys_line(report: &InfoReport) -> String {
    let each: Vec<String> = report
        .databases
        .iter()
        .filter(|each| each.keys.unwrap_or(0.0) > 0.0)
        .map(|database| {
            let expires = database.expires.unwrap_or(0.0);
            let expiry =
                if expires > 0.0 { format!(" ({} with an expiry)", group_thousands(expires)) } else { String::new() };
            format!("{} {}{expiry}", database.name, group_thousands(database.keys.unwrap_or(0.0)))
        })
        .collect();
    if each.is_empty() { "Keys: none.".to_owned() } else { format!("Keys: {}.", each.join("; ")) }
}

fn memory_limit(report: &InfoReport) -> String {
    let limit = info_number(report, "maxmemory").unwrap_or(0.0);
    let policy = info_field(report, "maxmemory_policy");
    if limit == 0.0 {
        "Limit: none.".to_owned()
    } else {
        format!("Limit: {}, policy {}.", size_text(limit), policy.unwrap_or("unknown"))
    }
}

fn summary(connection: &ConnectionView, report: &InfoReport) -> String {
    let field = |name: &str| info_field(report, name).unwrap_or("unknown").to_owned();
    let number = |name: &str| group_thousands(info_number(report, name).unwrap_or(0.0));
    let valkey = info_field(report, "valkey_version");
    let product = if valkey.is_none() { "Redis" } else { "Valkey" };
    let version = valkey.map_or_else(|| field("redis_version"), str::to_owned);
    let replicas: Vec<String> = report
        .replicas
        .iter()
        .map(|each| {
            let line = format!(
                "{}:{} {}",
                each.ip.as_deref().unwrap_or("?"),
                each.port.as_deref().unwrap_or("?"),
                each.state.as_deref().unwrap_or("")
            );
            js_trim(&line).to_owned()
        })
        .collect();
    [
        format!(
            "{}: {product} {version}, {}, role {}, up {}.",
            connection.saved.name,
            field("redis_mode"),
            field("role"),
            short_duration(info_number(report, "uptime_in_seconds").unwrap_or(0.0))
        ),
        format!("Clients: {} connected, {} blocked.", number("connected_clients"), number("blocked_clients")),
        format!(
            "Memory: {} used. {}",
            size_text(info_number(report, "used_memory").unwrap_or(0.0)),
            memory_limit(report)
        ),
        format!(
            "Operations: {} per second; hits {}, misses {}.",
            number("instantaneous_ops_per_sec"),
            number("keyspace_hits"),
            number("keyspace_misses")
        ),
        format!(
            "Persistence: RDB last save {}, AOF {}.",
            field("rdb_last_bgsave_status"),
            if info_field(report, "aof_enabled") == Some("1") { "on" } else { "off" }
        ),
        format!("Replicas: {}.", if replicas.is_empty() { "none".to_owned() } else { replicas.join(", ") }),
        keys_line(report),
    ]
    .join("\n")
}

fn server_info(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let section = one_of_arg(session.args, "section", &INFO_SECTIONS)?;
    let words: Vec<&str> = match section {
        None => vec!["INFO"],
        Some(section) => vec!["INFO", section],
    };
    let replies = send_to(session, &connection, &[&words])?;
    let report = info_report(&reply_text(checked(reply_at(&replies, 0), &connection)?));
    let Some(section) = section else {
        return Ok(summary(&connection, &report));
    };
    let fields: Vec<String> = report
        .sections
        .iter()
        .flat_map(|each| section_fields(&report, &each.name))
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    Ok(if fields.is_empty() {
        format!("{} gave no lines for the section {section}.", connection.saved.name)
    } else {
        fields.join("\n")
    })
}

fn threshold_text(reply: &Json) -> String {
    let parsed = reply_of_json(reply);
    let pairs = if is_failed(reply) { Vec::new() } else { pairs_of(Some(&parsed)) };
    let value = pairs.iter().find(|(name, _)| name == "slowlog-log-slower-than").and_then(|(_, value)| *value);
    let Some(microseconds) = number_of_reply(value) else {
        return "(threshold unknown: the server doesn't allow CONFIG GET)".to_owned();
    };
    if microseconds < 0.0 {
        return "(the slow log is off)".to_owned();
    }
    if microseconds == 0.0 {
        "(every command is logged)".to_owned()
    } else {
        format!("(commands slower than {} are logged)", threshold_time(microseconds))
    }
}

/// `12.345 ms` as `12.3 ms`: what `/(\.\d)\d+ ms$/u` replaced with `$1 ms` gives; a time in seconds as it is.
fn tenth_of_ms(text: &str) -> String {
    let Some(number) = text.strip_suffix(" ms") else {
        return text.to_owned();
    };
    let digits = number.bytes().rev().take_while(u8::is_ascii_digit).count();
    let head = number.len() - digits;
    if digits < 2 || head == 0 || number.as_bytes().get(head - 1) != Some(&b'.') {
        return text.to_owned();
    }
    format!("{} ms", number.get(..=head).unwrap_or(number))
}

fn slow_log(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let limit = int_arg(session.args, "limit", [20.0, 1.0, 128.0])?;
    let get = ["SLOWLOG", "GET", &js_number_text(limit)].map(str::to_owned);
    let get: Vec<&str> = get.iter().map(String::as_str).collect();
    let replies =
        send_to(session, &connection, &[&get, &["SLOWLOG", "LEN"], &["CONFIG", "GET", "slowlog-log-slower-than"]])?;
    let entries = checked(reply_at(&replies, 0), &connection)?;
    let read: Vec<_> = reply_items(entries).iter().filter_map(|each| entry_of(&reply_of_json(each))).collect();
    if read.is_empty() {
        return Ok(format!("The slow log of {} is empty.", connection.saved.name));
    }
    let read_data = mcp_settings(&session.context.state.settings).read_data;
    let total = string_to_number(&reply_text(checked(reply_at(&replies, 1), &connection)?));
    let mut lines = Vec::with_capacity(read.len());
    for entry in &read {
        let words: Vec<String> =
            entry.arguments.iter().map(|word| String::from_utf8_lossy(&word.0).into_owned()).collect();
        let command =
            clipped_line(&if read_data { entry.command.clone() } else { command_shape(&words) }, LONGEST_LINE);
        let client = entry.client.as_ref().map_or_else(String::new, |client| {
            let name = entry
                .client_name
                .as_deref()
                .filter(|name| !name.is_empty())
                .map_or_else(String::new, |name| format!(" \"{name}\""));
            format!(" · {client}{name}")
        });
        lines.push(format!(
            "- #{} · {} · {} · {command}{client}",
            js_number_text(entry.id),
            utc_text(entry.time * 1000.0)?,
            tenth_of_ms(&duration_text(entry.microseconds))
        ));
    }
    let of = if total.is_finite() { format!(" of {}", group_thousands(total)) } else { String::new() };
    let mut text = vec![
        format!(
            "Slow log of {}: {}{of} entries, newest first {}.",
            connection.saved.name,
            read.len(),
            threshold_text(reply_at(&replies, 2))
        ),
        String::new(),
    ];
    text.extend(lines);
    Ok(text.join("\n"))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn clients(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let limit = int_arg(session.args, "limit", [50.0, 1.0, 500.0])?;
    let replies = send_to(session, &connection, &[&["CLIENT", "LIST"]])?;
    let mut all = clients_of(&reply_text(checked(reply_at(&replies, 0), &connection)?), None);
    all.sort_by(|one, other| {
        one.idle_seconds
            .unwrap_or(0.0)
            .partial_cmp(&other.idle_seconds.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let head = if all.len() as f64 > limit {
        format!(
            "{}: the {} least idle of {} clients.",
            connection.saved.name,
            js_number_text(limit),
            group_thousands(all.len() as f64)
        )
    } else {
        format!("{}: {}.", connection.saved.name, counted(all.len() as f64, "client", None))
    };
    let mut text = vec![head, String::new()];
    for client in all.iter().take(limit as usize) {
        let mut parts = vec![format!("- id {}", client.id), client.address.clone().unwrap_or_else(|| "?".to_owned())];
        if let Some(name) = client.name.as_deref().filter(|name| !name.is_empty()) {
            parts.push(format!("\"{name}\""));
        }
        parts.push(format!("db{}", js_number_text(client.database.unwrap_or(0.0))));
        parts.push(format!("age {}", short_duration(client.age_seconds.unwrap_or(0.0))));
        parts.push(format!("idle {}", short_duration(client.idle_seconds.unwrap_or(0.0))));
        if let Some(command) = &client.command {
            parts.push(format!("last command {command}"));
        }
        if let Some(user) = &client.user {
            parts.push(format!("user {user}"));
        }
        if let Some(library) = &client.library_name {
            parts.push(format!("library {library}"));
        }
        if let Some(memory) = client.memory_bytes {
            parts.push(format!("memory {}", size_text(memory)));
        }
        text.push(parts.join(" · "));
    }
    Ok(text.join("\n"))
}

fn memory(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let replies = send_to(session, &connection, &[&["MEMORY", "STATS"], &["MEMORY", "DOCTOR"], &["INFO", "memory"]])?;
    let (stats, doctor) = (reply_at(&replies, 0), reply_at(&replies, 1));
    let report = info_report(&reply_text(reply_or_problem(reply_at(&replies, 2), "")?));
    let used = info_number(&report, "used_memory").unwrap_or(0.0);
    let mut lines = vec![
        format!(
            "Used: {} (peak {}), resident {}, fragmentation {}.",
            size_text(used),
            size_text(info_number(&report, "used_memory_peak").unwrap_or(used)),
            size_text(info_number(&report, "used_memory_rss").unwrap_or(0.0)),
            info_field(&report, "mem_fragmentation_ratio").unwrap_or("unknown")
        ),
        memory_limit(&report),
    ];
    if is_failed(stats) {
        lines.push("The server doesn't have the MEMORY commands: this is what INFO memory tells.".to_owned());
        return Ok(lines.join("\n"));
    }
    let read = memory_stats(Some(&reply_of_json(stats)));
    let size_or_unknown = |value: Option<f64>| value.map_or_else(|| "unknown".to_owned(), size_text);
    let keys = stat_number(&read, "keys.count");
    lines.push(format!(
        "Overhead: {}; data: {}; keys: {}.",
        size_or_unknown(stat_number(&read, "overhead.total")),
        size_or_unknown(stat_number(&read, "dataset.bytes")),
        keys.map_or_else(|| "unknown".to_owned(), group_thousands)
    ));
    lines.push(String::new());
    lines.push(if is_failed(doctor) { "MEMORY DOCTOR could not be read.".to_owned() } else { reply_text(doctor) });
    Ok(lines.join("\n"))
}

fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "redis_server_info",
            title: "Redis server information".to_owned(),
            description: "Without section, a summary: version, mode, role, uptime, clients, memory against its limit and the eviction policy, operations per second, hits and misses, persistence, replicas, and the keys of each database. With section, the lines of that section of INFO.".to_owned(),
            properties: vec![("connection", connection_prop()), ("section", names_prop(&INFO_SECTIONS, "A section of INFO."))],
            required: vec!["connection"],
            reads_data: false,
            run: server_info,
        },
        ToolDeclaration {
            name: "redis_slow_log",
            title: "Redis slow log".to_owned(),
            description: "The commands the server logged as slow, newest first: id, time, duration, the command, the client; the number of entries the server holds and its threshold.".to_owned(),
            properties: vec![("connection", connection_prop()), ("limit", integer_prop(1.0, 128.0, 20.0, "Entries returned."))],
            required: vec!["connection"],
            reads_data: false,
            run: slow_log,
        },
        ToolDeclaration {
            name: "redis_clients",
            title: "Redis clients".to_owned(),
            description: "The clients connected, least idle first: id, address, name, database, age, idle time, flags, last command, user, library, memory.".to_owned(),
            properties: vec![("connection", connection_prop()), ("limit", integer_prop(1.0, 500.0, 50.0, "Clients returned."))],
            required: vec!["connection"],
            reads_data: false,
            run: clients,
        },
        ToolDeclaration {
            name: "redis_memory",
            title: "Redis memory".to_owned(),
            description: "Memory used, resident and at its peak, the fragmentation ratio, the limit and the eviction policy, the overhead and the size of the data, the keys counted, and what the server diagnoses.".to_owned(),
            properties: vec![("connection", connection_prop())],
            required: vec!["connection"],
            reads_data: false,
            run: memory,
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
    group_of(ToolGroup::RedisServerTools, &declarations(), step)
}

/// Feature: mcp.redis-server-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.redis-server-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_redis_server_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, bytes, drive, failed, failure_of, mcp_state,
            mcp_state_with_settings, tool_step, words_of,
        };
        use datardo_shared::engine_request::EngineRequest;
        use serde_json::json;

        const READS: [&str; 7] = [
            "INFO",
            "SLOWLOG GET",
            "SLOWLOG LEN",
            "CONFIG GET slowlog-log-slower-than",
            "CLIENT LIST",
            "MEMORY STATS",
            "MEMORY DOCTOR",
        ];

        fn sent_words(driven: &Driven) -> Vec<Vec<String>> {
            driven
                .sent
                .iter()
                .map(|each| match &each.request {
                    EngineRequest::Redis(request) => words_of(request),
                    EngineRequest::Mongodb(_) => vec![],
                })
                .collect()
        }

        fn only_reads(driven: &Driven) {
            for words in sent_words(driven) {
                let line = words.join(" ");
                assert!(READS.iter().any(|read| line.starts_with(read)), "{line}");
            }
        }

        fn info(lines: &[&str]) -> Json {
            bytes(&format!("{}\r\n", lines.join("\r\n")))
        }

        fn summary_info() -> Json {
            info(&[
                "# Server",
                "redis_version:7.2.4",
                "redis_mode:standalone",
                "uptime_in_seconds:1047600",
                "# Clients",
                "connected_clients:12",
                "blocked_clients:0",
                "# Memory",
                "used_memory:1048576",
                "maxmemory:0",
                "# Replication",
                "role:master",
                "connected_slaves:0",
                "# Keyspace",
                "db0:keys=12345,expires=1200,avg_ttl=0",
                "db1:keys=3,expires=0,avg_ttl=0",
            ])
        }

        fn slow_entry(id: i64, words: &[&str]) -> Json {
            json!([
                id,
                1_763_374_830,
                152_400,
                words.iter().map(|word| bytes(word)).collect::<Vec<_>>(),
                bytes("10.0.0.5:51234"),
                bytes("api")
            ])
        }

        fn default_config() -> Json {
            json!([bytes("slowlog-log-slower-than"), bytes("10000")])
        }

        fn slow_log_replies(entries: Vec<Json>, config: Json) -> impl Fn(&[String], u32) -> Option<Json> {
            move |words, _| {
                if words[0] == "SLOWLOG" {
                    return Some(if words[1] == "GET" { Json::Array(entries.clone()) } else { json!(57) });
                }
                Some(config.clone())
            }
        }

        fn run(tool: &str, args: Json, replies: &Replies<'_>) -> Driven {
            drive(tool_step, tool, args, replies, mcp_state(StateOptions::default()))
        }

        fn cache_local() -> Json {
            json!({ "connection": "Cache local" })
        }

        #[test]
        fn sums_up_the_server_and_the_keys_of_each_database() {
            let driven = run("redis_server_info", cache_local(), &Replies::redis(|_, _| Some(summary_info())));
            let text = answer_of(&driven);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Cache local: Redis 7.2.4, standalone, role master, up 12 d 3 h."
            );
            assert!(text.contains("Keys: db0 12,345 (1,200 with an expiry); db1 3."), "{text}");
            only_reads(&driven);
            let empty = answer_of(&run(
                "redis_server_info",
                cache_local(),
                &Replies::redis(|_, _| Some(info(&["# Server", "redis_version:7.2.4"]))),
            ));
            assert!(empty.contains("Keys: none."), "{empty}");
        }

        #[test]
        fn gives_a_section_as_its_lines_and_refuses_a_section_it_does_not_know() {
            let driven = run(
                "redis_server_info",
                json!({ "connection": "Cache local", "section": "replication" }),
                &Replies::redis(|_, _| Some(info(&["# Replication", "role:master", "connected_slaves:0"]))),
            );
            assert_eq!(sent_words(&driven), vec![vec!["INFO".to_owned(), "replication".to_owned()]]);
            assert_eq!(answer_of(&driven), "role: master\nconnected_slaves: 0");
            assert_eq!(
                failure_of(&run(
                    "redis_server_info",
                    json!({ "connection": "Cache local", "section": "modules" }),
                    &Replies::default()
                )),
                "section must be one of server, clients, memory, persistence, stats, replication, cpu, keyspace."
            );
        }

        #[test]
        fn gives_the_slow_log_newest_first_with_its_threshold() {
            let entries = (0..20).map(|index| slow_entry(1234 - index, &["HGETALL", "orders:42"])).collect();
            let replies = Replies::redis(slow_log_replies(entries, default_config()));
            let driven = run("redis_slow_log", cache_local(), &replies);
            let text = answer_of(&driven);
            assert_eq!(sent_words(&driven)[0], vec!["SLOWLOG", "GET", "20"]);
            assert_eq!(
                text.split('\n').next().unwrap(),
                "Slow log of Cache local: 20 of 57 entries, newest first (commands slower than 10 ms are logged)."
            );
            assert!(
                text.contains("- #1234 · 2025-11-17T10:20:30Z · 152.4 ms · HGETALL orders:42 · 10.0.0.5:51234 \"api\""),
                "{text}"
            );
            only_reads(&driven);
        }

        #[test]
        fn cuts_a_command_at_300_characters_and_writes_for_its_arguments_without_read_data() {
            let value = "v".repeat(500);
            let replies =
                Replies::redis(slow_log_replies(vec![slow_entry(1, &["SET", "k", &value])], default_config()));
            let long = answer_of(&run("redis_slow_log", cache_local(), &replies));
            let line = long.split('\n').find(|each| each.starts_with("- #1")).unwrap_or_default();
            assert!(line.contains(&format!("SET k {}", "v".repeat(100))), "{line}");
            assert!(!line.contains(&"v".repeat(400)), "{line}");
            let replies =
                Replies::redis(slow_log_replies(vec![slow_entry(1234, &["HGETALL", "orders:42"])], default_config()));
            let hidden = answer_of(&drive(
                tool_step,
                "redis_slow_log",
                cache_local(),
                &replies,
                mcp_state_with_settings(json!({ "datardo.mcp.readData": false })),
            ));
            assert!(hidden.contains("· HGETALL ? ·"), "{hidden}");
        }

        #[test]
        fn says_an_empty_slow_log_and_a_threshold_the_server_does_not_give() {
            let empty = Replies::redis(slow_log_replies(vec![], default_config()));
            assert_eq!(
                answer_of(&run("redis_slow_log", cache_local(), &empty)),
                "The slow log of Cache local is empty."
            );
            let managed = Replies::redis(slow_log_replies(
                vec![slow_entry(1, &["GET", "a"])],
                failed("ERR unknown command 'CONFIG'", None),
            ));
            let text = answer_of(&run("redis_slow_log", cache_local(), &managed));
            assert!(text.contains("(threshold unknown: the server doesn't allow CONFIG GET)"), "{text}");
        }

        #[test]
        fn lists_the_clients_least_idle_first() {
            let list = [
                "id=78 addr=10.0.0.6:40000 name= age=60 idle=50 flags=N db=0 cmd=ping",
                "id=77 addr=10.0.0.5:51234 name=api age=7200 idle=3 flags=N db=0 cmd=get",
            ]
            .join("\n");
            let text = answer_of(&run(
                "redis_clients",
                cache_local(),
                &Replies::redis(move |_, _| Some(bytes(&format!("{list}\n")))),
            ));
            assert_eq!(text.split('\n').next().unwrap(), "Cache local: 2 clients.");
            assert!(
                text.contains("- id 77 · 10.0.0.5:51234 · \"api\" · db0 · age 2 h · idle 3 s · last command get"),
                "{text}"
            );
            assert!(text.find("id 77").unwrap() < text.find("id 78").unwrap());
            let many = (0..3200)
                .map(|index| format!("id={index} addr=a:1 age=1 idle={index} db=0 cmd=get"))
                .collect::<Vec<_>>()
                .join("\n");
            let text = answer_of(&run("redis_clients", cache_local(), &Replies::redis(move |_, _| Some(bytes(&many)))));
            assert_eq!(text.split('\n').next().unwrap(), "Cache local: the 50 least idle of 3,200 clients.");
        }

        fn memory_info() -> Json {
            info(&[
                "# Memory",
                "used_memory:1288490188",
                "used_memory_peak:1610612736",
                "used_memory_rss:1503238553",
                "mem_fragmentation_ratio:1.17",
                "maxmemory:2147483648",
                "maxmemory_policy:allkeys-lru",
            ])
        }

        #[test]
        fn gives_the_memory_its_limit_and_the_diagnosis() {
            let driven = run(
                "redis_memory",
                cache_local(),
                &Replies::redis(|words, _| {
                    if words[0] == "INFO" {
                        return Some(memory_info());
                    }
                    Some(if words[1] == "STATS" {
                        json!([bytes("overhead.total"), 1000, bytes("dataset.bytes"), 2000, bytes("keys.count"), 3])
                    } else {
                        bytes("Sam, I detected no issues.")
                    })
                }),
            );
            let text = answer_of(&driven);
            assert!(text.contains("Used: 1.2 GB (peak 1.5 GB), resident 1.4 GB, fragmentation 1.17."), "{text}");
            assert!(text.contains("Limit: 2.0 GB, policy allkeys-lru."), "{text}");
            assert!(text.ends_with("Sam, I detected no issues."), "{text}");
            only_reads(&driven);
        }

        #[test]
        fn says_a_limit_of_none_and_what_info_memory_tells_without_the_memory_commands() {
            let text = answer_of(&run(
                "redis_memory",
                cache_local(),
                &Replies::redis(|words, _| {
                    Some(if words[0] == "INFO" {
                        info(&["# Memory", "used_memory:100", "maxmemory:0"])
                    } else {
                        failed("ERR unknown command 'MEMORY'", None)
                    })
                }),
            ));
            assert!(text.contains("Limit: none."), "{text}");
            assert!(
                text.contains("The server doesn't have the MEMORY commands: this is what INFO memory tells."),
                "{text}"
            );
        }
    }
}
