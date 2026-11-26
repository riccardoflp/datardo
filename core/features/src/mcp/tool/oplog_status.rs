//! Ported from `src/features/mcp/tool/oplog-status.ts`
//! `redis_oplog_status` (`mcp.data-model-tools`): whether a MongoDB connection publishes Datardo's writes to its linked
//! Redis connection for redis-oplog, what is published and on which channels, with the rules of `oplog.scope` and
//! `oplog.publish`. Those cards (M27) are not built yet: the options are read from the connection's `oplog` as
//! `{ enabled, prefix, namespaces, patterns, lastError }`, and the tool says nothing it cannot read there. The linked
//! connection is named, never its connection string: any `redis://` or `rediss://` text becomes a placeholder.

use super::mongo::{list_of, record_of, text_in};
use super::program::{ToolResult, ToolSession, reply_at};
use super::redis::{redis_text_call, reply_text};
use crate::mcp::arguments::{bool_arg, refuse_system_collection, string_arg, tool_connection};
use crate::mcp::types::failed_reply;
use crate::runner::error::without_secrets;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::text_units::is_js_space;

/// The redis-oplog options of a connection, as far as they can be read.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OplogOptions {
    /// Whether it publishes.
    pub enabled: bool,
    /// The prefix of the channels.
    pub prefix: String,
    /// The namespaces.
    pub namespaces: Vec<String>,
    /// The patterns of what is published; none publishes everything.
    pub patterns: Vec<String>,
    /// The last error of publishing.
    pub last_error: Option<String>,
}

fn texts(value: Option<&Json>) -> Vec<String> {
    list_of(value).iter().filter_map(Json::as_str).map(str::to_owned).collect()
}

/// The options of a connection's `oplog`.
#[must_use]
pub fn oplog_options(connection: &ConnectionView) -> OplogOptions {
    let oplog = record_of(connection.saved.oplog.as_ref());
    OplogOptions {
        enabled: oplog.get("enabled") == Some(&Json::Bool(true)),
        prefix: text_in(oplog.get("prefix")).unwrap_or_default().to_owned(),
        namespaces: texts(oplog.get("namespaces")),
        patterns: texts(oplog.get("patterns")),
        last_error: text_in(oplog.get("lastError")).map(str::to_owned),
    }
}

/// A letter as a regular expression with `iu` reads it: either case, and `ſ` as an `s`.
fn folded(character: char) -> char {
    match character {
        'ſ' => 's',
        '\u{212A}' => 'k',
        _ => character.to_ascii_lowercase(),
    }
}

/// The length, in characters, of `rediss?://\S+` read at the start of `characters`, in any case.
fn redis_string_at(characters: &[char]) -> Option<usize> {
    let scheme: Vec<char> = "redis".chars().collect();
    let matches_scheme = characters.len() >= scheme.len()
        && characters.iter().zip(&scheme).all(|(character, letter)| folded(*character) == *letter);
    if !matches_scheme {
        return None;
    }
    let mut at = scheme.len();
    if characters.get(at).is_some_and(|character| folded(*character) == 's') {
        at += 1;
    }
    if characters.get(at..at + 3) != Some(&[':', '/', '/'][..]) {
        return None;
    }
    at += 3;
    let start = at;
    while characters.get(at).is_some_and(|character| !is_js_space(*character)) {
        at += 1;
    }
    (at > start).then_some(at)
}

/// A text with any Redis connection string written `<Redis connection string>`, and other passwords masked:
/// `/rediss?:\/\/\S+/giu`.
#[must_use]
pub fn without_redis_string(text: &str) -> String {
    let characters: Vec<char> = without_secrets(text).chars().collect();
    let mut written = String::new();
    let mut at = 0;
    while let Some(character) = characters.get(at) {
        if let Some(length) = characters.get(at..).and_then(redis_string_at) {
            written.push_str("<Redis connection string>");
            at += length;
        } else {
            written.push(*character);
            at += 1;
        }
    }
    written
}

/// Whether a character is one `.` matches: any but a line terminator.
fn is_any(character: char) -> bool {
    !matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Whether a name is matched by a pattern whose `*` stands for any characters (`.*` of a regular expression, which
/// stops at a line break), every other character standing for itself.
fn glob(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => {
            let mut taken = 0;
            loop {
                if glob(rest, name.get(taken..).unwrap_or_default()) {
                    return true;
                }
                match name.get(taken) {
                    Some(character) if is_any(*character) => taken += 1,
                    _ => return false,
                }
            }
        }
        Some((letter, rest)) => name.split_first().is_some_and(|(first, after)| first == letter && glob(rest, after)),
    }
}

fn matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    glob(&pattern, &name)
}

/// Whether a write on `database.collection` is published (`oplog.scope`): no pattern publishes everything.
#[must_use]
pub fn in_scope(patterns: &[String], database: &str, collection: &str) -> bool {
    if patterns.is_empty() {
        return true;
    }
    patterns.iter().any(|pattern| match pattern.split_once('.') {
        None => matches(pattern, database),
        Some((first, rest)) => matches(first, database) && matches(rest, collection),
    })
}

/// The channels of a write on a collection, with `<_id>` in place of the document's id.
#[must_use]
pub fn channels_of(options: &OplogOptions, collection: &str) -> Vec<String> {
    let prefix = &options.prefix;
    let mut channels = vec![format!("{prefix}{collection}")];
    channels.extend(options.namespaces.iter().map(|namespace| format!("{prefix}{namespace}::{collection}")));
    channels.push(format!("{prefix}{collection}::<_id>"));
    channels
}

fn scope_lines(session: &ToolSession<'_>, options: &OplogOptions) -> ToolResult<Vec<String>> {
    let (Some(database), Some(collection)) =
        (string_arg(session.args, "database")?, string_arg(session.args, "collection")?)
    else {
        return Ok(vec![]);
    };
    Ok(vec![if in_scope(&options.patterns, &database, &collection) {
        format!(
            "The writes on {database}.{collection} go to the channels {}.",
            channels_of(options, &collection).join(", ")
        )
    } else {
        format!("The writes on {database}.{collection} are not published (no pattern matches).")
    }])
}

fn check_line(session: &mut ToolSession<'_>, linked: &ConnectionView) -> ToolResult<String> {
    let replies = session.send(vec![redis_text_call(&linked.saved.id, 0, &["PING"])])?;
    let reply = reply_at(&replies, 0);
    if let Some(failure) = failed_reply(reply) {
        return Ok(format!("Redis does not answer: {}", without_redis_string(&failure.message)));
    }
    Ok(if reply_text(reply) == "PONG" {
        "Redis answers (PING).".to_owned()
    } else {
        "Redis gave an unexpected answer to PING.".to_owned()
    })
}

/// `redis_oplog_status`.
///
/// # Errors
/// `Stop::Problem` for a wrong argument; `Stop::Waiting` while reading.
pub fn redis_oplog_status(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let database = string_arg(session.args, "database")?;
    let collection = string_arg(session.args, "collection")?;
    if let (Some(database), Some(collection)) = (&database, &collection) {
        refuse_system_collection(database, collection)?;
    }
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let name = &connection.saved.name;
    let options = oplog_options(&connection);
    let read_only: Vec<String> = if connection.saved.read_only {
        vec![format!("{name} is read-only: Datardo makes no writes through it, so nothing is published.")]
    } else {
        vec![]
    };
    if !options.enabled {
        let mut lines = vec![format!(
            "{name} doesn't publish Datardo's writes to Redis for redis-oplog (it can be turned on in the connection form)."
        )];
        lines.extend(read_only);
        return Ok(lines.join("\n"));
    }
    let context = session.context;
    let linked = connection.saved.publishes_to.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let mut lines = vec![format!("{name} publishes Datardo's writes to Redis for redis-oplog.")];
    lines.extend(read_only);
    lines.push(match linked {
        None => "Linked connection: missing: nothing can be published until a Redis connection is linked again in the connection form.".to_owned(),
        Some(linked) => format!("Linked connection: {}.", linked.saved.name),
    });
    lines.push(format!("Channel prefix: {}.", if options.prefix.is_empty() { "none" } else { &options.prefix }));
    lines.push(format!(
        "Namespaces: {}.",
        if options.namespaces.is_empty() { "none".to_owned() } else { options.namespaces.join(", ") }
    ));
    lines.push(format!(
        "Published: {}.",
        if options.patterns.is_empty() {
            "every database and collection".to_owned()
        } else {
            options.patterns.join(", ")
        }
    ));
    lines.extend(scope_lines(session, &options)?);
    if let Some(last_error) = &options.last_error {
        lines.push(format!("Last publishing error: {}", without_redis_string(last_error)));
    }
    if bool_arg(session.args, "check", false)?
        && let Some(linked) = linked
    {
        lines.push(check_line(session, linked)?);
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_data_model_tools {
        use super::super::*;
        use crate::connection::testing::mongo_connection;
        use crate::mcp::testing::{
            Replies, StateOptions, answer_of, bytes, cache, drive, local, mcp_state, ported_step,
        };
        use datardo_shared::state::AppState;
        use serde_json::json;

        fn with(connections: Vec<ConnectionView>) -> AppState {
            mcp_state(StateOptions { connections: Some(connections), ..StateOptions::default() })
        }

        #[test]
        fn says_a_connection_that_does_not_publish_and_one_that_is_read_only() {
            let read_only = mongo_connection(&json!({ "id": "c-prod", "name": "Prod", "readOnly": true }));
            let text = answer_of(&drive(
                ported_step,
                "redis_oplog_status",
                json!({ "connection": "Prod" }),
                &Replies::default(),
                with(vec![read_only, cache()]),
            ));
            assert_eq!(
                text,
                "Prod doesn't publish Datardo's writes to Redis for redis-oplog (it can be turned on in the connection form).\nProd is read-only: Datardo makes no writes through it, so nothing is published."
            );
        }

        #[test]
        fn names_the_linked_connection_never_its_string_and_the_channels_of_a_collection_in_scope() {
            let publishing = mongo_connection(&json!({
                "publishesTo": cache().saved.id.as_str(),
                "oplog": {
                    "enabled": true,
                    "prefix": "",
                    "namespaces": [],
                    "patterns": ["shop.*"],
                    "lastError": "connect ECONNREFUSED redis://:secret@cache:6379",
                },
            }));
            let state = || with(vec![publishing.clone(), cache()]);
            let text = answer_of(&drive(
                ported_step,
                "redis_oplog_status",
                json!({ "connection": "Local", "database": "shop", "collection": "orders", "check": true }),
                &Replies::redis(|_, _| Some(bytes("PONG"))),
                state(),
            ));
            assert!(text.contains("Linked connection: Cache local."));
            assert!(text.contains("The writes on shop.orders go to the channels orders, orders::<_id>."));
            assert!(text.contains("<Redis connection string>"));
            assert!(!text.contains("secret"));
            assert!(text.contains("Redis answers (PING)."));
            let out = answer_of(&drive(
                ported_step,
                "redis_oplog_status",
                json!({ "connection": "Local", "database": "other", "collection": "orders" }),
                &Replies::default(),
                state(),
            ));
            assert!(out.contains("The writes on other.orders are not published (no pattern matches)."));
            let missing = mongo_connection(&json!({ "oplog": { "enabled": true } }));
            assert!(
                answer_of(&drive(
                    ported_step,
                    "redis_oplog_status",
                    json!({ "connection": "Local" }),
                    &Replies::default(),
                    with(vec![missing]),
                ))
                .contains(
                    "Linked connection: missing: nothing can be published until a Redis connection is linked again in the connection form."
                )
            );
        }

        #[test]
        fn reads_the_scope_and_the_channels_as_oplog_scope_and_oplog_publish_do() {
            let patterns = |each: &[&str]| each.iter().map(|pattern| (*pattern).to_owned()).collect::<Vec<_>>();
            assert!(in_scope(&[], "shop", "orders"));
            assert!(in_scope(&patterns(&["shop"]), "shop", "orders"));
            assert!(in_scope(&patterns(&["shop.ord*"]), "shop", "orders"));
            assert!(!in_scope(&patterns(&["shop.items"]), "shop", "orders"));
            let options = OplogOptions {
                enabled: true,
                prefix: "app:".to_owned(),
                namespaces: vec!["ns".to_owned()],
                patterns: vec![],
                last_error: None,
            };
            assert_eq!(channels_of(&options, "orders"), vec!["app:orders", "app:ns::orders", "app:orders::<_id>"]);
            assert_eq!(
                without_redis_string("failed: rediss://u:p@host:6380/0 down"),
                "failed: <Redis connection string> down"
            );
            assert_eq!(local().saved.name, "Local");
        }
    }
}
