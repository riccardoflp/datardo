//! Ported from `src/features/key/inspect.ts`
//! Feature: key.inspect
//!
//! Shows the selected key in the inspector island: what it is, when it expires, how much it takes, and its value in
//! short. 150 ms after the selection settles, one pipeline reads `TYPE`, `PTTL`, `MEMORY USAGE` and `OBJECT ENCODING`
//! (`key.inspect:read`); the value is `value.show`'s, in its compact form.
//!
//! The TypeScript wrote the date of expiry in the local time of its process; here the zone is given in
//! [`InspectState::zone`].

use super::scan::scan_call;
use super::types::{KeyType, is_error_reply, key_of_args, number_of, redis_reply, word_of, words};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::{Bytes, Json, js_number, to_json};
use serde::{Serialize, Serializer};

/// The identifier of the read of the island.
pub const INSPECT_READ_ID: &str = "key.inspect:read";

/// The size of a key, or `refused` when the server refused `MEMORY USAGE`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum InspectSize {
    /// The bytes `MEMORY USAGE` answered.
    Bytes(f64),
    /// The server refused it.
    Refused,
}

impl Serialize for InspectSize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bytes(bytes) => js_number(*bytes).serialize(serializer),
            Self::Refused => serializer.serialize_str("refused"),
        }
    }
}

/// What the island read of a key; a line the server refused is `refused`.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectedKey {
    /// Its type.
    #[serde(rename = "type")]
    pub type_: KeyType,
    /// The time left in ms; `None` (`null`) for a persistent key.
    #[serde(serialize_with = "datardo_shared::js::serialize_opt_js_number")]
    pub time_left: Option<f64>,
    /// Its size.
    pub size: InspectSize,
    /// What `OBJECT ENCODING` answered (`listpack`); absent when the server refused it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
}

/// What `key.inspect:read` gives: the key's details, or `gone`.
#[derive(Clone, PartialEq, Debug)]
pub enum Inspected {
    /// The key no longer exists.
    Gone,
    /// The key's details.
    Key(InspectedKey),
}

impl Serialize for Inspected {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Gone => serializer.serialize_str("gone"),
            Self::Key(key) => key.serialize(serializer),
        }
    }
}

/// `key.inspect:read`: one pipeline of `TYPE`, `PTTL`, `MEMORY USAGE` and `OBJECT ENCODING` of the key.
///
/// # Errors
/// None.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = key_of_args(args);
    let call = |command: &[&str]| {
        let mut command: Vec<Bytes> = words(command);
        command.push(asked.key.clone());
        scan_call(&asked.connection, asked.database, command)
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![call(&["TYPE"]), call(&["PTTL"]), call(&["MEMORY", "USAGE"]), call(&["OBJECT", "ENCODING"])],
        // A server that refuses MEMORY USAGE or OBJECT ENCODING still answers the other lines: `parse` says `—`.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// `key.inspect:read`: the key's details, or `gone` when `TYPE` answers `none` or `PTTL` `-2`.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn inspected(replies: &[Reply]) -> Inspected {
    let type_name = word_of(redis_reply(replies, 0)).unwrap_or_else(|| "none".to_owned());
    let left = number_of(redis_reply(replies, 1));
    if type_name == "none" || left == Some(-2.0) {
        return Inspected::Gone;
    }
    let size = redis_reply(replies, 2);
    let bytes = number_of(size);
    Inspected::Key(InspectedKey {
        type_: type_name,
        time_left: left.filter(|left| *left != -1.0),
        size: match bytes {
            Some(bytes) if !is_error_reply(size) => InspectSize::Bytes(bytes),
            _ => InspectSize::Refused,
        },
        encoding: word_of(redis_reply(replies, 3)),
    })
}

/// `key.inspect:read`: [`inspected`], as the result crosses the bridge.
///
/// # Errors
/// None.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&inspected(replies)))
}

/// `key.inspect:read`, as the runner starts it for the island.
pub const READ: ReadFeature = ReadFeature { id: INSPECT_READ_ID, request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::key::details::SETTLE_MS;
    use crate::key::testing::{cache, key_context, name, on_key, recorded_replies, sent};
    use crate::key::types::hex_of;
    use datardo_shared::engine_request::RedisReply;
    use serde_json::json;

    fn redis(replies: Vec<RedisReply>) -> Vec<Reply> {
        replies.into_iter().map(Reply::Redis).collect()
    }

    mod key_inspect {
        use super::*;

        #[test]
        fn reads_the_hash_user_7_in_one_pipeline_persistent_with_its_size_and_listpack() {
            let asked = request(
                &key_context("key.inspect", on_key(name("user:7"))),
                &json!({ "connection": cache().saved.id, "database": 15, "key": hex_of(b"user:7") }),
            )
            .unwrap();
            assert_eq!(sent(&asked), ["TYPE user:7", "PTTL user:7", "MEMORY USAGE user:7", "OBJECT ENCODING user:7"]);
            let read = inspected(&redis(recorded_replies("inspect-hash")));
            assert_json(&read, &json!({ "type": "hash", "timeLeft": null, "size": 88, "encoding": "listpack" }));
        }

        #[test]
        fn reads_only_after_the_selection_settles_for_150_ms() {
            assert_eq!(SETTLE_MS, 150);
        }

        #[test]
        fn reads_a_key_deleted_meanwhile_as_gone() {
            assert_eq!(inspected(&redis(recorded_replies("inspect-gone"))), Inspected::Gone);
        }

        #[test]
        fn reads_a_line_the_server_refused_as_refused() {
            let refused = recorded_replies("unknown-command").remove(0);
            let read = inspected(&redis(vec![
                RedisReply::Bytes(name("hash")),
                RedisReply::Number(-1.0),
                refused.clone(),
                refused,
            ]));
            assert_json(&read, &json!({ "type": "hash", "timeLeft": null, "size": "refused" }));
        }
    }
}
