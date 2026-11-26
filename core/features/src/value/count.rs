//! Ported from `src/features/value/count.ts`
//! Feature: value.count — reads the size of a value in its own unit (bytes, fields, elements, members, entries), for
//! the key's lines and the notes of the pages. Sent in the same pipeline as the first page, and again after each write;
//! never while more pages are loaded.

use super::text::{counted, item_words, read_text};
use super::types::{
    KeyAt, ValueType, Word, engine_read, fields_of, key_of, redis_replies, reply_number, text_word, value_type_of,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadStart, Reply};
use datardo_shared::js::string_of;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// The command that counts each type.
const fn counter(type_: ValueType) -> &'static str {
    match type_ {
        ValueType::String => "STRLEN",
        ValueType::Hash => "HLEN",
        ValueType::List => "LLEN",
        ValueType::Set => "SCARD",
        ValueType::Zset => "ZCARD",
        ValueType::Stream => "XLEN",
    }
}

/// The command that counts the items of a key of a type: `HLEN user:7`.
#[must_use]
pub fn count_command(at: &KeyAt, type_: ValueType) -> Vec<Word> {
    vec![text_word(counter(type_)), Word::Bytes(at.key.clone())]
}

/// The type a Read of the area was started for: `args.type`.
///
/// # Errors
/// When `args.type` is not one of the six types.
pub fn type_arg(args: &Json) -> Decided<ValueType> {
    let type_ = fields_of(Some(args)).get("type");
    type_
        .and_then(Json::as_str)
        .and_then(value_type_of)
        .ok_or_else(|| Failure::new(format!("A value of the type {} has no count.", string_of(type_))))
}

/// Feature: value.count — `STRLEN`, `HLEN`, `LLEN`, `SCARD`, `ZCARD` or `XLEN` by `args.type`.
///
/// # Errors
/// When the feature is not started on a key, or `args.type` is not a type.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    Ok(ReadStart::Request(engine_read(&at, &[count_command(&at, type_arg(args)?)])))
}

/// What a count gives.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueCount {
    /// The count.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// The number the server answered.
#[must_use]
pub fn value_count(replies: &[RedisReply]) -> ValueCount {
    ValueCount { count: reply_number(replies.first()).unwrap_or(0.0) }
}

/// Feature: value.count — the number the server answered.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&value_count(&redis_replies(replies))))
}

/// Feature: value.count.
pub const COUNT: ReadFeature = ReadFeature { id: "value.count", request, parse, after: None };

/// The count as the key's lines show it: **1,204 bytes**, **2 fields**, **1 element**, **1,000 entries**.
#[must_use]
pub fn count_text(type_: ValueType, count: f64) -> String {
    let (one, many) = item_words(type_);
    counted(count, one, many)
}

/// The note of a table with a filter: *38 fields found of 1,204*, *1 field found of 12*.
#[must_use]
pub fn found_text(type_: ValueType, found: f64, total: f64) -> String {
    let whole = count_text(type_, total);
    // `/ \S+$/u`: the last space and the word after it.
    let total = match whole.rfind(' ') {
        Some(at) if whole.get(at + 1..).is_some_and(|word| !word.is_empty() && !word.contains(char::is_whitespace)) => {
            whole.get(..at).unwrap_or_default().to_owned()
        }
        _ => whole.clone(),
    };
    read_text::found(&count_text(type_, found), &total)
}

/// The note of the compact form: *First 20 of 1,204 fields.*
#[must_use]
pub fn first_items_text(type_: ValueType, shown_count: f64, total: f64) -> String {
    read_text::first_items(shown_count, &count_text(type_, total))
}

#[cfg(test)]
mod tests {
    mod value_count {
        use super::super::*;
        use crate::value::testing::{KeyContext, key_context, key_context_with, read_commands, recorded_read, utf8};
        use serde_json::json;

        #[test]
        fn sends_hlen_for_a_hash_and_shows_2_fields() {
            let context = key_context("value.count");
            assert_eq!(read_commands(&request(&context, &json!({ "type": "hash" })).unwrap()), vec!["HLEN user:7"]);
            assert_eq!(parse(&recorded_read("count-hash").1, &Json::Null).unwrap(), json!({ "count": 3 }));
            assert_eq!(count_text(ValueType::Hash, 2.0), "2 fields");
        }

        #[test]
        fn counts_each_type_with_its_command_and_its_word() {
            let context =
                key_context_with("value.count", &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() });
            let commands = |type_: &str| read_commands(&request(&context, &json!({ "type": type_ })).unwrap());
            assert_eq!(commands("list"), vec!["LLEN queue:mail"]);
            assert_eq!(commands("string"), vec!["STRLEN queue:mail"]);
            assert_eq!(commands("zset"), vec!["ZCARD queue:mail"]);
            assert_eq!(commands("stream"), vec!["XLEN queue:mail"]);
            assert_eq!(count_text(ValueType::List, 1.0), "1 element");
            assert_eq!(count_text(ValueType::String, 1204.0), "1,204 bytes");
            assert_eq!(count_text(ValueType::Hash, 3.0), "3 fields");
        }

        #[test]
        fn writes_the_note_of_a_filter_and_of_the_compact_form() {
            assert_eq!(found_text(ValueType::Hash, 38.0, 1204.0), "38 fields found of 1,204");
            assert_eq!(first_items_text(ValueType::Hash, 20.0, 1204.0), "First 20 of 1,204 fields.");
        }

        #[test]
        fn refuses_a_type_that_has_no_count() {
            let context = key_context("value.count");
            let failure = request(&context, &json!({ "type": "ReJSON-RL" })).unwrap_err();
            assert_eq!(failure.message, "A value of the type ReJSON-RL has no count.");
            assert_eq!(
                request(&context, &json!({})).unwrap_err().message,
                "A value of the type undefined has no count."
            );
        }
    }
}
