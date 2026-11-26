//! Ported from `src/features/key/import-parse.ts`
//! Feature: key.import-parse
//!
//! Reads the text of an export back into keys and their commands, and refuses anything an export would not have
//! written, so that importing a file can never run a command the user did not expect (R14.4).

use super::new::is_score;
use super::text;
use super::types::{KeyName, hex_of, name_text};
use datardo_shared::js::{js_trim, text_decode};
use datardo_shared::json::Bytes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The kind of a key in a file: one of the six types, or a key written as `RESTORE`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ImportedType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
    Restore,
}

impl ImportedType {
    /// The type as a sentence names it: `sorted set`, `restored key`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Hash => "hash",
            Self::List => "list",
            Self::Set => "set",
            Self::Zset => "sorted set",
            Self::Stream => "stream",
            Self::Restore => "restored key",
        }
    }
}

/// A command of the file, with the line it is on, counted from 1.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ImportedCommand {
    /// The line, from 1.
    pub line: usize,
    /// The command's name, in capitals, and its arguments.
    pub words: Vec<Bytes>,
}

/// A key of the file: its name, its type, and its commands in order (the union of its lines).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ImportedKey {
    /// Its name.
    pub name: KeyName,
    /// Its type.
    #[serde(rename = "type")]
    pub type_: ImportedType,
    /// Its commands, in the order of the file.
    pub commands: Vec<ImportedCommand>,
}

/// The keys of a file in the order they first appear, or the first problem with its line.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ImportedFile {
    /// The keys.
    Keys {
        /// In the order they first appear.
        keys: Vec<ImportedKey>,
    },
    /// The first problem.
    Error {
        /// Its line, from 1.
        line: usize,
        /// What the user is shown.
        message: String,
    },
}

/// A line split into arguments, or why it cannot be.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Split {
    /// The arguments.
    Words(Vec<Bytes>),
    /// A quote is not closed, or is followed by something other than a space.
    Unbalanced,
}

fn is_blank(character: Option<&char>) -> bool {
    matches!(character, Some(' ' | '\t' | '\r' | '\n'))
}

fn push_character(bytes: &mut Vec<u8>, character: char) {
    let mut buffer = [0; 4];
    bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
}

fn double_escape(following: char) -> Option<u8> {
    match following {
        'n' => Some(10),
        'r' => Some(13),
        't' => Some(9),
        'b' => Some(8),
        'a' => Some(7),
        _ => None,
    }
}

/// Two hexadecimal digits, as a byte.
fn hex_byte(first: Option<&char>, second: Option<&char>) -> Option<u8> {
    let high = first?.to_digit(16)?;
    let low = second?.to_digit(16)?;
    u8::try_from(high * 16 + low).ok()
}

/// A quoted part from `at` (the opening quote): its bytes and the place after the closing quote, or none.
fn quoted_part(characters: &[char], at: usize) -> Option<(Vec<u8>, usize)> {
    let quote = *characters.get(at)?;
    let mut bytes = Vec::new();
    let mut index = at + 1;
    while let Some(&character) = characters.get(index) {
        let following = characters.get(index + 1).copied();
        if character == quote {
            return Some((bytes, index + 1));
        }
        let hex = (quote == '"' && character == '\\' && following == Some('x'))
            .then(|| hex_byte(characters.get(index + 2), characters.get(index + 3)))
            .flatten();
        if let Some(byte) = hex {
            bytes.push(byte);
            index += 4;
        } else if character == '\\'
            && let Some(following) = following.filter(|following| quote == '"' || *following == '\'')
        {
            match double_escape(following).filter(|_| quote == '"') {
                Some(byte) => bytes.push(byte),
                None => push_character(&mut bytes, following),
            }
            index += 2;
        } else {
            push_character(&mut bytes, character);
            index += 1;
        }
    }
    None
}

/// A line split as `redis-cli` splits it: at spaces and tabs, with double and single quotes.
#[must_use]
pub fn split_arguments(line: &str) -> Split {
    let characters: Vec<char> = line.chars().collect();
    let mut words = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        if is_blank(characters.get(index)) {
            index += 1;
            continue;
        }
        let mut bytes = Vec::new();
        while let Some(&character) = characters.get(index).filter(|each| !is_blank(Some(each))) {
            if character != '"' && character != '\'' {
                push_character(&mut bytes, character);
                index += 1;
                continue;
            }
            let Some((part, next)) = quoted_part(&characters, index) else {
                return Split::Unbalanced;
            };
            if next < characters.len() && !is_blank(characters.get(next)) {
                return Split::Unbalanced;
            }
            bytes.extend(part);
            index = next;
        }
        words.push(Bytes(bytes));
    }
    Split::Words(words)
}

fn word(bytes: Option<&Bytes>) -> String {
    bytes.map_or_else(String::new, |bytes| text_decode(bytes.as_slice()))
}

fn is_pairs(count: usize) -> bool {
    count >= 2 && count.is_multiple_of(2)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The problem of a command's arguments after the key, or none: what an export would not have written.
fn arguments_problem(command: &str, rest: &[Bytes]) -> Option<String> {
    let problem = |fine: bool, message: &str| (!fine).then(|| message.to_owned());
    match command {
        "SET" => problem(rest.len() == 1, text::import_parse::SET),
        "APPEND" => problem(rest.len() == 1, text::import_parse::APPEND),
        "HSET" => problem(is_pairs(rest.len()), text::import_parse::HSET),
        "RPUSH" => problem(!rest.is_empty(), text::import_parse::RPUSH),
        "SADD" => problem(!rest.is_empty(), text::import_parse::SADD),
        "ZADD" => problem(
            is_pairs(rest.len())
                && rest.iter().enumerate().all(|(index, each)| index % 2 == 1 || is_score(&word(Some(each)))),
            text::import_parse::ZADD,
        ),
        "XADD" => xadd_problem(rest),
        "RESTORE" => problem(rest.len() == 2 && word(rest.first()) == "0", text::import_parse::RESTORE),
        "PEXPIREAT" => problem(rest.len() == 1 && all_digits(&word(rest.first())), text::import_parse::PEXPIREAT),
        _ => Some(text::import_parse::only(command)),
    }
}

fn xadd_problem(rest: &[Bytes]) -> Option<String> {
    let id = word(rest.first());
    if id == "*" {
        return Some(text::import_parse::XADD_ID.to_owned());
    }
    let full =
        id.split_once('-').is_some_and(|(milliseconds, sequence)| all_digits(milliseconds) && all_digits(sequence));
    (!(full && is_pairs(rest.len().saturating_sub(1)))).then(|| text::import_parse::XADD.to_owned())
}

fn type_of_command(command: &str) -> Option<ImportedType> {
    match command {
        "SET" | "APPEND" => Some(ImportedType::String),
        "HSET" => Some(ImportedType::Hash),
        "RPUSH" => Some(ImportedType::List),
        "SADD" => Some(ImportedType::Set),
        "ZADD" => Some(ImportedType::Zset),
        "XADD" => Some(ImportedType::Stream),
        "RESTORE" => Some(ImportedType::Restore),
        _ => None,
    }
}

struct Building {
    key: ImportedKey,
    /// The line of its `SET` or `RESTORE`.
    set_at: Option<usize>,
}

/// The keys read so far, in the order they first appear, found by their names in hexadecimal.
#[derive(Default)]
struct Keys {
    building: Vec<Building>,
    by_name: HashMap<String, usize>,
}

/// The problem of a command with the keys read so far, or none; the key it belongs to is changed when there is none.
#[allow(clippy::cast_precision_loss)]
fn add_command(keys: &mut Keys, command: &str, words: Vec<Bytes>, line: usize) -> Option<String> {
    let name = words.get(1).cloned().unwrap_or_default();
    let id = hex_of(name.as_slice());
    let known = keys.by_name.get(&id).copied();
    let imported = ImportedCommand { line, words };
    let Some(type_) = type_of_command(command) else {
        let Some(at) = known else {
            return Some(text::import_parse::no_value(&name_text(name.as_slice())));
        };
        if let Some(building) = keys.building.get_mut(at) {
            building.key.commands.push(imported);
        }
        return None;
    };
    let is_set = command == "SET" || command == "RESTORE";
    let Some(building) = known.and_then(|at| keys.building.get_mut(at)) else {
        if command == "APPEND" {
            return Some(text::import_parse::append_first(&name_text(name.as_slice())));
        }
        keys.by_name.insert(id, keys.building.len());
        keys.building.push(Building {
            key: ImportedKey { name, type_, commands: vec![imported] },
            set_at: is_set.then_some(line),
        });
        return None;
    };
    if building.key.type_ != type_ {
        return Some(text::import_parse::other_type(&name_text(name.as_slice()), building.key.type_.word()));
    }
    if let Some(set_at) = building.set_at.filter(|_| is_set) {
        return Some(text::import_parse::already_set(&name_text(name.as_slice()), set_at as f64));
    }
    building.key.commands.push(imported);
    None
}

/// The problem of one line, or none: its arguments, its command, then what it does to its key.
fn line_problem(keys: &mut Keys, line: &str, number: usize) -> Option<String> {
    let Split::Words(words) = split_arguments(line) else {
        return Some(text::import_parse::UNBALANCED.to_owned());
    };
    let command = word(words.first()).to_uppercase();
    let rest = words.get(2..).unwrap_or_default();
    let problem = arguments_problem(&command, rest);
    if problem.is_some() || words.len() < 2 {
        return problem.or_else(|| arguments_problem(&command, &[]));
    }
    let mut with_name = vec![Bytes::from_text(&command)];
    with_name.extend(words.into_iter().skip(1));
    add_command(keys, &command, with_name, number)
}

/// Feature: key.import-parse — the keys of a file, each with its type and its commands, or the first line that is not
/// one an export writes: *Line 12: only the commands Datardo exports can be imported (…): found FLUSHALL.*
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn imported_keys(file_text: &str) -> ImportedFile {
    let mut keys = Keys::default();
    for (index, raw) in file_text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if js_trim(line).is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(problem) = line_problem(&mut keys, line, index + 1) {
            return ImportedFile::Error {
                line: index + 1,
                message: text::import_parse::line((index + 1) as f64, &problem),
            };
        }
    }
    ImportedFile::Keys { keys: keys.building.into_iter().map(|building| building.key).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::key::export_text::{ExportedKey, ExportedValue, export_text};
    use crate::key::testing::{EXAMPLE_FILE, name};
    use serde_json::{Value, json};

    fn keys_of(file: ImportedFile) -> Vec<ImportedKey> {
        match file {
            ImportedFile::Keys { keys } => keys,
            ImportedFile::Error { message, .. } => panic!("{message}"),
        }
    }

    fn summary(file: &ImportedFile) -> Value {
        match file {
            ImportedFile::Error { message, .. } => json!(message),
            ImportedFile::Keys { keys } => json!(
                keys.iter()
                    .map(|key| json!({
                        "name": text_decode(key.name.as_slice()),
                        "type": key.type_,
                        "commands": key.commands.len(),
                    }))
                    .collect::<Vec<_>>()
            ),
        }
    }

    mod key_import_parse {
        use super::*;

        #[test]
        fn reads_each_file_as_its_keys_or_its_first_problem() {
            let cases = [
                ("SET a 1", json!([{ "name": "a", "type": "string", "commands": 1 }])),
                (
                    "HSET h f \"v w\"\nPEXPIREAT h 1798761600000",
                    json!([{ "name": "h", "type": "hash", "commands": 2 }]),
                ),
                ("hset h f v", json!([{ "name": "h", "type": "hash", "commands": 1 }])),
                (
                    "RPUSH q a\nSADD s m\nRPUSH q b",
                    json!([
                        { "name": "q", "type": "list", "commands": 2 },
                        { "name": "s", "type": "set", "commands": 1 },
                    ]),
                ),
                ("# comment\n\nSET a 1", json!([{ "name": "a", "type": "string", "commands": 1 }])),
                ("SET a 1 EX 10", json!("Line 1: SET needs a key and a value.")),
                ("SET a \"1", json!("Line 1: unbalanced quotes.")),
                (
                    "DEL a",
                    json!(
                        "Line 1: only the commands Datardo exports can be imported (SET, APPEND, HSET, RPUSH, SADD, ZADD, XADD, RESTORE, PEXPIREAT): found DEL."
                    ),
                ),
                ("SET a 1\nHSET a f v", json!("Line 2: a is a string earlier in the file.")),
                ("PEXPIREAT a 1798761600000", json!("Line 1: a has no value before its expiry.")),
            ];
            for (file_text, expected) in cases {
                assert_eq!(summary(&imported_keys(file_text)), expected, "{file_text:?}");
            }
        }

        #[test]
        fn reads_back_the_name_type_bytes_and_expiry_key_export_text_writes_with_quotes_line_breaks_and_bytes() {
            let written = ExportedKey {
                name: Bytes(vec![0x75, 0x73, 0x65, 0x72, 0x3a, 0xff]),
                value: ExportedValue::String { bytes: Bytes(vec![0x22, 0x0a, 0x5c, 0x00, 0xff, 0x27, 0x20]) },
                expires_at: Some(1_798_761_600_000.0),
            };
            let keys = keys_of(imported_keys(&export_text(&written).join("\n")));
            let key = &keys[0];
            assert_eq!(key.name, written.name);
            assert_eq!(key.type_, ImportedType::String);
            assert_eq!(
                key.commands.iter().map(|command| command.words.clone()).collect::<Vec<_>>(),
                [
                    vec![name("SET"), written.name.clone(), Bytes(vec![0x22, 0x0a, 0x5c, 0x00, 0xff, 0x27, 0x20])],
                    vec![name("PEXPIREAT"), written.name.clone(), name("1798761600000")],
                ]
            );
        }

        #[test]
        fn reads_the_example_of_key_export_text_as_its_five_keys() {
            let keys = keys_of(imported_keys(&format!("{EXAMPLE_FILE}\n")));
            assert_json(
                &keys.iter().map(|key| json!([text_decode(key.name.as_slice()), key.type_])).collect::<Vec<_>>(),
                &json!([
                    ["session:1", "string"],
                    ["user:7", "hash"],
                    ["queue:mail", "list"],
                    ["board", "zset"],
                    ["events", "stream"],
                ]),
            );
            assert_eq!(keys[2].commands[0].words[4], Bytes(vec![0, 0xff]));
        }

        #[test]
        fn refuses_xadd_s_f_v_with_line_1_xadd_needs_a_full_id_not() {
            assert_eq!(
                imported_keys("XADD s * f v"),
                ImportedFile::Error { line: 1, message: "Line 1: XADD needs a full ID, not *.".to_owned() }
            );
        }

        #[test]
        fn reads_a_file_that_ends_without_a_final_line_feed_to_its_last_line_and_lines_ending_with_cr_lf() {
            let keys = keys_of(imported_keys("SET a 1\r\nSET b 2"));
            assert_eq!(keys.iter().map(|key| text_decode(key.name.as_slice())).collect::<Vec<_>>(), ["a", "b"]);
        }

        #[test]
        fn refuses_a_second_set_of_the_same_key_and_flushall() {
            assert_eq!(
                summary(&imported_keys("SET a 1\nSET b 2\nSET a 3")),
                json!("Line 3: a is already set at line 1.")
            );
            let flushall = summary(&imported_keys("SET a 1\nFLUSHALL"));
            let message = flushall.as_str().unwrap_or("");
            assert!(message.starts_with("Line 2: only the commands "), "{message}");
            assert!(message.ends_with(": found FLUSHALL."), "{message}");
        }
    }

    #[test]
    fn splits_a_line_as_redis_cli_does() {
        assert_eq!(
            split_arguments("SET 'it\\'s' \"a\\tb\\x41\\q\""),
            Split::Words(vec![name("SET"), name("it's"), name("a\tbAq")])
        );
        assert_eq!(split_arguments("SET \"a\"b"), Split::Unbalanced);
        assert_eq!(split_arguments("SET 'a"), Split::Unbalanced);
        assert_eq!(split_arguments("  "), Split::Words(vec![]));
    }
}
