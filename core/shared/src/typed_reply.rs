//! A reply of Redis with every RESP type kept apart, as the console's own connection reads it (`console.reply`): a bulk
//! string as bytes, an integer as a 64-bit integer, a simple string apart from a bulk one, a set apart from an array, a
//! double, a boolean and a big number as themselves. The ordinary clients give `RedisReply`, which merges some of them.
//! Ported from `src/shared/typed-reply.ts`.

use crate::engine_request::{ErrorTag, MapTag, RedisReply};
use crate::json::{BigInt, Bytes, Json};
use serde::{Deserialize, Deserializer, Serialize};

/// A reply with every RESP type kept apart.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TypedReply {
    /// A null.
    Null,
    /// An integer.
    Integer {
        /// Its value.
        value: BigInt,
    },
    /// A simple string.
    Simple {
        /// Its text.
        text: String,
    },
    /// A bulk string.
    Bulk {
        /// Its bytes.
        bytes: Bytes,
    },
    /// A verbatim string.
    Verbatim {
        /// Its format: `txt`, `mkd`.
        format: String,
        /// Its text.
        text: String,
    },
    /// A double.
    Double {
        /// Its value; `null` in JSON when it is not a finite number, as `JSON.stringify` writes it.
        #[serde(serialize_with = "crate::json::serialize_js_number", deserialize_with = "number_or_null")]
        value: f64,
    },
    /// A boolean.
    Boolean {
        /// Its value.
        value: bool,
    },
    /// A big number.
    BigNumber {
        /// Its digits.
        digits: String,
    },
    /// An error.
    Error {
        /// The server's message.
        message: String,
    },
    /// An array.
    Array {
        /// Its items.
        items: Vec<TypedReply>,
    },
    /// A set.
    Set {
        /// Its items.
        items: Vec<TypedReply>,
    },
    /// A push.
    Push {
        /// Its items.
        items: Vec<TypedReply>,
    },
    /// A map.
    Map {
        /// Its entries, in order.
        entries: Vec<(TypedReply, TypedReply)>,
    },
}

/// A number, or `null` read as `NaN`.
fn number_or_null<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(deserializer)?.unwrap_or(f64::NAN))
}

/// What the console's own connection answers to a command: the reply, and how many bytes the server sent for it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ConsoleAnswer {
    /// The reply.
    pub reply: TypedReply,
    /// More than 16 MB means that the strings of the reply were cut at 16 MB (`console.output`).
    pub bytes: u64,
}

/// Whether a value received from the engine has the form of a [`ConsoleAnswer`]: a number of bytes and an object of a
/// reply.
#[must_use]
pub fn is_console_answer(value: &Json) -> bool {
    value.get("bytes").is_some_and(Json::is_number)
        && value.get("reply").is_some_and(|reply| reply.is_object() || reply.is_array() || reply.is_null())
}

/// Whether a value received from the engine is a [`TypedReply`] of the kind error.
#[must_use]
pub fn is_error_reply(value: &Json) -> bool {
    value.get("kind").and_then(Json::as_str) == Some("error") && value.get("message").is_some_and(Json::is_string)
}

/// A reply of the console's connection in the shape the ordinary clients give ([`RedisReply`]), for what reads through
/// it without showing the reply (`console.command-flags`): strings as bytes, integers and doubles as numbers, an error
/// as its message.
#[must_use]
pub fn redis_reply_of(reply: &TypedReply) -> RedisReply {
    match reply {
        TypedReply::Null => RedisReply::Null,
        #[allow(clippy::cast_precision_loss)]
        TypedReply::Integer { value } => RedisReply::Number(value.0 as f64),
        TypedReply::Simple { text } | TypedReply::Verbatim { text, .. } => RedisReply::Bytes(Bytes::from_text(text)),
        TypedReply::Bulk { bytes } => RedisReply::Bytes(bytes.clone()),
        TypedReply::Double { value } => RedisReply::Number(*value),
        TypedReply::Boolean { value } => RedisReply::Bool(*value),
        TypedReply::BigNumber { digits } => RedisReply::Bytes(Bytes::from_text(digits)),
        TypedReply::Error { message } => RedisReply::Error { kind: ErrorTag::Error, message: message.clone() },
        TypedReply::Array { items } | TypedReply::Set { items } | TypedReply::Push { items } => {
            RedisReply::Array(items.iter().map(redis_reply_of).collect())
        }
        TypedReply::Map { entries } => RedisReply::Map {
            kind: MapTag::Map,
            entries: entries.iter().map(|(key, value)| (redis_reply_of(key), redis_reply_of(value))).collect(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::to_json;
    use serde_json::json;

    mod console_reply {
        use super::*;

        #[test]
        fn gives_what_reads_through_the_console_the_shape_of_the_ordinary_clients() {
            let reply = TypedReply::Array {
                items: vec![TypedReply::Simple { text: "OK".into() }, TypedReply::Integer { value: BigInt(2) }],
            };
            assert_eq!(
                redis_reply_of(&reply),
                RedisReply::Array(vec![RedisReply::Bytes(Bytes::from_text("OK")), RedisReply::Number(2.0)])
            );
            assert_eq!(
                redis_reply_of(&TypedReply::Error { message: "NOPERM".into() }),
                RedisReply::Error { kind: ErrorTag::Error, message: "NOPERM".into() }
            );
        }
    }

    #[test]
    fn a_typed_reply_is_the_json_of_the_window() {
        let reply = TypedReply::Map {
            entries: vec![(
                TypedReply::BigNumber { digits: "1".into() },
                TypedReply::Set { items: vec![TypedReply::Double { value: 1.0 }, TypedReply::Null] },
            )],
        };
        let expected = json!({ "kind": "map", "entries": [[
            { "kind": "big-number", "digits": "1" },
            { "kind": "set", "items": [{ "kind": "double", "value": 1 }, { "kind": "null" }] }
        ]] });
        assert_eq!(to_json(&reply), expected);
        let back: Option<TypedReply> = serde_json::from_value(expected).ok();
        assert_eq!(back, Some(reply));
        let integer = to_json(&TypedReply::Integer { value: BigInt(-3) });
        assert_eq!(integer, json!({ "kind": "integer", "value": { "__datardo_bigint": "-3" } }));
    }

    #[test]
    fn knows_an_answer_and_an_error_received_from_the_engine() {
        assert!(is_console_answer(&json!({ "reply": { "kind": "null" }, "bytes": 5 })));
        assert!(!is_console_answer(&json!({ "reply": "x", "bytes": 5 })));
        assert!(is_error_reply(&json!({ "kind": "error", "message": "ERR" })));
        assert!(!is_error_reply(&json!({ "kind": "error" })));
    }
}
