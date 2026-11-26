//! Ported from `src/features/server/read-config.ts`
//! Feature: server.read-config
//!
//! The parameters of the server and their values (`CONFIG GET *`), sorted by name, with the secrets masked as soon as
//! the reply is read, in the main process: the value of a password never reaches the window process, the Log, the
//! clipboard or an AI assistant. An empty secret stays empty, so that the page can say that no password is set.

use super::types::{PartRead, pairs_of, server_command, text_arg, text_of};
use super::unavailable::part_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::utf16_cmp;
use datardo_shared::json::{Json, to_json};
use serde::Serialize;

pub use crate::console::secret_arguments::is_secret_parameter;

/// The command as the page sends it, for `server.unavailable`.
pub const CONFIG_COMMAND: &str = "CONFIG GET";

/// What a secret's value is written as.
pub const MASKED_VALUE: &str = "***";

/// A parameter of the server and its value as text; a secret that is set is `***`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ConfigParameter {
    /// Its name.
    pub name: String,
    /// Its value, `***` for a secret that is set.
    pub value: String,
    /// Whether it is a secret.
    pub secret: bool,
}

/// Feature: server.read-config — `CONFIG GET *`, with `{ connection }`.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(Some(args), "connection")),
            request: EngineRequest::Redis(server_command(&["CONFIG", "GET", "*"])),
        }],
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The parameters of a reply (a map on RESP3, a flat array on RESP2), sorted by name, the secrets masked.
#[must_use]
pub fn parameters_of(reply: Option<&RedisReply>) -> Vec<ConfigParameter> {
    let mut parameters: Vec<ConfigParameter> = pairs_of(reply)
        .into_iter()
        .map(|(name, value)| {
            let secret = is_secret_parameter(&name);
            let text = text_of(value);
            let value = if secret && !text.is_empty() { MASKED_VALUE.to_owned() } else { text };
            ConfigParameter { name, value, secret }
        })
        .collect();
    // Names compared as JavaScript's `<` compares texts, by their UTF-16 code units.
    parameters.sort_by(|one, other| utf16_cmp(&one.name, &other.name));
    parameters
}

/// Feature: server.read-config — the parameters, or the sentence of `server.unavailable` when `CONFIG GET` was refused.
#[must_use]
pub fn parse_part(replies: &[Reply]) -> PartRead<Vec<ConfigParameter>> {
    part_of(CONFIG_COMMAND, replies.first(), parameters_of)
}

/// Feature: server.read-config — the read as its JSON.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_part(replies)))
}

#[cfg(test)]
mod tests {
    mod server_read_config {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::server::testing::{cache_local, commands_of, context_on_local, failed, recorded};
        use crate::server::types::redis_of;
        use datardo_shared::engine_request::MapTag;
        use serde_json::json;

        fn text(value: &str) -> RedisReply {
            RedisReply::Bytes(value.into())
        }

        fn config(pairs: &[(&str, &str)]) -> Vec<ConfigParameter> {
            parameters_of(Some(&RedisReply::Map {
                kind: MapTag::Map,
                entries: pairs.iter().map(|(name, value)| (text(name), text(value))).collect(),
            }))
        }

        #[test]
        fn sends_config_get() {
            let args = json!({ "connection": cache_local().saved.id });
            assert_eq!(commands_of(&request(&context_on_local("server.read-config"), &args)), ["CONFIG GET *"]);
        }

        #[test]
        fn requirepass_s3cret_gives_masterauth_and_tls_key_file_pass_too() {
            let rows: Vec<(String, String, bool)> =
                config(&[("requirepass", "s3cret"), ("masterauth", "s3cret"), ("tls-key-file-pass", "s3cret")])
                    .into_iter()
                    .map(|each| (each.name, each.value, each.secret))
                    .collect();
            assert_json(
                &rows,
                &json!([["masterauth", "***", true], ["requirepass", "***", true], ["tls-key-file-pass", "***", true]]),
            );
            assert!(is_secret_parameter("tls-client-key-file-pass"));
            assert!(is_secret_parameter("Some-Secret"));
        }

        #[test]
        fn requirepass_with_an_empty_value_gives_an_empty_value() {
            assert_json(
                &config(&[("requirepass", "")]),
                &json!([{ "name": "requirepass", "value": "", "secret": true }]),
            );
        }

        #[test]
        fn masteruser_maxmemory_and_tls_auth_clients_are_not_masked_and_values_stay_as_the_server_wrote_them() {
            assert_json(
                &config(&[
                    ("tls-auth-clients", "yes"),
                    ("maxmemory", "4294967296"),
                    ("masteruser", "replicator"),
                    ("save", "3600 1 300 100 60 10000"),
                ]),
                &json!([
                    { "name": "masteruser", "value": "replicator", "secret": false },
                    { "name": "maxmemory", "value": "4294967296", "secret": false },
                    { "name": "save", "value": "3600 1 300 100 60 10000", "secret": false },
                    { "name": "tls-auth-clients", "value": "yes", "secret": false },
                ]),
            );
        }

        #[test]
        fn after_parse_the_text_s3cret_is_nowhere_in_what_goes_to_the_window_process() {
            let reply = Reply::Redis(RedisReply::Array(vec![
                text("requirepass"),
                text("s3cret"),
                text("masterauth"),
                text("s3cret"),
            ]));
            let read = parse(&[reply], &Json::Null).unwrap();
            assert!(!serde_json::to_string(&read).unwrap().contains("s3cret"));
        }

        #[test]
        fn the_same_configuration_read_on_resp3_and_on_resp2_gives_the_same_rows_sorted_by_name_recorded_from_redis_7_4()
         {
            let resp3 = parameters_of(redis_of(Some(&recorded("redis-7.4-server-config-get-all-resp3.json"))));
            let resp2 = parameters_of(redis_of(Some(&recorded("redis-7.4-server-config-get-all-resp2.json"))));
            assert_eq!(resp2, resp3);
            assert!(resp3.len() > 100);
            let names: Vec<&str> = resp3.iter().map(|each| each.name.as_str()).collect();
            let mut sorted = names.clone();
            sorted.sort_unstable();
            assert_eq!(names, sorted);
            assert_json(
                &resp3.iter().find(|each| each.name == "requirepass"),
                &json!({ "name": "requirepass", "value": "", "secret": true }),
            );
            assert_eq!(resp3.iter().find(|each| each.name == "maxmemory").map(|each| each.secret), Some(false));
        }

        #[test]
        fn a_server_that_refuses_config_gives_the_sentence_of_server_unavailable() {
            let read =
                parse(&[failed("ERR unknown command 'CONFIG', with args beginning with: 'GET' '*'")], &Json::Null);
            assert_match(&read.unwrap(), &json!({ "kind": "unavailable", "unavailable": { "kind": "not-there" } }));
        }
    }
}
