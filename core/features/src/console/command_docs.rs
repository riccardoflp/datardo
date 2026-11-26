//! Ported from `src/features/console/command-docs.ts`
//! Feature: console.command-docs
//!
//! The names, the summaries and the arguments of the server's commands, for autocomplete and for the hint. Read with
//! `COMMAND DOCS` on a server of 7.0 or later, on the connection's ordinary client; on an older server, on one that
//! answers it with an error, and until the reply arrives, Datardo's built-in list of the commands of Redis 7.2 stands
//! in, without what is newer than the server.
//!
//! The built-in list, `redis-7.2-commands.json`, is made by `test/integration/console/record-replies.test.ts` from
//! `COMMAND DOCS` and `COMMAND INFO` of the test server (Redis 7.4), keeping the commands, subcommands and arguments
//! whose `since` is 7.2 or older, and the flags of `COMMAND INFO`. Here it is static data, in [`builtin`].

mod builtin;

use super::types::{ArgumentDoc, ArgumentType, CommandDoc, Deprecated, is_at_least, json_field};
use datardo_shared::js::{js_number_text, text_decode};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};

/// One argument of the built-in list.
pub(super) struct StaticArgument {
    name: &'static str,
    kind: ArgumentType,
    display_text: Option<&'static str>,
    token: Option<&'static str>,
    flags: &'static [&'static str],
    since: Option<&'static str>,
    arguments: Option<&'static [StaticArgument]>,
}

/// One command of the built-in list.
pub(super) struct StaticCommand {
    name: &'static str,
    summary: &'static str,
    since: &'static str,
    group: &'static str,
    arguments: &'static [StaticArgument],
    subcommands: &'static [StaticCommand],
    /// Since when, and what replaces it.
    deprecated: Option<(&'static str, &'static str)>,
    flags: &'static [&'static str],
}

fn texts(items: &[&str]) -> Vec<String> {
    items.iter().map(|each| (*each).to_owned()).collect()
}

impl StaticArgument {
    fn doc(&self) -> ArgumentDoc {
        ArgumentDoc {
            name: self.name.to_owned(),
            kind: self.kind,
            display_text: self.display_text.map(str::to_owned),
            token: self.token.map(str::to_owned),
            flags: texts(self.flags),
            since: self.since.map(str::to_owned),
            arguments: self.arguments.map(|nested| nested.iter().map(Self::doc).collect()),
        }
    }
}

impl StaticCommand {
    fn doc(&self) -> CommandDoc {
        CommandDoc {
            name: self.name.to_owned(),
            summary: self.summary.to_owned(),
            since: self.since.to_owned(),
            group: self.group.to_owned(),
            arguments: self.arguments.iter().map(StaticArgument::doc).collect(),
            subcommands: self.subcommands.iter().map(Self::doc).collect(),
            deprecated: self.deprecated.map(|(since, replaced_by)| Deprecated {
                since: since.to_owned(),
                replaced_by: replaced_by.to_owned(),
            }),
            flags: Some(texts(self.flags)),
        }
    }
}

/// Where the commands a console completes and hints came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocsSource {
    /// `COMMAND DOCS` of the server.
    Server,
    /// Datardo's built-in list.
    BuiltIn,
}

/// The commands a console completes and hints, and where they came from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CommandDocs {
    /// Where they came from.
    pub source: DocsSource,
    /// The commands.
    pub commands: Vec<CommandDoc>,
}

/// Datardo's built-in list: the commands of Redis 7.2, with the flags of `COMMAND INFO`.
#[must_use]
pub fn builtin_commands() -> Vec<CommandDoc> {
    builtin::COMMANDS.iter().map(StaticCommand::doc).collect()
}

/// `COMMAND DOCS` needs Redis 7.0.
pub const COMMAND_DOCS_SINCE: &str = "7.0.0";

/// How long the server has to answer `COMMAND DOCS` (Datardo's choice).
pub const COMMAND_DOCS_TIME_LIMIT_MS: u64 = 10_000;

/// The `redis_version` of a connection's server, when it is known.
#[must_use]
pub fn server_version(context: &Context, connection: &ConnectionId) -> String {
    match context.state.connections.live.get(connection.as_str()).and_then(|live| live.server.as_ref()) {
        Some(datardo_shared::connection::ServerInfo::Redis(server)) => server.redis_version.clone(),
        _ => String::new(),
    }
}

/// Feature: console.command-docs — `COMMAND DOCS` on the ordinary client: `{ connection, version }`.
///
/// # Errors
/// Never: the request is always built.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let id = ConnectionId::from(json_field(args, "connection").and_then(Json::as_str).unwrap_or(""));
    let version = server_version(context, &id);
    if !version.is_empty() && !is_at_least(&version, COMMAND_DOCS_SINCE) {
        return Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None }));
    }
    let mut command = redis_command(0, &["COMMAND", "DOCS"]);
    command.time_limit_ms = Some(COMMAND_DOCS_TIME_LIMIT_MS);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection: id, request: EngineRequest::Redis(command) }],
        failed_requests: None,
    }))
}

fn text_of(reply: Option<&RedisReply>) -> String {
    match reply {
        Some(RedisReply::Bytes(bytes)) => text_decode(bytes.as_slice()),
        Some(RedisReply::Number(number)) => js_number_text(*number),
        _ => String::new(),
    }
}

/// The pairs of a map: a RESP3 map, or a RESP2 flat array of names and values.
#[must_use]
pub fn pairs_of(reply: Option<&RedisReply>) -> Vec<(String, RedisReply)> {
    match reply {
        Some(RedisReply::Map { entries, .. }) => {
            entries.iter().map(|(key, each)| (text_of(Some(key)), each.clone())).collect()
        }
        Some(RedisReply::Array(items)) => {
            items.as_chunks::<2>().0.iter().map(|[name, value]| (text_of(Some(name)), value.clone())).collect()
        }
        _ => vec![],
    }
}

fn list_of(reply: Option<&RedisReply>) -> &[RedisReply] {
    reply.and_then(RedisReply::items).unwrap_or_default()
}

/// The value of the pair named `name`, as `new Map(pairs).get(name)` gives it: the last one of that name.
fn field<'a>(fields: &'a [(String, RedisReply)], name: &str) -> Option<&'a RedisReply> {
    fields.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value)
}

const ARGUMENT_TYPES: &[(&str, ArgumentType)] = &[
    ("string", ArgumentType::String),
    ("integer", ArgumentType::Integer),
    ("double", ArgumentType::Double),
    ("key", ArgumentType::Key),
    ("pattern", ArgumentType::Pattern),
    ("unix-time", ArgumentType::UnixTime),
    ("pure-token", ArgumentType::PureToken),
    ("oneof", ArgumentType::Oneof),
    ("block", ArgumentType::Block),
];

fn non_empty(text: String) -> Option<String> {
    if text.is_empty() { None } else { Some(text) }
}

fn argument_of(reply: &RedisReply) -> ArgumentDoc {
    let fields = pairs_of(Some(reply));
    let kind_text = text_of(field(&fields, "type"));
    let kind =
        ARGUMENT_TYPES.iter().find(|(name, _)| *name == kind_text).map_or(ArgumentType::String, |(_, kind)| *kind);
    let nested: Vec<ArgumentDoc> = list_of(field(&fields, "arguments")).iter().map(argument_of).collect();
    ArgumentDoc {
        name: text_of(field(&fields, "name")),
        kind,
        display_text: non_empty(text_of(field(&fields, "display_text"))),
        token: non_empty(text_of(field(&fields, "token"))),
        flags: list_of(field(&fields, "flags")).iter().map(|flag| text_of(Some(flag))).collect(),
        since: non_empty(text_of(field(&fields, "since"))),
        arguments: if nested.is_empty() { None } else { Some(nested) },
    }
}

fn command_of(name: &str, reply: &RedisReply) -> CommandDoc {
    let fields = pairs_of(Some(reply));
    let deprecated = list_of(field(&fields, "doc_flags")).iter().any(|flag| text_of(Some(flag)) == "deprecated");
    CommandDoc {
        name: name.to_lowercase(),
        summary: text_of(field(&fields, "summary")),
        since: text_of(field(&fields, "since")),
        group: text_of(field(&fields, "group")),
        arguments: list_of(field(&fields, "arguments")).iter().map(argument_of).collect(),
        subcommands: pairs_of(field(&fields, "subcommands"))
            .iter()
            .map(|(subcommand, each)| command_of(subcommand, each))
            .collect(),
        deprecated: deprecated.then(|| Deprecated {
            since: text_of(field(&fields, "deprecated_since")),
            replaced_by: text_of(field(&fields, "replaced_by")),
        }),
        flags: None,
    }
}

/// Whether something added in `since` is in a server of `version`.
fn is_in(since: Option<&str>, version: &str) -> bool {
    since.is_none_or(|since| since.is_empty() || is_at_least(version, since))
}

fn arguments_for(found: &[ArgumentDoc], version: &str) -> Vec<ArgumentDoc> {
    found
        .iter()
        .filter(|argument| is_in(argument.since.as_deref(), version))
        .filter_map(|argument| match &argument.arguments {
            None => Some(argument.clone()),
            Some(arguments) => {
                let nested = arguments_for(arguments, version);
                if nested.is_empty() { None } else { Some(ArgumentDoc { arguments: Some(nested), ..argument.clone() }) }
            }
        })
        .collect()
}

/// The commands, subcommands and arguments a server of `version` has; all of them when the version is unknown.
#[must_use]
pub fn docs_for_version(commands: &[CommandDoc], version: &str) -> Vec<CommandDoc> {
    commands
        .iter()
        .filter(|command| is_in(Some(&command.since), version))
        .map(|command| CommandDoc {
            arguments: arguments_for(&command.arguments, version),
            subcommands: docs_for_version(&command.subcommands, version),
            ..command.clone()
        })
        .collect()
}

/// The built-in list as a server of `version` has it (rule 4).
#[must_use]
pub fn builtin_docs(version: &str) -> CommandDocs {
    CommandDocs { source: DocsSource::BuiltIn, commands: docs_for_version(&builtin_commands(), version) }
}

/// The commands of the reply to `COMMAND DOCS`, or the built-in list for the version in `args` when nothing was sent
/// or the server answered with an error.
#[must_use]
pub fn command_docs(replies: &[Reply], args: &Json) -> CommandDocs {
    let version = json_field(args, "version").and_then(Json::as_str).unwrap_or("");
    match replies.first() {
        Some(Reply::Redis(reply)) if !matches!(reply, RedisReply::Error { .. }) => CommandDocs {
            source: DocsSource::Server,
            commands: pairs_of(Some(reply)).iter().map(|(name, each)| command_of(name, each)).collect(),
        },
        Some(Reply::Mongo(reply) | Reply::App(reply)) if reply.get("kind").and_then(Json::as_str) != Some("error") => {
            CommandDocs { source: DocsSource::Server, commands: vec![] }
        }
        _ => builtin_docs(version),
    }
}

/// Feature: console.command-docs — [`command_docs`] as the JSON the window receives.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&command_docs(replies, args)))
}

/// Feature: console.command-docs.
pub const COMMAND_DOCS: ReadFeature = ReadFeature { id: "console.command-docs", request, parse, after: None };

/// The flags of a command, or of its subcommand when `subcommand` names one, in the built-in list.
#[must_use]
pub fn builtin_flags(name: &str, subcommand: Option<&str>) -> Option<Vec<String>> {
    let command = builtin::COMMANDS.iter().find(|each| each.name == name.to_lowercase())?;
    let full = format!("{}|{}", command.name, subcommand.unwrap_or("").to_lowercase());
    let sub = command.subcommands.iter().find(|each| each.name == full);
    Some(texts(sub.unwrap_or(command).flags))
}

/// The entry of a command, or of its subcommand when the second word names one.
#[must_use]
pub fn command_doc<'a>(commands: &'a [CommandDoc], name: &str, subcommand: Option<&str>) -> Option<&'a CommandDoc> {
    let command = commands.iter().find(|each| each.name == name.to_lowercase())?;
    let Some(subcommand) = subcommand else {
        return Some(command);
    };
    let full = format!("{}|{}", command.name, subcommand.to_lowercase());
    Some(command.subcommands.iter().find(|each| each.name == full).unwrap_or(command))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, console_context, console_state, recorded_reply};
    use datardo_shared::engine_request::MapTag;
    use datardo_shared::json::Bytes;
    use serde_json::json;

    const DOCS: &str = include_str!("../../tests/fixtures/console/redis-7.4-command-docs.json");
    const DENIED: &str = include_str!("../../tests/fixtures/console/redis-7.4-command-info-denied.json");

    fn docs() -> Reply {
        Reply::Redis(recorded_reply(DOCS, None))
    }

    fn names(commands: &[CommandDoc]) -> Vec<String> {
        commands.iter().map(|command| command.name.clone()).collect()
    }

    fn requests_of(start: Decided<ReadStart>) -> Vec<ConnectionRequest> {
        match start {
            Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) => requests,
            _ => panic!("expected an engine request"),
        }
    }

    mod console_command_docs {
        use super::*;

        #[test]
        fn on_redis_7_2_asks_command_docs_on_the_ordinary_client_and_offers_the_names_it_answered() {
            let context = console_context("console.command-docs", console_state(vec![], "7.2.4"), &cache_local());
            let requests = requests_of(request(&context, &json!({ "connection": "c-cache" })));
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].connection, ConnectionId::from("c-cache"));
            let result = command_docs(&[docs()], &json!({ "version": "7.2.4" }));
            assert_eq!(result.source, DocsSource::Server);
            let mut found = names(&result.commands);
            found.sort();
            assert_eq!(
                found,
                ["blpop", "config", "del", "expire", "get", "hset", "scan", "set", "sort", "substr", "zadd"]
            );
        }

        #[test]
        fn offers_a_module_s_commands_like_the_others() {
            let text = |value: &str| RedisReply::Bytes(Bytes::from_text(value));
            let with_module = RedisReply::Map {
                kind: MapTag::Map,
                entries: vec![(
                    text("mymodule.do"),
                    RedisReply::Map { kind: MapTag::Map, entries: vec![(text("summary"), text("Does it."))] },
                )],
            };
            assert_eq!(names(&command_docs(&[Reply::Redis(with_module)], &Json::Null).commands), ["mymodule.do"]);
        }

        #[test]
        fn reads_the_arguments_the_subcommands_and_what_is_deprecated() {
            let commands = command_docs(&[docs()], &Json::Null).commands;
            let set = command_doc(&commands, "SET", None).expect("SET");
            assert_eq!(
                set.arguments.iter().map(|argument| argument.name.as_str()).collect::<Vec<_>>(),
                ["key", "value", "condition", "get", "expiration"]
            );
            assert_eq!(
                command_doc(&commands, "config", Some("set")).map(|each| each.name.as_str()),
                Some("config|set")
            );
            assert_eq!(
                command_doc(&commands, "substr", None).and_then(|each| each.deprecated.clone()),
                Some(Deprecated { since: "2.0.0".into(), replaced_by: "`GETRANGE`".into() })
            );
        }

        #[test]
        fn on_redis_6_2_sends_no_command_docs_and_leaves_out_of_the_built_in_list_what_came_in_7_0() {
            let context = console_context("console.command-docs", console_state(vec![], "6.2.14"), &cache_local());
            let asked = request(&context, &json!({ "connection": "c-cache" }));
            assert_eq!(asked, Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![], failed_requests: None })));
            let result = command_docs(&[], &json!({ "version": "6.2.14" }));
            assert_eq!(result.source, DocsSource::BuiltIn);
            let found = names(&result.commands);
            for name in ["fcall", "function", "eval_ro", "lmpop", "sintercard"] {
                assert!(!found.contains(&name.to_owned()), "{name}");
            }
            assert!(found.contains(&"getdel".to_owned()));
        }

        #[test]
        fn gives_a_user_whose_acl_denies_command_the_built_in_list_and_no_error() {
            let result = command_docs(&[Reply::Redis(recorded_reply(DENIED, None))], &json!({ "version": "7.2.4" }));
            assert_eq!(result.source, DocsSource::BuiltIn);
            assert_eq!(result.commands.len(), builtin_commands().len());
        }

        #[test]
        fn completes_from_the_built_in_list_while_the_reply_has_not_arrived() {
            assert_eq!(
                parse(&[], &Json::Null).ok(),
                Some(json!({ "source": "built-in", "commands": to_json(&builtin_commands()) }))
            );
            let found = names(&builtin_commands());
            assert!(found.contains(&"getrange".to_owned()));
            assert!(!found.contains(&"hexpire".to_owned()));
        }
    }

    /// The static list was compared whole with `redis-7.2-commands.json` when it was written; this keeps a few of its
    /// facts.
    #[test]
    fn the_built_in_list_holds_the_commands_of_redis_7_2_with_their_flags() {
        assert_eq!(builtin_commands().len(), 241);
        assert_eq!(builtin_flags("FUNCTION", Some("flush")), Some(vec!["write".to_owned(), "noscript".to_owned()]));
        assert_eq!(builtin_flags("nosuch", None), None);
        let set = to_json(&builtin_commands().into_iter().find(|each| each.name == "set"));
        assert_eq!(set["flags"], json!(["write", "denyoom"]));
        assert_eq!(set["arguments"][0], json!({ "name": "key", "type": "key", "displayText": "key", "flags": [] }));
    }
}
