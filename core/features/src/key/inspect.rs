//! Ported from `src/features/key/inspect.ts`
//! Feature: key.inspect
//!
//! Shows the selected key in the inspector island: what it is, when it expires, how much it takes, and its value in
//! short. 150 ms after the selection settles, one pipeline reads `TYPE`, `PTTL`, `MEMORY USAGE` and `OBJECT ENCODING`
//! (`key.inspect:read`); the value is `value.show`'s, in its compact form.
//!
//! The TypeScript wrote the date of expiry in the local time of its process; here the zone is given in
//! [`InspectState::zone`].

use super::format_expiry::joined_expiry_text;
use super::scan::scan_call;
use super::text;
use super::types::{
    KeyName, KeyType, is_error_reply, is_known_type, key_of_args, name_text, number_of, redis_reply, type_label,
    word_of, words,
};
use crate::connection::overview::size_text;
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::{Bytes, Json, js_number, to_json};
use datardo_shared::zone::LocalZone;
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

/// What the island has of the key: reading, gone, read, or the server's error.
#[derive(Clone, PartialEq, Debug)]
pub enum InspectRead {
    /// It is read.
    Loading,
    /// It no longer exists.
    Gone,
    /// It was read.
    Loaded {
        /// What was read.
        key: InspectedKey,
        /// When, in milliseconds since 1970.
        read_at: f64,
    },
    /// The server's error.
    Failed {
        /// Its message.
        error: String,
    },
}

/// What the island is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct InspectState {
    /// The key's name.
    pub name: KeyName,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// What was read.
    pub read: InspectRead,
    /// The clock, counted again every second.
    pub now: f64,
    /// The local time zone the date of expiry is written in.
    pub zone: LocalZone,
}

/// A button of the island, with the identifier of its control.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct InspectButton {
    /// Its text.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// The identifier of its control.
    pub element: String,
}

/// A line of the island: a label, its value, a tooltip, and the buttons beside it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct InspectLine {
    /// Its label.
    pub label: String,
    /// Its value.
    pub value: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// The buttons beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<InspectButton>>,
}

/// The value of the island: `value.show` compact, or the line of a key of a module's type.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum InspectValue {
    /// `value.show`, compact.
    Value,
    /// A key of a module's type.
    Module {
        /// What the island says of it.
        text: String,
    },
}

/// What the island shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectView {
    /// The key's name.
    pub name: String,
    /// **Copy name**.
    pub copy_name: InspectButton,
    /// The text of a key that is gone, and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Whether it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loading: Option<bool>,
    /// The lines.
    pub lines: Vec<InspectLine>,
    /// The value: `value.show` compact, or the line of a key of a module's type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<InspectValue>,
    /// The buttons.
    pub buttons: Vec<InspectButton>,
}

fn button(label: &str, feature: &str, element: &str) -> InspectButton {
    InspectButton { label: label.to_owned(), feature: feature.to_owned(), element: element.to_owned() }
}

fn write_buttons(read_only: bool) -> Vec<InspectButton> {
    let open = button(text::inspect::OPEN, "key.open", "key.open@inspector");
    if read_only {
        vec![open]
    } else {
        vec![
            open,
            button(text::inspect::RENAME, "key.rename", "key.rename@inspector"),
            button(text::inspect::COPY, "key.copy", "key.copy@inspector"),
            button(text::inspect::DELETE, "key.delete", "key.delete@inspector"),
        ]
    }
}

fn line(label: &str, value: String) -> InspectLine {
    InspectLine { label: label.to_owned(), value, tooltip: None, buttons: None }
}

fn expiry_line(key: &InspectedKey, read_at: f64, state: &InspectState) -> InspectLine {
    let expires_at = key.time_left.map(|left| read_at + left);
    let mut buttons = Vec::new();
    if !state.read_only {
        buttons.push(button(text::inspect::SET_EXPIRY, "key.set-expiry", "key.set-expiry@inspector"));
        if expires_at.is_some() {
            buttons.push(button(text::inspect::PERSIST, "key.persist", "key.persist@inspector"));
        }
    }
    InspectLine {
        label: text::inspect::EXPIRY.to_owned(),
        value: joined_expiry_text(expires_at, state.now, &state.zone),
        tooltip: None,
        buttons: (!buttons.is_empty()).then_some(buttons),
    }
}

fn loaded_lines(key: &InspectedKey, read_at: f64, state: &InspectState) -> Vec<InspectLine> {
    vec![
        line(text::inspect::TYPE, type_label(&key.type_)),
        expiry_line(key, read_at, state),
        InspectLine {
            label: text::inspect::SIZE.to_owned(),
            value: match key.size {
                InspectSize::Refused => text::inspect::REFUSED.to_owned(),
                InspectSize::Bytes(bytes) => size_text(bytes),
            },
            tooltip: Some(text::inspect::SIZE_TOOLTIP.to_owned()),
            buttons: None,
        },
        line(text::inspect::ENCODING, key.encoding.clone().unwrap_or_else(|| text::inspect::REFUSED.to_owned())),
    ]
}

/// The lines while the key is read: their labels at once, so that the island does not grow when they come.
fn loading_lines() -> Vec<InspectLine> {
    [text::inspect::TYPE, text::inspect::EXPIRY, text::inspect::SIZE, text::inspect::ENCODING]
        .into_iter()
        .map(|label| line(label, String::new()))
        .collect()
}

/// Feature: key.inspect — the island for one selected key, in its states: loading, gone, read, of a module's type.
#[must_use]
pub fn view(state: &InspectState) -> InspectView {
    let name = name_text(state.name.as_slice());
    let base = InspectView {
        name: name.clone(),
        copy_name: button(text::inspect::COPY_NAME, "key.copy-name", "key.copy-name@inspector"),
        message: None,
        loading: None,
        lines: vec![],
        value: None,
        buttons: vec![],
    };
    match &state.read {
        InspectRead::Gone => InspectView { message: Some(text::gone(&name)), ..base },
        InspectRead::Loading => {
            InspectView { loading: Some(true), lines: loading_lines(), buttons: write_buttons(state.read_only), ..base }
        }
        InspectRead::Failed { error } => {
            InspectView { message: Some(error.clone()), buttons: write_buttons(state.read_only), ..base }
        }
        InspectRead::Loaded { key, read_at } => InspectView {
            lines: loaded_lines(key, *read_at, state),
            value: Some(if is_known_type(&key.type_) {
                InspectValue::Value
            } else {
                InspectValue::Module { text: text::module_value(&key.type_) }
            }),
            buttons: write_buttons(state.read_only),
            ..base
        },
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
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::details::SETTLE_MS;
    use crate::key::testing::{cache, key_context, name, on_key, recorded_replies, sent};
    use crate::key::types::hex_of;
    use datardo_shared::engine_request::RedisReply;
    use serde_json::json;
    use std::collections::BTreeMap;

    /// 2026-11-18 12:00:00 in the local time zone, UTC in the tests.
    const NOON: f64 = 1_795_003_200_000.0;

    fn loaded(read: InspectRead) -> InspectState {
        InspectState { name: name("user:7"), read_only: false, read, now: NOON, zone: LocalZone::UTC }
    }

    fn key(type_: &str, time_left: Option<f64>, size: f64, encoding: Option<&str>) -> InspectedKey {
        InspectedKey {
            type_: type_.to_owned(),
            time_left,
            size: InspectSize::Bytes(size),
            encoding: encoding.map(str::to_owned),
        }
    }

    fn values(state: &InspectState) -> BTreeMap<String, String> {
        view(state).lines.into_iter().map(|line| (line.label, line.value)).collect()
    }

    fn buttons(state: &InspectState) -> Vec<String> {
        let shown = view(state);
        let mut labels = vec![shown.copy_name.label.clone()];
        for line in &shown.lines {
            labels.extend(line.buttons.iter().flatten().map(|each| each.label.clone()));
        }
        labels.extend(shown.buttons.iter().map(|each| each.label.clone()));
        labels
    }

    fn redis(replies: Vec<RedisReply>) -> Vec<Reply> {
        replies.into_iter().map(Reply::Redis).collect()
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(label, value)| ((*label).to_owned(), (*value).to_owned())).collect()
    }

    mod key_inspect {
        use super::*;

        #[test]
        fn reads_the_hash_user_7_in_one_pipeline_and_shows_hash_persistent_its_size_and_listpack() {
            let asked = request(
                &key_context("key.inspect", on_key(name("user:7"))),
                &json!({ "connection": cache().saved.id, "database": 15, "key": hex_of(b"user:7") }),
            )
            .unwrap();
            assert_eq!(sent(&asked), ["TYPE user:7", "PTTL user:7", "MEMORY USAGE user:7", "OBJECT ENCODING user:7"]);
            let read = inspected(&redis(recorded_replies("inspect-hash")));
            assert_json(&read, &json!({ "type": "hash", "timeLeft": null, "size": 88, "encoding": "listpack" }));
            let Inspected::Key(key) = read else { panic!("Expected a key.") };
            let state = loaded(InspectRead::Loaded { key, read_at: NOON });
            assert_eq!(
                values(&state),
                map(&[("Type", "Hash"), ("Expiry", "Persistent"), ("Size", "88 B"), ("Encoding", "listpack")])
            );
            assert_eq!(view(&state).value, Some(InspectValue::Value));
        }

        #[test]
        fn shows_the_name_and_the_labels_of_the_lines_at_once_while_the_key_is_read_so_that_the_island_does_not_grow() {
            let reading = loaded(InspectRead::Loading);
            assert_eq!(view(&reading).loading, Some(true));
            assert_eq!(values(&reading), map(&[("Type", ""), ("Expiry", ""), ("Size", ""), ("Encoding", "")]));
        }

        #[test]
        fn counts_the_time_left_again_every_second_from_the_date_read() {
            let state =
                loaded(InspectRead::Loaded { key: key("string", Some(7_500_000.0), 64.0, None), read_at: NOON });
            assert_eq!(values(&state)["Expiry"], "in 2 h 5 min · 2026-11-18 14:05:00");
            let later = InspectState { now: NOON + 1000.0, ..state };
            assert_eq!(values(&later)["Expiry"], "in 2 h 4 min · 2026-11-18 14:05:00");
        }

        #[test]
        fn reads_only_after_the_selection_settles_for_150_ms() {
            assert_eq!(SETTLE_MS, 150);
        }

        #[test]
        fn shows_of_a_key_deleted_meanwhile_only_that_it_no_longer_exists() {
            assert_eq!(inspected(&redis(recorded_replies("inspect-gone"))), Inspected::Gone);
            let shown = view(&InspectState { name: name("orders:42"), ..loaded(InspectRead::Gone) });
            assert_eq!(
                shown.message.as_deref(),
                Some("The key orders:42 no longer exists: it was deleted or it expired.")
            );
            assert!(shown.lines.is_empty());
            assert!(shown.buttons.is_empty());
        }

        #[test]
        fn shows_the_type_expiry_size_and_encoding_of_a_rejson_rl_key_and_that_its_value_is_not_shown() {
            let state = loaded(InspectRead::Loaded { key: key("ReJSON-RL", None, 1228.0, Some("raw")), read_at: NOON });
            assert_eq!(
                values(&state),
                map(&[("Type", "ReJSON-RL"), ("Expiry", "Persistent"), ("Size", "1.2 KB"), ("Encoding", "raw")])
            );
            assert_json(
                &view(&state).value,
                &json!({ "kind": "module", "text": "Datardo does not show values of the type ReJSON-RL yet." }),
            );
        }

        #[test]
        fn has_only_copy_name_and_open_in_a_tab_on_a_read_only_connection() {
            let state = InspectState {
                read_only: true,
                ..loaded(InspectRead::Loaded { key: key("hash", Some(90_000.0), 88.0, None), read_at: NOON })
            };
            assert_eq!(buttons(&state), ["Copy name", "Open in a tab"]);
            assert_eq!(
                buttons(&InspectState { read_only: false, ..state }),
                ["Copy name", "Set expiry…", "Make persistent", "Open in a tab", "Rename…", "Copy to…", "Delete key…"]
            );
        }

        #[test]
        fn shows_persistent_once_read_again_after_make_persistent() {
            let before = loaded(InspectRead::Loaded { key: key("hash", Some(90_000.0), 88.0, None), read_at: NOON });
            let after = loaded(InspectRead::Loaded { key: key("hash", None, 88.0, None), read_at: NOON });
            assert_ne!(values(&before)["Expiry"], "Persistent");
            assert_eq!(values(&after)["Expiry"], "Persistent");
            assert!(!buttons(&after).iter().any(|label| label == "Make persistent"));
        }

        #[test]
        fn writes_for_a_line_the_server_refused() {
            let refused = recorded_replies("unknown-command").remove(0);
            let read = inspected(&redis(vec![
                RedisReply::Bytes(name("hash")),
                RedisReply::Number(-1.0),
                refused.clone(),
                refused,
            ]));
            assert_json(&read, &json!({ "type": "hash", "timeLeft": null, "size": "refused" }));
            let Inspected::Key(key) = read else { panic!("Expected a key.") };
            let state = loaded(InspectRead::Loaded { key, read_at: NOON });
            assert_match(&values(&state), &json!({ "Size": "—", "Encoding": "—" }));
        }
    }
}
