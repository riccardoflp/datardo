//! Ported from `src/features/value/read-string.ts`
//! Feature: value.read-string — reads the bytes of a string: whole with `GET` when it is small, a part of 1 MB at a time
//! with `GETRANGE` when it is large, and its first 4 KB in the compact form. Each part is sent with `STRLEN` again, so
//! that a value that changed while it was read is read again from the start.

use super::format::Form;
use super::read_hash::form_arg;
use super::text::read_text;
use super::types::{
    Word, engine_read, fields_of, key_of, redis_replies, reply_bytes, reply_number, text_word, without_cut_character,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::js::{js_number_text, math_round, serialize_opt_js_number};
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// A part of a large string is 1,048,576 bytes (Datardo's choice); a string up to that is read with `GET`.
pub const PART_SIZE: f64 = 1_048_576.0;

/// Strings of up to 16,777,216 bytes can be loaded whole and edited (Datardo's choice).
pub const EDIT_LIMIT: f64 = 16_777_216.0;

/// The compact form shows the first 4,096 bytes (Datardo's choice).
pub const COMPACT_LENGTH: f64 = 4096.0;

/// What a read of a string is started with.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct StringArgs {
    /// The form.
    pub form: Form,
    /// The length read first, once known: none for the very first read, which asks `STRLEN` alone.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// Where the part starts; 0 for the first.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
}

/// The arguments of a read, from JSON.
#[must_use]
pub fn string_args(args: &Json) -> StringArgs {
    let fields = fields_of(Some(args));
    StringArgs {
        form: form_arg(args),
        length: fields.get("length").and_then(Json::as_f64),
        offset: fields.get("offset").and_then(Json::as_f64),
    }
}

/// The commands of a read: `STRLEN`, then `GET`, `GETRANGE <key> <offset> <offset + 1 MB - 1>` or
/// `GETRANGE <key> 0 4095`.
#[must_use]
pub fn string_commands(key: &[u8], asked: &StringArgs) -> Vec<Vec<Word>> {
    let key_word = || Word::Bytes(key.to_vec());
    let length = vec![text_word("STRLEN"), key_word()];
    if asked.form == Form::Compact {
        let range =
            vec![text_word("GETRANGE"), key_word(), text_word("0"), Word::Text(js_number_text(COMPACT_LENGTH - 1.0))];
        return vec![length, range];
    }
    let Some(read_length) = asked.length else {
        return vec![length];
    };
    let offset = asked.offset.unwrap_or(0.0);
    if offset == 0.0 && read_length <= PART_SIZE {
        return vec![length, vec![text_word("GET"), key_word()]];
    }
    let range = vec![
        text_word("GETRANGE"),
        key_word(),
        Word::Text(js_number_text(offset)),
        Word::Text(js_number_text(offset + PART_SIZE - 1.0)),
    ];
    vec![length, range]
}

/// Feature: value.read-string — the commands of the part asked by `args` ([`StringArgs`]).
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    Ok(ReadStart::Request(engine_read(&at, &string_commands(&at.key, &string_args(args)))))
}

/// A part of a string as read: the length now, where the part starts, its bytes, and whether the length changed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct StringPart {
    /// The length now.
    #[serde(serialize_with = "serialize_js_number")]
    pub length: f64,
    /// Where the part starts.
    #[serde(serialize_with = "serialize_js_number")]
    pub offset: f64,
    /// Its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Bytes>,
    /// The length is no longer the one read first: the value is read again from the start.
    pub changed: bool,
}

/// The length and the bytes of the part.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn string_part(replies: &[RedisReply], args: &Json) -> StringPart {
    let asked = string_args(args);
    let length = reply_number(replies.first()).unwrap_or(0.0);
    let bytes = (replies.len() > 1).then(|| Bytes(reply_bytes(replies.get(1)).unwrap_or_default()));
    StringPart {
        length,
        offset: asked.offset.unwrap_or(0.0),
        bytes,
        changed: asked.form == Form::Full && asked.length.is_some_and(|first| first != length),
    }
}

/// Feature: value.read-string — the length and the bytes of the part.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&string_part(&redis_replies(replies), args)))
}

/// Feature: value.read-string.
pub const READ_STRING: ReadFeature = ReadFeature { id: "value.read-string", request, parse, after: None };

/// A string as loaded so far.
#[derive(Clone, PartialEq, Debug)]
pub struct StringLoad {
    /// Its length.
    pub length: f64,
    /// The bytes loaded.
    pub loaded: Vec<u8>,
}

#[allow(clippy::cast_precision_loss)]
fn loaded_length(load: &StringLoad) -> f64 {
    load.loaded.len() as f64
}

/// Whether every byte is loaded.
#[must_use]
pub fn is_whole(load: &StringLoad) -> bool {
    loaded_length(load) >= load.length
}

/// Whether **Load the whole value** is offered: up to 16 MB.
#[must_use]
pub fn can_load_whole(load: &StringLoad) -> bool {
    !is_whole(load) && load.length <= EDIT_LIMIT
}

/// Whether the editor can be typed in: the value is whole and at most 16 MB.
#[must_use]
pub fn is_editable(load: &StringLoad) -> bool {
    is_whole(load) && load.length <= EDIT_LIMIT
}

/// The arguments of **Load more**: the next part; none when the value is whole.
#[must_use]
pub fn next_part(load: &StringLoad) -> Option<StringArgs> {
    (!is_whole(load)).then(|| StringArgs {
        form: Form::Full,
        length: Some(load.length),
        offset: Some(loaded_length(load)),
    })
}

/// The load after a part: the part added, or the value from the start when its length changed.
#[must_use]
pub fn with_part(load: &StringLoad, part: &StringPart) -> StringLoad {
    let bytes = part.bytes.as_ref().map(|bytes| bytes.0.clone()).unwrap_or_default();
    if part.changed || part.offset == 0.0 {
        return StringLoad { length: part.length, loaded: bytes };
    }
    let mut loaded = load.loaded.clone();
    loaded.extend(bytes);
    StringLoad { length: part.length, loaded }
}

/// The bytes the format is decided on: without the bytes of a character that the end of a part cuts.
#[must_use]
pub fn bytes_shown(load: &StringLoad) -> &[u8] {
    if is_whole(load) { &load.loaded } else { without_cut_character(&load.loaded) }
}

/// A size as the notes write it: `1 MB`, `12.4 MB`, `4 KB`, `512 bytes`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    let units = [(1_073_741_824.0, "GB"), (1_048_576.0, "MB"), (1024.0, "KB")];
    let Some((size, unit)) = units.into_iter().find(|(size, _)| bytes >= *size) else {
        return format!("{} bytes", js_number_text(bytes));
    };
    let value = math_round((bytes / size) * 10.0) / 10.0;
    format!("{} {unit}", js_number_text(value))
}

/// What the view says under the value: how much is shown, and why it cannot be edited; nothing for a whole value.
#[must_use]
pub fn string_note(load: &StringLoad, form: Form) -> Option<String> {
    if form == Form::Compact {
        return (!is_whole(load))
            .then(|| read_text::first_of_compact(&size_text(loaded_length(load)), &size_text(load.length)));
    }
    if load.length > EDIT_LIMIT {
        return Some(read_text::too_large_to_edit(&size_text(load.length)));
    }
    (!is_whole(load)).then(|| read_text::first_part_of(&size_text(loaded_length(load)), &size_text(load.length)))
}

#[cfg(test)]
mod tests {
    mod value_read_string {
        use super::super::*;
        use crate::value::testing::{KeyContext, key_context_with, read_commands, recorded_read, utf8};
        use crate::value::types::redis_replies;
        use serde_json::json;

        fn context() -> Context {
            key_context_with(
                "value.read-string",
                &KeyContext { key: Some(utf8("orders:blob")), ..KeyContext::default() },
            )
        }

        fn commands(args: &Json) -> Vec<String> {
            read_commands(&request(&context(), args).unwrap())
        }

        fn text(bytes: &[u8]) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn part_of(name: &str) -> StringPart {
            let (args, replies) = recorded_read(name);
            string_part(&redis_replies(&replies), &args)
        }

        #[test]
        fn reads_a_string_of_1_204_bytes_with_strlen_and_get_and_it_can_be_edited() {
            assert_eq!(commands(&json!({})), vec!["STRLEN orders:blob"]);
            assert_eq!(commands(&json!({ "length": 1204 })), vec!["STRLEN orders:blob", "GET orders:blob"]);
            assert!(is_editable(&StringLoad { length: 1204.0, loaded: vec![0; 1204] }));
        }

        #[test]
        fn parses_the_recorded_replies_of_a_whole_string_and_of_bytes_that_are_not_text() {
            let part = part_of("string-whole");
            assert_eq!(part.length, 5.0);
            assert_eq!(text(&part.bytes.clone().unwrap_or_default().0), "hello");
            assert!(!part.changed);
            assert_eq!(part_of("string-not-text").bytes.unwrap_or_default().0, vec![0x00, 0xff, 0x41]);
            let (args, replies) = recorded_read("string-whole");
            assert_eq!(
                parse(&replies, &args).unwrap(),
                json!({ "length": 5, "offset": 0, "bytes": { "__datardo_bytes": "aGVsbG8=" }, "changed": false })
            );
        }

        #[test]
        fn reads_the_first_mb_of_a_string_of_3_mb_read_only_with_its_note() {
            let length = 3.0 * 1_048_576.0;
            assert_eq!(
                commands(&json!({ "length": length })),
                vec!["STRLEN orders:blob", "GETRANGE orders:blob 0 1048575"]
            );
            let load = StringLoad { length, loaded: vec![0; 1_048_576] };
            assert!(!is_editable(&load));
            assert_eq!(string_note(&load, Form::Full).as_deref(), Some("Showing the first 1 MB of 3 MB."));
        }

        #[test]
        fn loads_more_from_where_the_first_part_ended_and_is_editable_once_whole() {
            let length = 3.0 * 1_048_576.0;
            let mut load = StringLoad { length, loaded: vec![0; 1_048_576] };
            let next = next_part(&load).unwrap();
            assert_eq!(to_json(&next), json!({ "form": "full", "length": 3_145_728, "offset": 1_048_576 }));
            assert_eq!(commands(&to_json(&next)), vec!["STRLEN orders:blob", "GETRANGE orders:blob 1048576 2097151"]);
            for offset in [1_048_576.0, 2_097_152.0] {
                let part = StringPart { length, offset, bytes: Some(Bytes(vec![0; 1_048_576])), changed: false };
                load = with_part(&load, &part);
            }
            assert!(is_editable(&load));
            assert_eq!(next_part(&load), None);
        }

        #[test]
        fn offers_no_load_the_whole_value_on_a_string_of_20_mb() {
            let load = StringLoad { length: 20.0 * 1_048_576.0, loaded: vec![0; 1_048_576] };
            assert!(!can_load_whole(&load));
            assert_eq!(
                string_note(&load, Form::Full).as_deref(),
                Some("This value is 20 MB: Datardo edits strings of up to 16 MB.")
            );
        }

        #[test]
        fn shows_a_part_cut_in_the_middle_of_e_without_its_first_byte_still_as_text() {
            let mut loaded = utf8("caf");
            loaded.push(0xc3);
            assert_eq!(text(bytes_shown(&StringLoad { length: 5.0, loaded })), "caf");
        }

        #[test]
        fn reads_the_start_of_the_string_in_the_compact_form() {
            assert_eq!(
                commands(&json!({ "form": "compact" })),
                vec!["STRLEN orders:blob", "GETRANGE orders:blob 0 4095"]
            );
            assert_eq!(text(&part_of("string-compact").bytes.unwrap_or_default().0), "hello");
        }

        #[test]
        fn reads_the_value_again_from_the_start_when_its_length_changed() {
            let replies = [RedisReply::Number(7.0), RedisReply::Bytes(Bytes::from_text("changed"))];
            let part = string_part(&replies, &json!({ "length": 3 * 1_048_576, "offset": 1_048_576 }));
            assert!(part.changed);
        }
    }
}
