//! Ported from `src/features/console/command-flags.ts`
//! Feature: console.command-flags
//!
//! Asks the server for the flags of a command, to know whether it writes: `COMMAND INFO <name>` with the name in lower
//! case, on the console's own connection, the first time a name is run there. From Redis 7.0 the entry holds the
//! subcommands, each with its own flags; on Redis 6.2 a command with subcommands has one set of flags for all of them.
//! A server that refuses `COMMAND` does not tell, and `console.classify` uses its built-in list alone.

use super::types::{CommandFlags, console_client, json_field};
use datardo_shared::js::text_decode;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};

/// How long the server has to answer `COMMAND INFO` (Datardo's choice).
pub const COMMAND_FLAGS_TIME_LIMIT_MS: u64 = 5000;

fn text_arg<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    json_field(args, name).and_then(Json::as_str)
}

/// Feature: console.command-flags — `COMMAND INFO <name>` on the console's connection: `{ connection, name }`.
///
/// # Errors
/// Never: the request is always built.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(args, "connection").unwrap_or(""));
    let name = text_arg(args, "name").unwrap_or("").to_lowercase();
    let mut command = redis_command(0, &["COMMAND", "INFO", &name]);
    command.time_limit_ms = Some(COMMAND_FLAGS_TIME_LIMIT_MS);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: console_client(&connection),
            request: EngineRequest::Redis(command),
        }],
        failed_requests: None,
    }))
}

fn text_of(reply: Option<&RedisReply>) -> String {
    reply.and_then(RedisReply::bytes).map(text_decode).unwrap_or_default()
}

fn list_of(reply: Option<&RedisReply>) -> &[RedisReply] {
    reply.and_then(RedisReply::items).unwrap_or_default()
}

/// The message of a reply that is an error.
fn error_of(reply: Option<&Reply>) -> Option<&str> {
    match reply? {
        Reply::Failed { message, .. } | Reply::Redis(RedisReply::Error { message, .. }) => Some(message),
        _ => None,
    }
}

/// Whether an error means the server refuses `COMMAND` itself: an ACL that denies it, or a server without it.
#[must_use]
pub fn refuses_command(message: &str) -> bool {
    message.starts_with("NOPERM") || message.starts_with("ERR unknown command")
}

fn flags_of(entry: &[RedisReply]) -> Vec<String> {
    list_of(entry.get(2)).iter().map(|flag| text_of(Some(flag)).to_lowercase()).collect()
}

/// The flags of the command of `args.name`, or of its subcommand when `args.subcommand` names one of the entry's
/// subcommands; *unknown* for a nil entry; *not told* when the server refused `COMMAND`.
#[must_use]
pub fn command_flags(replies: &[Reply], args: &Json) -> CommandFlags {
    let reply = replies.first();
    if let Some(error) = error_of(reply) {
        return if refuses_command(error) { CommandFlags::NotTold } else { CommandFlags::Unknown };
    }
    let redis = match reply {
        Some(Reply::Redis(redis)) => Some(redis),
        _ => None,
    };
    let entry = list_of(list_of(redis).first());
    if entry.is_empty() {
        return CommandFlags::Unknown;
    }
    if let Some(subcommand) = text_arg(args, "subcommand") {
        let full = format!("{}|{}", text_of(entry.first()).to_lowercase(), subcommand.to_lowercase());
        let found = list_of(entry.get(9))
            .iter()
            .map(|each| list_of(Some(each)))
            .find(|each| text_of(each.first()).to_lowercase() == full);
        if let Some(found) = found {
            return CommandFlags::Told { flags: flags_of(found) };
        }
    }
    CommandFlags::Told { flags: flags_of(entry) }
}

/// Feature: console.command-flags — [`command_flags`] as the JSON the window receives.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&command_flags(replies, args)))
}

/// Feature: console.command-flags.
pub const COMMAND_FLAGS: ReadFeature = ReadFeature { id: "console.command-flags", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, console_context, console_state, recorded_reply};
    use datardo_shared::json::Bytes;
    use serde_json::json;

    const INFO: &str = include_str!("../../tests/fixtures/console/redis-7.4-command-info.json");
    const DENIED: &str = include_str!("../../tests/fixtures/console/redis-7.4-command-info-denied.json");

    fn info(name: &str) -> Reply {
        Reply::Redis(recorded_reply(INFO, Some(name)))
    }

    fn flags(result: CommandFlags) -> Vec<String> {
        match result {
            CommandFlags::Told { flags } => flags,
            CommandFlags::Unknown => vec!["unknown".into()],
            CommandFlags::NotTold => vec!["not-told".into()],
        }
    }

    fn text(value: &str) -> RedisReply {
        RedisReply::Bytes(Bytes::from_text(value))
    }

    /// `COMMAND INFO set` as Redis 6.2 answers it: seven elements, no subcommands.
    fn set62() -> RedisReply {
        RedisReply::Array(vec![RedisReply::Array(vec![
            text("set"),
            RedisReply::Number(-3.0),
            RedisReply::Array(vec![text("write"), text("denyoom")]),
            RedisReply::Number(1.0),
            RedisReply::Number(1.0),
            RedisReply::Number(1.0),
            RedisReply::Array(vec![text("@write"), text("@string"), text("@slow")]),
        ])])
    }

    mod console_command_flags {
        use super::*;

        #[test]
        fn asks_command_info_with_the_name_in_lower_case_on_the_console_s_own_connection() {
            let context = console_context("console.command-flags", console_state(vec![], "7.2.4"), &cache_local());
            let asked = request(&context, &json!({ "connection": "c-cache", "name": "SET" }));
            let Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) = asked else {
                panic!("expected an engine request");
            };
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].connection, ConnectionId::from("c-cache#console"));
            let EngineRequest::Redis(command) = &requests[0].request else {
                panic!("expected a Redis request");
            };
            let words: Vec<_> = command.command.iter().map(|word| word.as_text().unwrap_or_default()).collect();
            assert_eq!(words, ["COMMAND", "INFO", "set"]);
        }

        #[test]
        fn gives_set_a_set_of_flags_that_holds_write_on_redis_6_2_and_on_redis_7_4() {
            assert!(flags(command_flags(&[info("set")], &json!({ "name": "set" }))).contains(&"write".to_owned()));
            assert!(
                flags(command_flags(&[Reply::Redis(set62())], &json!({ "name": "set" }))).contains(&"write".to_owned())
            );
        }

        #[test]
        fn gives_get_a_set_that_holds_readonly_and_not_write() {
            let found = flags(command_flags(&[info("get")], &json!({ "name": "get" })));
            assert!(found.contains(&"readonly".to_owned()));
            assert!(!found.contains(&"write".to_owned()));
        }

        #[test]
        fn gives_function_flush_the_flags_of_function_flush_and_function_list_those_of_function_list() {
            let flush = command_flags(&[info("function")], &json!({ "name": "function", "subcommand": "FLUSH" }));
            assert!(flags(flush).contains(&"write".to_owned()));
            let list = command_flags(&[info("function")], &json!({ "name": "function", "subcommand": "list" }));
            assert!(!flags(list).contains(&"write".to_owned()));
        }

        #[test]
        fn gives_a_command_the_server_does_not_know_unknown() {
            assert_eq!(
                parse(&[info("mymodule.do")], &json!({ "name": "mymodule.do" })).ok(),
                Some(json!({ "kind": "unknown" }))
            );
        }

        #[test]
        fn gives_a_user_whose_acl_denies_command_not_told() {
            let denied = Reply::Redis(recorded_reply(DENIED, None));
            assert_eq!(parse(&[denied], &json!({ "name": "set" })).ok(), Some(json!({ "kind": "not-told" })));
            let unknown = Reply::Failed { message: "ERR unknown command 'COMMAND'".into(), code: None };
            assert_eq!(parse(&[unknown], &json!({ "name": "set" })).ok(), Some(json!({ "kind": "not-told" })));
        }
    }
}
