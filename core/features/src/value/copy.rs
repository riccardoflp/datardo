//! Ported from `src/features/value/copy.ts`
//! Feature: value.copy — puts a value, or the selected items of it, on the clipboard: as it reads, in hexadecimal, as
//! rows of cells, or as the Redis command that would write it. Items are copied as they were read; a string that is
//! not whole is read to its end first.

use super::format::{Format, decided_format, hex_pairs};
use super::quote::{QuoteWhere, quoted};
use super::read_string::{EDIT_LIMIT, PART_SIZE};
use super::text::copy_text;
use super::types::{ValueType, bytes_of, fields_of, key_of, text_of, utf8, utf8_text, value_type_of};
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, Outcome, Plan, Undo, need_read, refuse, run,
};
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How the clipboard is filled: **Copy** (a value), **As hexadecimal**, **Copy as command**, or **Copy** on rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CopyAs {
    Value,
    Hex,
    Command,
    Rows,
}

/// An item of a value as the view read it: the words of a row, in the order of the type's command.
pub type CopiedItem = Vec<Vec<u8>>;

/// The text of one value: its own text when it is shown as text or JSON, otherwise its bytes as hexadecimal pairs.
#[must_use]
pub fn value_text(bytes: &[u8]) -> String {
    if decided_format(bytes) == Format::Hex { hex_pairs(bytes) } else { utf8_text(bytes) }
}

const fn command_of(type_: ValueType) -> &'static str {
    match type_ {
        ValueType::String => "SET",
        ValueType::Hash => "HSET",
        ValueType::List => "RPUSH",
        ValueType::Set => "SADD",
        ValueType::Zset => "ZADD",
        ValueType::Stream => "XADD",
    }
}

fn words(items: &[CopiedItem]) -> String {
    items.iter().flatten().map(|word| quoted(word, QuoteWhere::Whole)).collect::<Vec<_>>().join(" ")
}

/// The lines that write the key with only these items, as `key.export-text` writes them: `HSET user:7 name Ada visits
/// 12`; a stream has one `XADD <key> <id> <field> <value> …` a entry. Items of a sorted set are `[score, member]`.
#[must_use]
pub fn command_lines(type_: ValueType, key: &[u8], items: &[CopiedItem]) -> String {
    let start = format!("{} {}", command_of(type_), quoted(key, QuoteWhere::Whole));
    if type_ == ValueType::Stream {
        items.iter().map(|item| format!("{start} {}", words(std::slice::from_ref(item)))).collect::<Vec<_>>().join("\n")
    } else {
        format!("{start} {}", words(items))
    }
}

/// The rows: one a line, the cells of a row with a tab between, each written by `value.quote`.
#[must_use]
pub fn rows_text(items: &[CopiedItem]) -> String {
    items
        .iter()
        .map(|item| item.iter().map(|cell| quoted(cell, QuoteWhere::Whole)).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn items_of(value: Option<&Json>) -> Vec<CopiedItem> {
    let Some(Json::Array(items)) = value else {
        return vec![];
    };
    items
        .iter()
        .map(|item| match item {
            Json::Array(words) => words
                .iter()
                .map(|word| bytes_of(Some(word)).unwrap_or_else(|| utf8(&text_of(Some(word), ""))))
                .collect(),
            _ => vec![],
        })
        .collect()
}

/// The string whole, or the offset of the next part to read.
enum Whole {
    Bytes(Vec<u8>),
    Next(f64),
}

/// The string whole: the bytes loaded, then the parts read since, in order; or the offset of the next part to read.
#[allow(clippy::cast_precision_loss)]
fn whole_string(answers: &Answers, length: f64) -> Whole {
    let mut whole = bytes_of(answers.get("loaded")).unwrap_or_default();
    let mut offset = whole.len() as f64;
    while offset < length {
        let key = format!("part:{}", js_number_text(offset));
        let Some(bytes) = bytes_of(fields_of(answers.get(&key)).get("bytes")) else {
            return Whole::Next(offset);
        };
        offset += if bytes.is_empty() { PART_SIZE } else { bytes.len() as f64 };
        whole.extend(bytes);
    }
    Whole::Bytes(whole)
}

fn copied(text: String) -> Outcome {
    run(Plan {
        title: copy_text::COPY_TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: copy_text::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Copy { text }],
    })
}

fn string_copy(context: &Context, answers: &Answers, as_: CopyAs) -> Decided<Outcome> {
    let length = answers.get("length").and_then(Json::as_f64).unwrap_or(0.0);
    if length > EDIT_LIMIT {
        return Ok(refuse("value.copy/too-large", copy_text::TOO_LARGE));
    }
    let whole = match whole_string(answers, length) {
        Whole::Next(offset) => {
            let key = format!("part:{}", js_number_text(offset));
            let args = json!({ "form": "full", "length": js_number(length), "offset": js_number(offset) });
            return Ok(need_read(&key, "value.read-string:part", args));
        }
        Whole::Bytes(bytes) => bytes,
    };
    if matches!(as_, CopyAs::Command | CopyAs::Rows) {
        return Ok(copied(command_lines(ValueType::String, &key_of(context)?.key, &[vec![whole]])));
    }
    Ok(copied(if as_ == CopyAs::Hex { hex_pairs(&whole) } else { value_text(&whole) }))
}

/// Feature: value.copy — `answers.as` (`value`, `hex`, `command`, `rows`) and `answers.type`; for a string,
/// `answers.loaded` and `answers.length`; for a cell, `answers.cell`; for rows, `answers.items`, each a list of words.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let as_ = match answers.get("as").and_then(Json::as_str) {
        Some("hex") => CopyAs::Hex,
        Some("command") => CopyAs::Command,
        Some("rows") => CopyAs::Rows,
        _ => CopyAs::Value,
    };
    let type_ = text_of(answers.get("type"), "string");
    if type_ == "string" && !answers.contains_key("cell") {
        return string_copy(context, answers, as_);
    }
    let cell = bytes_of(answers.get("cell"));
    let items = items_of(answers.get("items"));
    let size = cell.as_ref().map_or(0, Vec::len) + items.iter().flatten().map(Vec::len).sum::<usize>();
    #[allow(clippy::cast_precision_loss)]
    if size as f64 > EDIT_LIMIT {
        return Ok(refuse("value.copy/too-large", copy_text::TOO_LARGE));
    }
    if let Some(cell) = cell {
        return Ok(copied(if as_ == CopyAs::Hex { hex_pairs(&cell) } else { value_text(&cell) }));
    }
    if as_ == CopyAs::Command
        && let Some(type_) = value_type_of(&type_)
    {
        return Ok(copied(command_lines(type_, &key_of(context)?.key, &items)));
    }
    Ok(copied(rows_text(&items)))
}

#[cfg(test)]
mod tests {
    mod value_copy {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, bytes, hex, key_context, key_context_with, need_of, plan_of, refusal_of, utf8,
        };
        use crate::value::types::hex_of;
        use datardo_shared::json::bytes_json;

        fn copied_text(outcome: &Outcome) -> String {
            match plan_of(outcome).after.first() {
                Some(After::Copy { text }) => text.clone(),
                _ => String::new(),
            }
        }

        fn copy(context: &Context, given: Json) -> Outcome {
            plan(context, &answers(given)).unwrap()
        }

        fn on(key: &str) -> Context {
            key_context_with("value.copy", &KeyContext { key: Some(utf8(key)), ..KeyContext::default() })
        }

        #[test]
        fn copies_the_cell_ada_lovelace_without_quotes() {
            let context = key_context("value.copy");
            assert_eq!(
                copied_text(&copy(&context, json!({ "type": "hash", "cell": hex("Ada Lovelace") }))),
                "Ada Lovelace"
            );
        }

        #[test]
        fn copies_a_value_shown_as_json_as_it_is_stored() {
            let outcome = copy(&on("doc"), json!({ "type": "string", "length": 7, "loaded": hex(r#"{"a":1}"#) }));
            assert_eq!(copied_text(&outcome), r#"{"a":1}"#);
        }

        #[test]
        fn copies_00_ff_as_pairs_and_hello_as_hexadecimal() {
            let context = key_context("value.copy");
            let cell = json!({ "hex": hex_of(&bytes("00 ff")) });
            assert_eq!(copied_text(&copy(&context, json!({ "type": "hash", "cell": cell }))), "00 ff");
            assert_eq!(
                copied_text(&copy(&context, json!({ "type": "hash", "cell": hex("hello"), "as": "hex" }))),
                "68 65 6c 6c 6f"
            );
        }

        #[test]
        fn copies_the_rows_name_and_visits_of_user_7_as_a_command_and_as_two_lines() {
            let context = key_context("value.copy");
            let items = json!([[hex("name"), hex("Ada")], [hex("visits"), hex("12")]]);
            assert_eq!(
                copied_text(&copy(&context, json!({ "type": "hash", "items": items, "as": "command" }))),
                "HSET user:7 name Ada visits 12"
            );
            assert_eq!(
                copied_text(&copy(&context, json!({ "type": "hash", "items": items, "as": "rows" }))),
                "name\tAda\nvisits\t12"
            );
        }

        #[test]
        fn copies_the_string_orders_42_as_a_command() {
            let outcome = copy(
                &on("orders:42"),
                json!({ "type": "string", "length": 11, "loaded": hex("hello world"), "as": "command" }),
            );
            assert_eq!(copied_text(&outcome), r#"SET orders:42 "hello world""#);
        }

        #[test]
        fn reads_the_rest_of_a_string_of_3_mb_of_which_1_mb_is_loaded_then_copies_the_3_mb() {
            let context = key_context("value.copy");
            let length = 3 * 1_048_576;
            let loaded = json!({ "hex": "61".repeat(1_048_576) });
            assert_eq!(
                need_of(&copy(&context, json!({ "type": "string", "length": length, "loaded": loaded }))),
                json!({ "key": "part:1048576", "read": "value.read-string:part",
                        "args": { "form": "full", "length": length, "offset": 1_048_576 } })
            );
            let part = |offset: u64| json!({ "length": length, "offset": offset, "bytes": bytes_json(&[0x61; 1_048_576]), "changed": false });
            let outcome = copy(
                &context,
                json!({ "type": "string", "length": length, "loaded": loaded,
                        "part:1048576": part(1_048_576), "part:2097152": part(2_097_152) }),
            );
            assert_eq!(copied_text(&outcome).len(), length);
        }

        #[test]
        fn refuses_a_string_of_20_mb() {
            let context = key_context("value.copy");
            assert_eq!(
                refusal_of(&copy(&context, json!({ "type": "string", "length": 20 * 1_048_576 }))),
                json!({ "code": "value.copy/too-large", "message": "Too large to copy: export the key to a file instead." })
            );
        }

        #[test]
        fn works_on_a_read_only_connection() {
            let read_only = key_context_with("value.copy", &KeyContext { read_only: true, ..KeyContext::default() });
            assert_eq!(copied_text(&copy(&read_only, json!({ "type": "hash", "cell": hex("Ada") }))), "Ada");
        }

        #[test]
        fn writes_the_lines_of_each_type_as_key_export_text_does() {
            let key = utf8("k");
            assert_eq!(
                command_lines(ValueType::List, &key, &[vec![utf8("a")], vec![utf8("c d")]]),
                r#"RPUSH k a "c d""#
            );
            assert_eq!(command_lines(ValueType::Zset, &key, &[vec![utf8("1.5"), utf8("ada")]]), "ZADD k 1.5 ada");
            assert_eq!(
                command_lines(ValueType::Stream, &key, &[vec![utf8("1-0"), utf8("type"), utf8("signup")]]),
                "XADD k 1-0 type signup"
            );
        }
    }
}
