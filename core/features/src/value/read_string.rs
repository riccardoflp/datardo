//! Ported from `src/features/value/read-string.ts`
//! Feature: value.read-string — reads the bytes of a string: whole with `GET` when it is small, a part of 1 MB at a time
//! with `GETRANGE` when it is large, and its first 4 KB in the compact form. Each part is sent with `STRLEN` again, so
//! that a value that changed while it was read is read again from the start. The core carries the read from part to
//! part (D84): it keeps where the read is, sends the window the bytes of each part, and pauses while more is left;
//! **Load more** goes on with the next part, **Load the whole value** with every part left.

use super::format::Form;
use super::read_hash::form_arg;
use super::text::read_text;
use super::types::{
    Word, engine_read, fields_of, key_of, redis_replies, reply_bytes, reply_number, text_word, without_cut_character,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::js::{js_number_text, math_round, serialize_opt_js_number};
use datardo_shared::json::{Bytes, Json, js_number, serialize_js_number, to_json};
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

/// `value.read-string:part`: one part, as `value.copy` reads the parts of a string not loaded yet.
pub const READ_STRING_PART: ReadFeature = ReadFeature { id: "value.read-string:part", request, parse, after: None };

/// Where a read of a string is, as the arguments of its next call carry it with `length` and `offset` (D84): never
/// the bytes, which the window keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct StringCarried {
    /// The calls of the whole read.
    #[serde(default)]
    pub calls: usize,
    /// **Load the whole value**: every part left, one after the other, as far as 16 MB.
    #[serde(default)]
    pub whole: bool,
    /// The length changed while the value was read: the part read next starts it again.
    #[serde(default)]
    pub changed: bool,
}

fn carried_of(args: &Json) -> StringCarried {
    serde_json::from_value(args.clone()).unwrap_or_default()
}

/// What a part sends to the window: its bytes, where they start, the length of the value, the calls made, whether the
/// window drops what it had and starts again (the length changed), and which run of the tab it is (`tabRun`, as the
/// page gave it).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StringDelta {
    /// The bytes of the part.
    pub bytes: Bytes,
    /// Where they start: after the bytes loaded, or 0.
    #[serde(serialize_with = "serialize_js_number")]
    pub offset: f64,
    /// The length of the value.
    #[serde(serialize_with = "serialize_js_number")]
    pub length: f64,
    /// The calls of the whole read.
    pub calls: usize,
    /// The length changed while the value was read: the part starts the value again, and the window says so.
    pub changed: bool,
    /// Which run of the tab this is, as the page started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_run: Option<Json>,
}

/// The arguments of the next call: those given, with where the read is.
fn next_args(args: &Json, length: f64, offset: f64, carried: StringCarried) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    next.remove("resume");
    next.insert("length".to_owned(), js_number(length));
    next.insert("offset".to_owned(), js_number(offset));
    if let Json::Object(carried) = to_json(&carried) {
        next.extend(carried);
    }
    Json::Object(next)
}

/// Feature: value.read-string — what a part sends and what follows it. A length that changed, or a first read that
/// asked `STRLEN` alone, sends nothing and reads from the start with the length now. Otherwise the part goes to the
/// window; then the read ends when every byte is read (or in the compact form), goes on at once with **Load the whole
/// value** up to 16 MB, and pauses otherwise: **Load more** goes on from there.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let Ok(part) = serde_json::from_value::<StringPart>(result.clone()) else {
        return ReadStep { delta: Json::Null, next: ReadNext::End };
    };
    let asked = string_args(args);
    let carried = carried_of(args);
    let calls = carried.calls + 1;
    let Some(bytes) = part.bytes.filter(|_| !part.changed) else {
        let again = StringCarried { calls, changed: carried.changed || part.changed, ..carried };
        return ReadStep { delta: Json::Null, next: ReadNext::Continue(next_args(args, part.length, 0.0, again)) };
    };
    let end = part.offset + bytes.0.len() as f64;
    let read_all = bytes.0.is_empty() || end >= part.length;
    let delta = StringDelta {
        bytes,
        offset: part.offset,
        length: part.length,
        calls,
        changed: carried.changed,
        tab_run: args.get("tabRun").cloned(),
    };
    let carried = StringCarried { calls, changed: false, ..carried };
    let next = if asked.form == Form::Compact || read_all {
        ReadNext::End
    } else if carried.whole && part.length <= EDIT_LIMIT {
        ReadNext::Continue(next_args(args, part.length, end, carried))
    } else {
        ReadNext::Pause(next_args(args, part.length, end, StringCarried { whole: false, ..carried }))
    };
    ReadStep { delta: to_json(&delta), next }
}

/// `value.read-string`: the parts of a string, part after part in the core (D84).
pub const READ_STRING: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.read-string", request, parse, after: None }, next };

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

        const MB: f64 = 1_048_576.0;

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

        /// The replies of a call on a string of `length` bytes: its length, then the bytes the call asks.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        fn replies_of(args: &Json, length: f64) -> Vec<RedisReply> {
            let asked = string_args(args);
            let mut replies = vec![RedisReply::Number(length)];
            if asked.form == Form::Compact || asked.length.is_some() {
                let offset = asked.offset.unwrap_or(0.0);
                let most = if asked.form == Form::Compact { COMPACT_LENGTH } else { PART_SIZE };
                let whole = asked.form == Form::Full && offset == 0.0 && asked.length.is_some_and(|it| it <= PART_SIZE);
                let size = if whole { length } else { (length - offset).clamp(0.0, most) };
                replies.push(RedisReply::Bytes(Bytes(vec![0x61; size as usize])));
            }
            replies
        }

        /// The calls of a read from `args`, as the runner makes them on a string of `length` bytes, until it pauses or
        /// ends: the commands of each call, the parts sent, and what comes after.
        fn run(args: &Json, length: f64) -> (Vec<Vec<String>>, Vec<StringDelta>, ReadNext) {
            let (mut sent, mut parts, mut args) = (vec![], vec![], args.clone());
            for _ in 0..10 {
                sent.push(commands(&args));
                let part = string_part(&replies_of(&args, length), &args);
                let step = next(&context(), &to_json(&part), &args);
                if !step.delta.is_null() {
                    parts.push(serde_json::from_value(step.delta).unwrap());
                }
                match step.next {
                    ReadNext::Continue(more) => args = more,
                    other => return (sent, parts, other),
                }
            }
            panic!("more than 10 calls");
        }

        /// The arguments of a resume, as the runner makes them: those kept, `resume: true`, and those given over them.
        fn resumed(kept: &ReadNext, given: &Json) -> Json {
            let ReadNext::Pause(kept) = kept else { panic!("not paused: {kept:?}") };
            let mut more = kept.clone();
            more["resume"] = json!(true);
            for (name, value) in given.as_object().unwrap() {
                more[name] = value.clone();
            }
            more
        }

        /// The last command of each call: the one that reads the bytes.
        fn ranges(sent: &[Vec<String>]) -> Vec<String> {
            sent.iter().map(|commands| commands.last().cloned().unwrap_or_default()).collect()
        }

        #[test]
        fn reads_a_string_of_1_204_bytes_with_strlen_and_get_and_it_can_be_edited() {
            let (sent, parts, end) = run(&json!({ "form": "full", "length": 1204, "tabRun": 2 }), 1204.0);
            assert_eq!(sent, [["STRLEN orders:blob", "GET orders:blob"]]);
            assert_eq!(parts.len(), 1);
            assert_eq!((parts[0].offset, parts[0].bytes.0.len()), (0.0, 1204));
            assert_eq!(parts[0].tab_run, Some(json!(2)));
            assert_eq!(end, ReadNext::End);
            assert!(is_editable(&StringLoad { length: 1204.0, loaded: parts[0].bytes.0.clone() }));
            // Started without the length, it asks `STRLEN` alone first.
            let (sent, parts, _) = run(&json!({ "form": "full" }), 1204.0);
            assert_eq!(sent, [vec!["STRLEN orders:blob"], vec!["STRLEN orders:blob", "GET orders:blob"]]);
            assert_eq!(parts.len(), 1);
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
            let length = 3.0 * MB;
            let (sent, parts, paused) = run(&json!({ "form": "full", "length": length }), length);
            assert_eq!(sent, [["STRLEN orders:blob", "GETRANGE orders:blob 0 1048575"]]);
            assert!(matches!(paused, ReadNext::Pause(_)));
            let load = StringLoad { length, loaded: parts[0].bytes.0.clone() };
            assert!(!is_editable(&load));
            assert!(can_load_whole(&load));
            assert_eq!(string_note(&load, Form::Full).as_deref(), Some("Showing the first 1 MB of 3 MB."));
        }

        #[test]
        fn load_more_reads_the_next_part_from_where_the_first_ended() {
            let length = 3.0 * MB;
            let (_, _, paused) = run(&json!({ "form": "full", "length": length, "tabRun": 1 }), length);
            let (sent, parts, paused) = run(&resumed(&paused, &json!({ "tabRun": 1 })), length);
            assert_eq!(ranges(&sent), ["GETRANGE orders:blob 1048576 2097151"]);
            assert_eq!((parts[0].offset, parts[0].calls, parts[0].changed), (MB, 2, false));
            assert!(matches!(paused, ReadNext::Pause(_)));
        }

        #[test]
        fn load_the_whole_value_sends_the_two_parts_left_each_as_it_comes_and_the_editor_can_then_be_edited() {
            let length = 3.0 * MB;
            let (_, first, paused) = run(&json!({ "form": "full", "length": length }), length);
            let (sent, parts, end) = run(&resumed(&paused, &json!({ "whole": true })), length);
            assert_eq!(ranges(&sent), ["GETRANGE orders:blob 1048576 2097151", "GETRANGE orders:blob 2097152 3145727"]);
            assert_eq!(parts.iter().map(|part| part.offset).collect::<Vec<_>>(), [MB, 2.0 * MB]);
            assert_eq!(end, ReadNext::End);
            let loaded: Vec<u8> = first.iter().chain(&parts).flat_map(|part| part.bytes.0.clone()).collect();
            assert!(is_editable(&StringLoad { length, loaded }));
        }

        #[test]
        fn offers_no_load_the_whole_value_on_a_string_of_20_mb() {
            let length = 20.0 * MB;
            let (_, first, paused) = run(&json!({ "form": "full", "length": length }), length);
            let load = StringLoad { length, loaded: first[0].bytes.0.clone() };
            assert!(!can_load_whole(&load));
            assert_eq!(
                string_note(&load, Form::Full).as_deref(),
                Some("This value is 20 MB: Datardo edits strings of up to 16 MB.")
            );
            // Asked all the same, it reads one part and pauses.
            let (sent, _, paused) = run(&resumed(&paused, &json!({ "whole": true })), length);
            assert_eq!(sent.len(), 1);
            assert!(matches!(paused, ReadNext::Pause(_)));
        }

        #[test]
        fn shows_a_part_cut_in_the_middle_of_e_without_its_first_byte_still_as_text() {
            let mut loaded = utf8("caf");
            loaded.push(0xc3);
            assert_eq!(text(bytes_shown(&StringLoad { length: 5.0, loaded })), "caf");
        }

        #[test]
        fn reads_the_start_of_the_string_in_the_compact_form() {
            let (sent, parts, end) = run(&json!({ "form": "compact" }), 3.0 * MB);
            assert_eq!(sent, [["STRLEN orders:blob", "GETRANGE orders:blob 0 4095"]]);
            assert_eq!((parts[0].bytes.0.len(), parts[0].length), (4096, 3.0 * MB));
            assert_eq!(end, ReadNext::End);
            assert_eq!(text(&part_of("string-compact").bytes.unwrap_or_default().0), "hello");
        }

        #[test]
        fn reads_the_value_again_from_the_start_when_its_length_changed() {
            let replies = [RedisReply::Number(7.0), RedisReply::Bytes(Bytes::from_text("changed"))];
            let part = string_part(&replies, &json!({ "length": 3 * 1_048_576, "offset": 1_048_576 }));
            assert!(part.changed);
            let length = 3.0 * MB;
            let (_, _, paused) = run(&json!({ "form": "full", "length": length }), length);
            let (sent, parts, end) = run(&resumed(&paused, &json!({})), 7.0);
            assert_eq!(ranges(&sent), ["GETRANGE orders:blob 1048576 2097151", "GET orders:blob"]);
            assert_eq!(parts.len(), 1);
            assert_eq!((parts[0].offset, parts[0].length, parts[0].changed), (0.0, 7.0, true));
            assert_eq!(end, ReadNext::End);
        }

        #[test]
        fn a_part_crosses_the_bridge_with_its_bytes_and_the_run_of_its_tab() {
            let args = json!({ "form": "full", "length": 5, "tabRun": 3 });
            let (_, replies) = recorded_read("string-whole");
            let step = next(&context(), &parse(&replies, &args).unwrap(), &args);
            assert_eq!(
                step.delta,
                json!({ "bytes": { "__datardo_bytes": "aGVsbG8=" }, "offset": 0, "length": 5, "calls": 1,
                        "changed": false, "tabRun": 3 })
            );
            assert_eq!(step.next, ReadNext::End);
        }
    }
}
