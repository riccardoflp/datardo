//! Ported from `src/features/key/export-text.ts`
//! Feature: key.export-text
//!
//! The format of an exported key (D37): the Redis commands that create it again, one a line, with its type, its bytes
//! and its expiry, every argument written by `value.quote`, so that Datardo and `redis-cli` read the same bytes back.

use super::types::{KeyName, quoted};
use datardo_shared::js::js_number_text;
use datardo_shared::json::Bytes;
use serde::{Deserialize, Serialize};

/// A pair of a field and a value, of a hash or of a stream's entry.
pub type BytePair = (Bytes, Bytes);

/// An entry of a stream: its ID (`1700000000000-0`) and its fields.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct StreamEntry {
    /// Its ID.
    pub id: String,
    /// Its fields and values.
    pub fields: Vec<BytePair>,
}

/// The value of a key, its items in the order the server gave them. In JSON, the field `type` says which.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ExportedValue {
    /// A string.
    String {
        /// Its bytes.
        bytes: Bytes,
    },
    /// A hash.
    Hash {
        /// Its fields and values.
        pairs: Vec<BytePair>,
    },
    /// A list.
    List {
        /// Its elements.
        elements: Vec<Bytes>,
    },
    /// A set.
    Set {
        /// Its members.
        members: Vec<Bytes>,
    },
    /// A sorted set: each member with its score as the server gave it: `1.5`, `3`, `inf`, `-inf`.
    Zset {
        /// Its members and scores.
        members: Vec<(Bytes, String)>,
    },
    /// A stream.
    Stream {
        /// Its entries.
        entries: Vec<StreamEntry>,
    },
    /// What `DUMP` answered, for a key of a module's type and a stream without entries.
    Dump {
        /// The payload.
        payload: Bytes,
    },
}

/// One key to export.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedKey {
    /// Its name.
    pub name: KeyName,
    /// Its value.
    pub value: ExportedValue,
    /// The date of expiry in milliseconds since 1970 UTC; absent for a persistent key.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "datardo_shared::js::serialize_opt_js_number"
    )]
    pub expires_at: Option<f64>,
}

/// A string longer than this is written as `SET` and `APPEND` parts of this size (Datardo's choice).
pub const STRING_PART: usize = 1_048_576;

/// At most this many pairs, elements or members a line (Datardo's choice).
pub const ITEMS_PER_LINE: usize = 100;

/// A word of a line: a command's name written as it is, or bytes written by `value.quote`.
enum Word<'a> {
    Bare(&'a str),
    Quoted(&'a [u8]),
}

fn line(words: &[Word<'_>]) -> String {
    words
        .iter()
        .map(|word| match word {
            Word::Bare(text) => (*text).to_owned(),
            Word::Quoted(bytes) => quoted(bytes),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn in_lines<'a, Item>(items: &'a [Item], head: &[Word<'a>], words: impl Fn(&'a Item) -> Vec<Word<'a>>) -> Vec<String> {
    items
        .chunks(ITEMS_PER_LINE)
        .map(|part| {
            let mut all: Vec<Word<'a>> = head.iter().map(copy_word).collect();
            all.extend(part.iter().flat_map(&words));
            line(&all)
        })
        .collect()
}

fn copy_word<'a>(word: &Word<'a>) -> Word<'a> {
    match word {
        Word::Bare(text) => Word::Bare(text),
        Word::Quoted(bytes) => Word::Quoted(bytes),
    }
}

fn string_lines(name: &[u8], bytes: &[u8]) -> Vec<String> {
    let mut parts = bytes.chunks(STRING_PART);
    let first = parts.next().unwrap_or_default();
    let mut lines = vec![line(&[Word::Bare("SET"), Word::Quoted(name), Word::Quoted(first)])];
    lines.extend(parts.map(|part| line(&[Word::Bare("APPEND"), Word::Quoted(name), Word::Quoted(part)])));
    lines
}

fn value_lines(name: &[u8], value: &ExportedValue) -> Vec<String> {
    match value {
        ExportedValue::String { bytes } => string_lines(name, bytes.as_slice()),
        ExportedValue::Hash { pairs } => in_lines(pairs, &[Word::Bare("HSET"), Word::Quoted(name)], |(field, each)| {
            vec![Word::Quoted(field.as_slice()), Word::Quoted(each.as_slice())]
        }),
        ExportedValue::List { elements } => in_lines(elements, &[Word::Bare("RPUSH"), Word::Quoted(name)], |element| {
            vec![Word::Quoted(element.as_slice())]
        }),
        ExportedValue::Set { members } => {
            in_lines(members, &[Word::Bare("SADD"), Word::Quoted(name)], |member| vec![Word::Quoted(member.as_slice())])
        }
        ExportedValue::Zset { members } => {
            in_lines(members, &[Word::Bare("ZADD"), Word::Quoted(name)], |(member, score)| {
                vec![Word::Quoted(score.as_bytes()), Word::Quoted(member.as_slice())]
            })
        }
        ExportedValue::Stream { entries } => entries
            .iter()
            .map(|entry| {
                let mut words = vec![Word::Bare("XADD"), Word::Quoted(name), Word::Quoted(entry.id.as_bytes())];
                for (field, each) in &entry.fields {
                    words.extend([Word::Quoted(field.as_slice()), Word::Quoted(each.as_slice())]);
                }
                line(&words)
            })
            .collect(),
        ExportedValue::Dump { payload } => {
            vec![line(&[Word::Bare("RESTORE"), Word::Quoted(name), Word::Bare("0"), Word::Quoted(payload.as_slice())])]
        }
    }
}

/// A score as the server gives it in RESP3, a number, written as `ZADD` reads it back: `1.5`, `3`, `inf`, `-inf`.
#[must_use]
pub fn score_text(score: f64) -> String {
    if score.is_nan() {
        return "nan".to_owned();
    }
    if score == f64::INFINITY {
        "inf".to_owned()
    } else if score == f64::NEG_INFINITY {
        "-inf".to_owned()
    } else {
        js_number_text(score)
    }
}

/// Feature: key.export-text — the lines of one key: its value as `SET`, `HSET`, `RPUSH`, `SADD`, `ZADD`, `XADD` or
/// `RESTORE` lines, then `PEXPIREAT` when it has an expiry.
#[must_use]
pub fn export_text(key: &ExportedKey) -> Vec<String> {
    let mut lines = value_lines(key.name.as_slice(), &key.value);
    if let Some(expires_at) = key.expires_at {
        lines.push(line(&[
            Word::Bare("PEXPIREAT"),
            Word::Quoted(key.name.as_slice()),
            Word::Bare(&js_number_text(expires_at)),
        ]));
    }
    lines
}

/// The text of a file of keys, in the order given: UTF-8, a line feed after each line, no heading.
#[must_use]
pub fn export_file_text(keys: &[ExportedKey]) -> String {
    keys.iter().flat_map(export_text).map(|each| format!("{each}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::testing::{EXAMPLE_FILE, example_keys, name};

    mod key_export_text {
        use super::*;

        #[test]
        fn gives_the_keys_of_the_example_exactly_the_six_lines_of_the_card() {
            assert_eq!(export_file_text(&example_keys()), format!("{EXAMPLE_FILE}\n"));
        }

        #[test]
        fn writes_a_hash_of_250_fields_as_three_hset_lines_of_100_100_and_50_pairs() {
            let pairs = (0..250).map(|index| (name(&format!("f{index}")), name("v"))).collect();
            let lines =
                export_text(&ExportedKey { name: name("h"), value: ExportedValue::Hash { pairs }, expires_at: None });
            assert_eq!(lines.iter().map(|line| (line.split(' ').count() - 2) / 2).collect::<Vec<_>>(), [100, 100, 50]);
            assert!(lines.iter().all(|line| line.starts_with("HSET h ")));
        }

        #[test]
        fn writes_a_string_of_2_500_000_bytes_as_one_set_and_two_append_lines() {
            let lines = export_text(&ExportedKey {
                name: name("big"),
                value: ExportedValue::String { bytes: Bytes(vec![0; 2_500_000]) },
                expires_at: None,
            });
            assert_eq!(
                lines.iter().map(|line| line.split(' ').next().unwrap_or("")).collect::<Vec<_>>(),
                ["SET", "APPEND", "APPEND"]
            );
        }

        #[test]
        fn writes_a_value_with_a_line_feed_with_n_on_one_line() {
            let lines = export_text(&ExportedKey {
                name: name("s"),
                value: ExportedValue::String { bytes: name("one\ntwo") },
                expires_at: None,
            });
            assert_eq!(lines, ["SET s \"one\\ntwo\""]);
        }

        #[test]
        fn writes_no_pexpireat_line_for_a_persistent_key() {
            let lines = export_text(&ExportedKey {
                name: name("s"),
                value: ExportedValue::String { bytes: name("x") },
                expires_at: None,
            });
            assert!(!lines.iter().any(|line| line.starts_with("PEXPIREAT")));
        }

        #[test]
        fn writes_a_member_with_the_score_inf_as_zadd_board_inf_ada() {
            let lines = export_text(&ExportedKey {
                name: name("board"),
                value: ExportedValue::Zset { members: vec![(name("ada"), "inf".to_owned())] },
                expires_at: None,
            });
            assert_eq!(lines, ["ZADD board inf ada"]);
        }

        #[test]
        fn writes_a_key_of_a_module_type_and_a_stream_without_entries_as_restore_with_the_payload_of_dump() {
            let lines = export_text(&ExportedKey {
                name: name("doc"),
                value: ExportedValue::Dump { payload: Bytes(vec![7, 0x41]) },
                expires_at: None,
            });
            assert_eq!(lines, ["RESTORE doc 0 \"\\x07A\""]);
        }
    }
}
