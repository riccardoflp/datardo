//! Ported from `src/features/server/read-clients.ts`
//! Feature: server.read-clients
//!
//! The clients connected to the server (`CLIENT LIST`), as rows of the Clients section. A field a line does not have
//! is missing, not 0 (`laddr` is given from Redis 6.2, `ssub` and `resp` from 7.0, `lib-name` from 7.2); every field
//! of the line is kept for the inspector island. The client the page reads with, and Datardo's other clients, are
//! marked.

use super::types::{NamedValue, PartRead, number_of_text, redis_of, server_command, text_arg, text_of};
use super::unavailable::part_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, RedisRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, js_trim, serialize_opt_js_number};
use datardo_shared::json::{Json, to_json};
use serde::Serialize;

/// The command as the page sends it, for `server.unavailable`.
pub const CLIENT_LIST_COMMAND: &str = "CLIENT LIST";

/// One client of the server, as a line of `CLIENT LIST` gives it; its fields in the order the TypeScript writes them.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerClient {
    /// Its address and port: `10.0.0.7:52144`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The server's address it reached (`laddr`, Redis 6.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_address: Option<String>,
    /// Its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Its flags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flags: Option<String>,
    /// Its last command, in lower case: `client|list` from Redis 7.0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `lib-name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_name: Option<String>,
    /// `lib-ver`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_version: Option<String>,
    /// `db`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub database: Option<f64>,
    /// `age`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub age_seconds: Option<f64>,
    /// `idle`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub idle_seconds: Option<f64>,
    /// `sub`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub channels: Option<f64>,
    /// `psub`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub patterns: Option<f64>,
    /// `ssub`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub shard_channels: Option<f64>,
    /// The commands queued in a transaction; -1 when none.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub queued: Option<f64>,
    /// `tot-mem`, in bytes (Redis 6.0).
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub memory_bytes: Option<f64>,
    /// `omem`: the bytes waiting to be sent to it.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub output_bytes: Option<f64>,
    /// `resp`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub protocol: Option<f64>,
    /// As the server wrote it: a 64-bit number, kept as text.
    pub id: String,
    /// Every field of the line, in its order, those not known included.
    pub fields: Vec<NamedValue>,
    /// The client whose `id` `CLIENT ID` answered to this page.
    pub own: bool,
    /// A client whose name starts with `datardo`.
    pub datardo: bool,
}

/// Feature: server.read-clients — `CLIENT LIST`, with `{ connection, own }`, `own` being what `CLIENT ID` answered.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_arg(Some(args), "connection").as_str()),
            request: EngineRequest::Redis(server_command(&["CLIENT", "LIST"])),
        }],
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The pairs of a line: `field=value` separated by spaces, each split at its first `=`; a value may be empty.
#[must_use]
pub fn pairs_of_client_line(line: &str) -> Vec<NamedValue> {
    line.split(' ')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            None => (part.to_owned(), String::new()),
            Some((name, value)) => (name.to_owned(), value.to_owned()),
        })
        .collect()
}

/// A client from the text of its line.
#[must_use]
pub fn client_of_line(line: &str, own: Option<&str>) -> ServerClient {
    let fields = pairs_of_client_line(line);
    // A `Map` of the pairs: the last of a name repeated wins.
    let value = |field: &str| fields.iter().rev().find(|(name, _)| name == field).map(|(_, value)| value.clone());
    let number = |field: &str| number_of_text(value(field).as_deref());
    let id = value("id").unwrap_or_default();
    ServerClient {
        address: value("addr"),
        local_address: value("laddr"),
        name: value("name"),
        user: value("user"),
        flags: value("flags"),
        command: value("cmd"),
        library_name: value("lib-name"),
        library_version: value("lib-ver"),
        database: number("db"),
        age_seconds: number("age"),
        idle_seconds: number("idle"),
        channels: number("sub"),
        patterns: number("psub"),
        shard_channels: number("ssub"),
        queued: number("multi"),
        memory_bytes: number("tot-mem"),
        output_bytes: number("omem"),
        protocol: number("resp"),
        own: own.is_some_and(|own| !own.is_empty() && id == own),
        datardo: value("name").unwrap_or_default().starts_with("datardo"),
        id,
        fields,
    }
}

/// The clients of the text of `CLIENT LIST`, one per line.
#[must_use]
pub fn clients_of(list: &str, own: Option<&str>) -> Vec<ServerClient> {
    list.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !js_trim(line).is_empty())
        .map(|line| client_of_line(js_trim(line), own))
        .collect()
}

/// Feature: server.read-clients — the clients, or the sentence of `server.unavailable` when `CLIENT LIST` was
/// refused.
#[must_use]
pub fn parse_part(replies: &[Reply], args: &Json) -> PartRead<Vec<ServerClient>> {
    let own = text_arg(Some(args), "own");
    part_of(CLIENT_LIST_COMMAND, replies.first(), |reply| clients_of(&text_of(reply), Some(&own)))
}

/// Feature: server.read-clients — [`parse_part`] as the JSON the window is given.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_part(replies, args)))
}

/// The request of `CLIENT ID`, sent once when the page opens, to know which row is the page's own.
#[must_use]
pub fn client_id_request() -> RedisRequest {
    server_command(&["CLIENT", "ID"])
}

/// The id `CLIENT ID` answered, as text; `None` when it was refused.
#[must_use]
pub fn parse_client_id(reply: Option<&Reply>) -> Option<String> {
    let reply = redis_of(reply);
    if let Some(RedisReply::Number(number)) = reply {
        return Some(js_number_text(*number));
    }
    let text = text_of(reply);
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())).then_some(text)
}

#[cfg(test)]
mod tests {
    mod server_read_clients {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::server::clients::{ClientsState, INITIAL_CLIENT_SORT, view};
        use crate::server::testing::{
            bytes, cache_local, command_text, commands_of, context_on_local, failed, json_of, recorded_text,
        };
        use crate::server::types::read_part;
        use serde_json::json;

        const LINE_42: &str = "id=42 addr=10.0.0.7:52144 laddr=10.0.0.2:6379 fd=8 name=orders-api age=3600 idle=3 flags=b db=0 sub=0 psub=0 multi=-1 cmd=blpop user=app tot-mem=22298";

        fn number(value: f64) -> Reply {
            Reply::Redis(RedisReply::Number(value))
        }

        fn state_of(client: ServerClient, selected: Option<&str>) -> ClientsState {
            ClientsState {
                connection: cache_local(),
                clients: Some(read_part(vec![client])),
                read_at: None,
                filter: String::new(),
                idle_at_most: String::new(),
                sort: INITIAL_CLIENT_SORT,
                selected: selected.map(str::to_owned),
                disconnecting: Vec::new(),
            }
        }

        #[test]
        fn sends_client_list_and_client_id_once_to_know_the_page_s_own_client() {
            let args = json!({ "connection": cache_local().saved.id });
            assert_eq!(commands_of(&request(&context_on_local("server.read-clients"), &args)), ["CLIENT LIST"]);
            assert_eq!(command_text(&client_id_request()), "CLIENT ID");
            assert_eq!(parse_client_id(Some(&number(149.0))).as_deref(), Some("149"));
            assert_eq!(parse_client_id(Some(&failed("NOPERM no"))), None);
        }

        #[test]
        fn the_line_of_the_client_42_gives_the_client_42_with_each_of_its_values() {
            assert_match(
                &client_of_line(LINE_42, None),
                &json!({
                    "id": "42", "address": "10.0.0.7:52144", "localAddress": "10.0.0.2:6379", "name": "orders-api",
                    "ageSeconds": 3600, "idleSeconds": 3, "flags": "b", "database": 0, "channels": 0, "patterns": 0,
                    "queued": -1, "command": "blpop", "user": "app", "memoryBytes": 22298, "own": false,
                    "datardo": false,
                }),
            );
        }

        #[test]
        fn name_gives_an_empty_name_shown_as() {
            let client = client_of_line("id=7 addr=10.0.0.8:1 name= age=1 idle=1 flags=N db=0 cmd=ping", None);
            assert_eq!(client.name.as_deref(), Some(""));
            let shown = view(&state_of(client, None), &crate::server::testing::ZONE);
            assert_eq!(shown.table.unwrap().rows[0].name, "—");
        }

        #[test]
        fn a_line_without_laddr_as_redis_6_0_writes_it_gives_no_local_address_and_all_the_other_fields() {
            let client = client_of_line(&LINE_42.replace(" laddr=10.0.0.2:6379", ""), None);
            assert_eq!(client.local_address, None);
            assert_match(
                &client,
                &json!({ "id": "42", "address": "10.0.0.7:52144", "name": "orders-api", "memoryBytes": 22298 }),
            );
        }

        #[test]
        fn a_field_not_known_io_thread_1_is_kept_for_the_inspector_island_and_is_in_no_column() {
            let client = client_of_line(&format!("{LINE_42} io-thread=1"), None);
            let field = ("io-thread".to_owned(), "1".to_owned());
            assert!(client.fields.contains(&field));
            let shown = view(&state_of(client, Some("42")), &crate::server::testing::ZONE);
            assert!(shown.inspector.unwrap().fields.contains(&field));
            let columns: Vec<Json> =
                shown.table.unwrap().columns.iter().map(|column| json_of(&column.column)).collect();
            assert!(!columns.contains(&json!("io-thread")));
        }

        #[test]
        fn a_field_the_line_does_not_have_is_missing_not_0() {
            let client = client_of_line("id=3 addr=10.0.0.9:1 age=5", None);
            assert_eq!(client.memory_bytes, None);
            assert_eq!(client.user, None);
            assert_eq!(client.shard_channels, None);
        }

        #[test]
        fn the_client_client_id_named_is_the_page_s_own_a_name_starting_with_datardo_is_datardo_s_recorded_from_redis_7_4()
         {
            let args = json!({ "connection": cache_local().saved.id, "own": "149" });
            let read = parse_part(&[recorded_text("redis-7.4-server-client-list.txt")], &args);
            let clients = read.value().unwrap();
            assert_match(
                &clients[0],
                &json!({ "id": "149", "command": "client|list", "protocol": 3, "libraryName": "",
                         "libraryVersion": "", "own": true, "datardo": true }),
            );
            let two = parse_part(&[bytes("id=5 name=datardo-pubsub\nid=6 name=app\n")], &Json::Null);
            let marks: Vec<(bool, bool)> = two.value().unwrap().iter().map(|each| (each.datardo, each.own)).collect();
            assert_eq!(marks, [(true, false), (false, false)]);
        }

        #[test]
        fn a_server_that_refuses_client_list_gives_the_sentence_of_server_unavailable_and_no_rows() {
            let read =
                parse(&[failed("NOPERM User app has no permissions to run the 'client|list' command")], &Json::Null)
                    .unwrap();
            assert_match(
                &read,
                &json!({ "kind": "unavailable", "unavailable": { "sentence":
                    "CLIENT LIST needs a user that may run it: NOPERM User app has no permissions to run the 'client|list' command" } }),
            );
        }
    }
}
