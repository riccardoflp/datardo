//! Ported from `src/features/pubsub/oplog-event.ts`
//! Feature: pubsub.oplog-event
//!
//! Tells whether a message is an event of redis-oplog, and which operation, collection and document it is about. It
//! reads back what `oplog.message` writes (Mongoster's `oplogMessage` and `idStringify`): the message
//! `{ "e": …, "d": { "_id": … }, "f": […] }` on the collection's channel, on a namespace's or on the document's.

use super::types::{OplogEvent, OplogLink, text_of};
use datardo_shared::json::Json;
use datardo_shared::state::pubsub::{OplogChannelKind, OplogOperation};
use datardo_shared::text_units::{is_js_space, js_number_text};

/// A Meteor id as the message holds it: a string, a finite number, or an ObjectId as its 24 hexadecimal digits.
enum MeteorId {
    String(String),
    Number(f64),
    ObjectId(String),
}

fn operation_of(letter: &str) -> Option<OplogOperation> {
    match letter {
        "i" => Some(OplogOperation::Insert),
        "u" => Some(OplogOperation::Update),
        "r" => Some(OplogOperation::Remove),
        _ => None,
    }
}

fn is_hex_id(text: &str, lower_only: bool) -> bool {
    text.len() == 24
        && text.bytes().all(|byte| {
            byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || (!lower_only && (b'A'..=b'F').contains(&byte))
        })
}

fn meteor_id(id: Option<&Json>) -> Option<MeteorId> {
    match id? {
        Json::String(text) => Some(MeteorId::String(text.clone())),
        Json::Number(number) => number.as_f64().filter(|number| number.is_finite()).map(MeteorId::Number),
        Json::Object(fields) if fields.get("$type").and_then(Json::as_str) == Some("oid") => {
            let hex = fields.get("$value").and_then(Json::as_str)?;
            is_hex_id(hex, false).then(|| MeteorId::ObjectId(hex.to_owned()))
        }
        _ => None,
    }
}

/// The `_id` as `query.format` writes it: a string in double quotes, a number as it is, `ObjectId("…")`.
fn document_text(id: &MeteorId) -> String {
    match id {
        MeteorId::String(value) => serde_json::to_string(value).unwrap_or_default(),
        MeteorId::Number(value) => js_number_text(*value),
        MeteorId::ObjectId(hex) => format!("ObjectId(\"{hex}\")"),
    }
}

/// The suffix of the document's channel: Meteor's `MongoID.idStringify`.
fn id_suffix(id: &MeteorId) -> String {
    match id {
        MeteorId::ObjectId(hex) => hex.clone(),
        MeteorId::Number(value) => format!("~{}", js_number_text(*value)),
        MeteorId::String(value) => {
            let marked = value.starts_with(['-', '~', '{']) || is_hex_id(value, true);
            if !value.is_empty() && marked { format!("-{value}") } else { value.clone() }
        }
    }
}

/// What the message says, when it is an event: its operation, its Meteor id and the fields of an update.
struct EventMessage {
    operation: OplogOperation,
    id: MeteorId,
    fields: Option<Vec<String>>,
}

fn fields_of(value: Option<&Json>) -> Option<Vec<String>> {
    value?.as_array()?.iter().map(|field| field.as_str().map(str::to_owned)).collect()
}

fn event_message(message: &[u8]) -> Option<EventMessage> {
    let text = text_of(message)?;
    if !text.trim_start_matches(is_js_space).starts_with('{') {
        return None;
    }
    // Not JSON: the message is not an event, and is listed as any other.
    let value: Json = serde_json::from_str(&text).ok()?;
    let fields = value.as_object()?;
    let operation = fields.get("e").and_then(Json::as_str).and_then(operation_of)?;
    let id = meteor_id(fields.get("d").and_then(Json::as_object).and_then(|document| document.get("_id")))?;
    let changed = if operation == OplogOperation::Update { fields_of(fields.get("f")) } else { None };
    Some(EventMessage { operation, id, fields: changed })
}

/// The collection, the kind of the channel and its namespace.
struct ChannelOf {
    collection: String,
    channel_kind: OplogChannelKind,
    namespace: Option<String>,
}

fn utf16_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The collection a channel is of, and which channel it is, from the channel without its prefix (rules 6 to 9).
fn channel_of(rest: &str, id: &MeteorId, link: &OplogLink) -> ChannelOf {
    let ending = format!("::{}", id_suffix(id));
    if rest.len() > ending.len()
        && let Some(collection) = rest.strip_suffix(ending.as_str())
    {
        return ChannelOf {
            collection: collection.to_owned(),
            channel_kind: OplogChannelKind::Document,
            namespace: None,
        };
    }
    let mut namespaces: Vec<&String> = link.namespaces.iter().collect();
    namespaces.sort_by_key(|each| std::cmp::Reverse(utf16_length(each)));
    let found = namespaces.into_iter().find_map(|each| {
        rest.strip_prefix(format!("{each}::").as_str()).filter(|_| !each.is_empty()).map(|after| (each, after))
    });
    match found {
        None => ChannelOf { collection: rest.to_owned(), channel_kind: OplogChannelKind::Collection, namespace: None },
        Some((namespace, collection)) => ChannelOf {
            collection: collection.to_owned(),
            channel_kind: OplogChannelKind::Namespace,
            namespace: Some(namespace.clone()),
        },
    }
}

/// Feature: pubsub.oplog-event — the event a message of `channel` is, or none when it is not one.
#[must_use]
pub fn oplog_event(channel: &[u8], message: &[u8], link: &OplogLink) -> Option<OplogEvent> {
    let name = text_of(channel)?;
    let rest = name.strip_prefix(link.prefix.as_str())?;
    let said = event_message(message)?;
    let channel = channel_of(rest, &said.id, link);
    Some(OplogEvent {
        operation: said.operation,
        collection: channel.collection,
        document: document_text(&said.id),
        fields: said.fields,
        channel_kind: channel.channel_kind,
        namespace: channel.namespace,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::testing::{NOW, app_link, recorded_messages};
    use datardo_shared::json::to_json;
    use serde_json::json;

    const UPDATE: &str = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;

    fn no_prefix() -> OplogLink {
        OplogLink { prefix: String::new(), namespaces: vec![] }
    }

    fn event_of(channel: &str, message: &[u8], link: &OplogLink) -> Json {
        to_json(&oplog_event(channel.as_bytes(), message, link))
    }

    /// What Mongoster's oplogMessage sends for an event: the channels and the message (oplog.message, its examples).
    fn oplog_message(link: &OplogLink, collection: &str, id: &str) -> Vec<String> {
        let mut channels = vec![collection.to_owned()];
        channels.extend(link.namespaces.iter().map(|each| format!("{each}::{collection}")));
        channels.push(format!("{collection}::{id}"));
        channels.into_iter().map(|each| format!("{}{each}", link.prefix)).collect()
    }

    mod pubsub_oplog_event {
        use super::*;

        #[test]
        fn reads_s_with_s() {
            let cases: Vec<(&str, &str, OplogLink, Json)> = vec![
                (
                    "app:orders",
                    UPDATE,
                    app_link(),
                    json!({ "operation": "update", "collection": "orders", "document": "\"abc\"", "fields": ["qty"],
                            "channelKind": "collection" }),
                ),
                (
                    "app:tenant1::orders",
                    UPDATE,
                    app_link(),
                    json!({ "operation": "update", "collection": "orders", "document": "\"abc\"", "fields": ["qty"],
                            "channelKind": "namespace", "namespace": "tenant1" }),
                ),
                (
                    "app:orders::abc",
                    UPDATE,
                    app_link(),
                    json!({ "operation": "update", "collection": "orders", "document": "\"abc\"", "fields": ["qty"],
                            "channelKind": "document" }),
                ),
                (
                    "users::0123456789abcdef01234567",
                    r#"{"e":"i","d":{"_id":{"$type":"oid","$value":"0123456789abcdef01234567"}}}"#,
                    no_prefix(),
                    json!({ "operation": "insert", "collection": "users",
                            "document": "ObjectId(\"0123456789abcdef01234567\")", "channelKind": "document" }),
                ),
                (
                    "c::~3",
                    r#"{"e":"r","d":{"_id":3}}"#,
                    no_prefix(),
                    json!({ "operation": "remove", "collection": "c", "document": "3", "channelKind": "document" }),
                ),
                (
                    "c::-0123456789abcdef01234567",
                    r#"{"e":"r","d":{"_id":"0123456789abcdef01234567"}}"#,
                    no_prefix(),
                    json!({ "operation": "remove", "collection": "c", "document": "\"0123456789abcdef01234567\"",
                            "channelKind": "document" }),
                ),
                (
                    "app:orders",
                    r#"{"e":"u","d":{"_id":"abc","qty":2},"f":["qty"],"u":"k3J"}"#,
                    app_link(),
                    json!({ "operation": "update", "collection": "orders", "document": "\"abc\"", "fields": ["qty"],
                            "channelKind": "collection" }),
                ),
                (
                    "app:orders::xyz",
                    UPDATE,
                    app_link(),
                    json!({ "operation": "update", "collection": "orders::xyz", "document": "\"abc\"",
                            "fields": ["qty"], "channelKind": "collection" }),
                ),
                ("other:orders", UPDATE, app_link(), Json::Null),
                ("app:orders", "hello", app_link(), Json::Null),
                ("app:orders", r#"{"e":"x","d":{"_id":"abc"}}"#, app_link(), Json::Null),
                ("app:orders", r#"{"e":"i","d":{"_id":{"a":1}}}"#, app_link(), Json::Null),
            ];
            for (channel, message, link, expected) in cases {
                assert_eq!(event_of(channel, message.as_bytes(), &link), expected, "{channel} {message}");
            }
        }

        #[test]
        fn gives_on_every_channel_oplog_publish_sends_for_s_s_the_operation_the_collection_and_the_id_of_the_write() {
            let two = OplogLink { prefix: "p:".into(), namespaces: vec!["ns1".into(), "ns2".into()] };
            let cases: Vec<(&str, &str, &str, &str, &str, OplogLink)> = vec![
                ("users", "abc", r#"{"e":"u","d":{"_id":"abc"},"f":["a","b.c"]}"#, "update", "\"abc\"", two),
                (
                    "users",
                    "0123456789abcdef01234567",
                    r#"{"e":"i","d":{"_id":{"$type":"oid","$value":"0123456789abcdef01234567"}}}"#,
                    "insert",
                    "ObjectId(\"0123456789abcdef01234567\")",
                    no_prefix(),
                ),
                ("c", "~3", r#"{"e":"r","d":{"_id":3}}"#, "remove", "3", no_prefix()),
                ("c", "-~x", r#"{"e":"i","d":{"_id":"~x"}}"#, "insert", "\"~x\"", app_link()),
                ("c", "--x", r#"{"e":"i","d":{"_id":"-x"}}"#, "insert", "\"-x\"", app_link()),
                ("c", "-{x", r#"{"e":"i","d":{"_id":"{x"}}"#, "insert", "\"{x\"", app_link()),
            ];
            for (collection, id, message, operation, document, link) in cases {
                for channel in oplog_message(&link, collection, id) {
                    let event = event_of(&channel, message.as_bytes(), &link);
                    assert_eq!(event["operation"], json!(operation), "{channel}");
                    assert_eq!(event["collection"], json!(collection), "{channel}");
                    assert_eq!(event["document"], json!(document), "{channel}");
                }
            }
        }

        #[test]
        fn never_reads_a_message_that_is_not_valid_utf_8_as_an_event() {
            assert_eq!(oplog_event(b"app:orders", &[0x7b, 0xff, 0x7d], &app_link()), None);
            assert_eq!(oplog_event(&[0x61, 0x70, 0x70, 0x3a, 0xff], UPDATE.as_bytes(), &app_link()), None);
        }

        #[test]
        fn reads_the_event_a_subscriber_received_from_redis_7_4_on_its_three_channels() {
            let link = OplogLink { prefix: "datardo-record:".into(), namespaces: vec!["tenant1".into()] };
            let events: Vec<Option<OplogEvent>> = recorded_messages(NOW)
                .iter()
                .map(|each| oplog_event(each.channel.as_slice(), each.message.as_slice(), &link))
                .collect();
            assert_eq!(
                events.iter().map(|each| each.as_ref().map(|event| event.channel_kind)).collect::<Vec<_>>(),
                vec![
                    Some(OplogChannelKind::Collection),
                    Some(OplogChannelKind::Namespace),
                    Some(OplogChannelKind::Document),
                    None,
                    None
                ]
            );
            let third = to_json(&events[2]);
            assert_eq!(
                [&third["collection"], &third["document"], &third["fields"]],
                [&json!("orders"), &json!("\"abc\""), &json!(["qty"])]
            );
        }
    }
}
