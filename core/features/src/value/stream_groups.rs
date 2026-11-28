//! Ported from `src/features/value/stream-groups.ts`
//! Feature: value.stream-groups — the **Groups** section of a stream's key tab: the stream's lines, its consumer
//! groups, the consumers of the group selected and the entries it has pending, a page at a time. Nothing here writes.
//! Its reads are `XINFO STREAM`, `XINFO GROUPS`, `XINFO CONSUMERS` and `XPENDING`. The pending entries are a continuing
//! read (D84): the core keeps the last ID shown, and **Load more** goes on after it.

use super::read_stream::stream_entries;
use super::types::{
    PAGE_SIZE, Word, engine_read, fields_of, key_of, redis_replies, reply_items, reply_number, reply_text, text_of,
    text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// What a read of the section is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupsPart {
    /// The groups.
    Groups,
    /// A group.
    Group,
    /// A consumer.
    Consumer,
    /// The next page of pending entries.
    Pending,
}

/// What a read of the section is for: the groups, a group, a consumer, or the next page of pending entries.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GroupsArgs {
    /// The part.
    pub part: GroupsPart,
    /// The group.
    pub group: String,
    /// The consumer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumer: Option<String>,
    /// The last ID shown, for the next page of pending entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// The arguments of a read, from JSON.
#[must_use]
pub fn groups_args(args: &Json) -> GroupsArgs {
    let fields = fields_of(Some(args));
    let part = match fields.get("part").and_then(Json::as_str) {
        Some("group") => GroupsPart::Group,
        Some("consumer") => GroupsPart::Consumer,
        Some("pending") => GroupsPart::Pending,
        _ => GroupsPart::Groups,
    };
    GroupsArgs {
        part,
        group: text_of(fields.get("group"), ""),
        consumer: fields.get("consumer").and_then(Json::as_str).map(str::to_owned),
        after: fields.get("after").and_then(Json::as_str).map(str::to_owned),
    }
}

fn pending_command(key: &[u8], asked: &GroupsArgs) -> Vec<Word> {
    let start = asked.after.as_ref().map_or_else(|| "-".to_owned(), |after| format!("({after}"));
    let mut words = vec![
        text_word("XPENDING"),
        Word::Bytes(key.to_vec()),
        Word::Text(asked.group.clone()),
        Word::Text(start),
        text_word("+"),
        Word::Text(PAGE_SIZE.to_string()),
    ];
    if let Some(consumer) = &asked.consumer {
        words.push(Word::Text(consumer.clone()));
    }
    words
}

/// The commands of each part, in the order [`parse`] reads their replies.
#[must_use]
pub fn groups_commands(key: &[u8], asked: &GroupsArgs) -> Vec<Vec<Word>> {
    let key_word = || Word::Bytes(key.to_vec());
    match asked.part {
        GroupsPart::Groups => vec![
            vec![text_word("XINFO"), text_word("STREAM"), key_word()],
            vec![text_word("XINFO"), text_word("GROUPS"), key_word()],
        ],
        GroupsPart::Group => vec![
            vec![text_word("XINFO"), text_word("CONSUMERS"), key_word(), Word::Text(asked.group.clone())],
            vec![text_word("XPENDING"), key_word(), Word::Text(asked.group.clone())],
            pending_command(key, asked),
        ],
        GroupsPart::Consumer | GroupsPart::Pending => vec![pending_command(key, asked)],
    }
}

/// Feature: value.stream-groups — the reads of the section, by `args.part`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    Ok(ReadStart::Request(engine_read(&at, &groups_commands(&at.key, &groups_args(args)))))
}

/// The fields of a reply that is a map in RESP3 or a flat list of names and values in RESP2, by their names; a name
/// repeated keeps its last value, in the place of its first.
#[must_use]
pub fn map_of(reply: Option<&RedisReply>) -> Vec<(String, RedisReply)> {
    let pairs: Vec<(Option<&RedisReply>, Option<&RedisReply>)> = match reply {
        Some(RedisReply::Map { entries, .. }) => {
            entries.iter().map(|(name, value)| (Some(name), Some(value))).collect()
        }
        _ => {
            let items = reply_items(reply);
            items
                .iter()
                .enumerate()
                .filter(|(index, _)| index % 2 == 0)
                .map(|(index, each)| (Some(each), items.get(index + 1)))
                .collect()
        }
    };
    let mut map: Vec<(String, RedisReply)> = Vec::new();
    for (name, value) in pairs {
        let name = reply_text(name).unwrap_or_default();
        // A value missing from a flat list of odd length is `undefined`, which reads as nothing.
        let value = value.cloned().unwrap_or(RedisReply::Null);
        match map.iter_mut().find(|(each, _)| *each == name) {
            Some(entry) => entry.1 = value,
            None => map.push((name, value)),
        }
    }
    map
}

/// The value of a name in a [`map_of`].
#[must_use]
pub fn map_get<'a>(map: &'a [(String, RedisReply)], name: &str) -> Option<&'a RedisReply> {
    map.iter().find(|(each, _)| each == name).map(|(_, value)| value)
}

/// The lines of the stream, as `XINFO STREAM` answers them.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    /// Its length.
    #[serde(serialize_with = "serialize_js_number")]
    pub entries: f64,
    /// The last ID it gave.
    pub last_generated_id: String,
    /// The ID of its first entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_entry: Option<String>,
    /// The ID of its last entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_entry: Option<String>,
}

/// A consumer group. `lag` is absent before Redis 7.0, or when the server cannot say.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumerGroup {
    /// Its name.
    pub name: String,
    /// Its consumers.
    #[serde(serialize_with = "serialize_js_number")]
    pub consumers: f64,
    /// Its pending entries.
    #[serde(serialize_with = "serialize_js_number")]
    pub pending: f64,
    /// The last ID delivered.
    pub last_delivered_id: String,
    /// Its lag.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub lag: Option<f64>,
}

/// A consumer of a group. `inactiveMs` is absent before Redis 7.2.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Consumer {
    /// Its name.
    pub name: String,
    /// Its pending entries.
    #[serde(serialize_with = "serialize_js_number")]
    pub pending: f64,
    /// How long it has been idle.
    #[serde(serialize_with = "serialize_js_number")]
    pub idle_ms: f64,
    /// How long it has been inactive.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub inactive_ms: Option<f64>,
}

/// An entry a group has pending.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingEntry {
    /// Its ID.
    pub id: String,
    /// Its consumer.
    pub consumer: String,
    /// How long it has been idle.
    #[serde(serialize_with = "serialize_js_number")]
    pub idle_ms: f64,
    /// How often it was delivered.
    #[serde(serialize_with = "serialize_js_number")]
    pub deliveries: f64,
}

/// What the reads of the section give.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum GroupsRead {
    /// The stream and its groups.
    Groups {
        /// The stream.
        stream: StreamInfo,
        /// Its groups.
        groups: Vec<ConsumerGroup>,
    },
    /// A group's consumers and pending entries.
    Group {
        /// Its consumers.
        consumers: Vec<Consumer>,
        /// How many entries it has pending.
        #[serde(serialize_with = "serialize_js_number")]
        pending_count: f64,
        /// The first page of them.
        pending: Vec<PendingEntry>,
    },
    /// A page of pending entries.
    Pending {
        /// The entries.
        pending: Vec<PendingEntry>,
    },
}

fn entry_id(reply: Option<&RedisReply>) -> Option<String> {
    match reply {
        None | Some(RedisReply::Null) => None,
        Some(reply) => {
            stream_entries(Some(&RedisReply::Array(vec![reply.clone()]))).into_iter().next().map(|entry| entry.id)
        }
    }
}

fn stream_info(reply: Option<&RedisReply>) -> StreamInfo {
    let map = map_of(reply);
    StreamInfo {
        entries: reply_number(map_get(&map, "length")).unwrap_or(0.0),
        last_generated_id: reply_text(map_get(&map, "last-generated-id")).unwrap_or_default(),
        first_entry: entry_id(map_get(&map, "first-entry")),
        last_entry: entry_id(map_get(&map, "last-entry")),
    }
}

fn group_of(reply: &RedisReply) -> ConsumerGroup {
    let map = map_of(Some(reply));
    ConsumerGroup {
        name: reply_text(map_get(&map, "name")).unwrap_or_default(),
        consumers: reply_number(map_get(&map, "consumers")).unwrap_or(0.0),
        pending: reply_number(map_get(&map, "pending")).unwrap_or(0.0),
        last_delivered_id: reply_text(map_get(&map, "last-delivered-id")).unwrap_or_default(),
        lag: reply_number(map_get(&map, "lag")),
    }
}

fn consumer_of(reply: &RedisReply) -> Consumer {
    let map = map_of(Some(reply));
    Consumer {
        name: reply_text(map_get(&map, "name")).unwrap_or_default(),
        pending: reply_number(map_get(&map, "pending")).unwrap_or(0.0),
        idle_ms: reply_number(map_get(&map, "idle")).unwrap_or(0.0),
        inactive_ms: reply_number(map_get(&map, "inactive")),
    }
}

fn pending_of(reply: Option<&RedisReply>) -> Vec<PendingEntry> {
    reply_items(reply)
        .iter()
        .map(|each| {
            let parts = reply_items(Some(each));
            PendingEntry {
                id: reply_text(parts.first()).unwrap_or_default(),
                consumer: reply_text(parts.get(1)).unwrap_or_default(),
                idle_ms: reply_number(parts.get(2)).unwrap_or(0.0),
                deliveries: reply_number(parts.get(3)).unwrap_or(0.0),
            }
        })
        .collect()
}

/// The stream and its groups, a group's consumers and pending entries, or a page of them.
#[must_use]
pub fn groups_read(replies: &[RedisReply], args: &Json) -> GroupsRead {
    match groups_args(args).part {
        GroupsPart::Groups => GroupsRead::Groups {
            stream: stream_info(replies.first()),
            groups: reply_items(replies.get(1)).iter().map(group_of).collect(),
        },
        GroupsPart::Group => GroupsRead::Group {
            consumers: reply_items(replies.first()).iter().map(consumer_of).collect(),
            pending_count: reply_number(reply_items(replies.get(1)).first()).unwrap_or(0.0),
            pending: pending_of(replies.get(2)),
        },
        GroupsPart::Consumer | GroupsPart::Pending => GroupsRead::Pending { pending: pending_of(replies.first()) },
    }
}

/// Feature: value.stream-groups — the stream and its groups, a group's consumers and pending entries, or a page of
/// them.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&groups_read(&redis_replies(replies), args)))
}

/// Feature: value.stream-groups — what a read of the section sends, and what follows it. The groups end there. A
/// group's or a consumer's pending entries pause, with the arguments of the next page, after the last ID read: **Load
/// more** resumes from it (an empty page keeps where it was).
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let asked = groups_args(args);
    if asked.part == GroupsPart::Groups {
        return ReadStep { delta: result.clone(), next: ReadNext::End };
    }
    let last = result.get("pending").and_then(Json::as_array).and_then(|pending| pending.last());
    let after = last.and_then(|entry| entry.get("id")).and_then(Json::as_str).map(str::to_owned).or(asked.after);
    let following = GroupsArgs { part: GroupsPart::Pending, group: asked.group, consumer: asked.consumer, after };
    ReadStep { delta: result.clone(), next: ReadNext::Pause(to_json(&following)) }
}

/// Feature: value.stream-groups.
pub const STREAM_GROUPS: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.stream-groups", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod value_stream_groups {
        use super::super::*;
        use crate::value::testing::{KeyContext, key_context_with, read_commands, recorded_read, utf8};
        use serde_json::json;

        fn context() -> Context {
            key_context_with("value.stream-groups", &KeyContext { key: Some(utf8("events")), ..KeyContext::default() })
        }

        fn commands(args: &Json) -> Vec<String> {
            read_commands(&request(&context(), args).unwrap())
        }

        fn recorded(name: &str) -> (Json, GroupsRead) {
            let (args, replies) = recorded_read(name);
            let read = groups_read(&redis_replies(&replies), &args);
            (args, read)
        }

        #[test]
        fn opens_with_xinfo_stream_events_and_xinfo_groups_events_and_nothing_else() {
            let (args, read) = recorded("groups");
            assert_eq!(commands(&args), vec!["XINFO STREAM events", "XINFO GROUPS events"]);
            let GroupsRead::Groups { stream, groups } = read else { panic!() };
            assert_eq!(stream.entries, 3.0);
            let rows: Vec<(String, f64, Option<f64>)> =
                groups.iter().map(|group| (group.name.clone(), group.pending, group.lag)).collect();
            assert_eq!(rows, vec![("idle".to_owned(), 0.0, Some(0.0)), ("mailers".to_owned(), 2.0, Some(1.0))]);
        }

        #[test]
        fn reads_the_consumers_and_the_pending_entries_of_mailers() {
            let (args, read) = recorded("group");
            assert_eq!(
                commands(&args),
                vec!["XINFO CONSUMERS events mailers", "XPENDING events mailers", "XPENDING events mailers - + 200"]
            );
            let GroupsRead::Group { consumers, pending_count, pending } = read else { panic!() };
            assert_eq!(consumers.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), vec!["worker-1"]);
            assert_eq!(pending_count, 2.0);
            assert_eq!(
                pending.iter().map(|each| each.id.as_str()).collect::<Vec<_>>(),
                vec!["1763400000000-0", "1763400000001-0"]
            );
        }

        #[test]
        fn reads_the_pending_entries_of_worker_1() {
            let (args, read) = recorded("consumer");
            assert_eq!(commands(&args), vec!["XPENDING events mailers - + 200 worker-1"]);
            let GroupsRead::Pending { pending } = read else { panic!() };
            assert_eq!(pending.len(), 2);
        }

        fn paused(step: &ReadStep) -> Json {
            let ReadNext::Pause(following) = &step.next else { panic!("not paused: {:?}", step.next) };
            following.clone()
        }

        #[test]
        fn reads_the_next_page_of_pending_entries_after_the_last_id_shown() {
            let page: Vec<Json> = (1..=200)
                .map(|index| json!({ "id": format!("{index}-0"), "consumer": "worker-1", "idleMs": 10, "deliveries": 1 }))
                .collect();
            let first = json!({ "part": "group", "consumers": [], "pendingCount": 450, "pending": page });
            let step = next(&context(), &first, &json!({ "part": "group", "group": "mailers" }));
            assert_eq!(step.delta, first);
            let following = paused(&step);
            assert_eq!(following, json!({ "part": "pending", "group": "mailers", "after": "200-0" }));
            assert_eq!(commands(&following), vec!["XPENDING events mailers (200-0 + 200"]);
        }

        #[test]
        fn load_more_of_a_consumer_stays_with_the_consumer_and_an_empty_page_keeps_where_it_was() {
            let asked = json!({ "part": "consumer", "group": "mailers", "consumer": "worker-1" });
            let one = json!({ "part": "pending", "pending": [{ "id": "7-0", "consumer": "worker-1", "idleMs": 1, "deliveries": 1 }] });
            let following = paused(&next(&context(), &one, &asked));
            assert_eq!(commands(&following), vec!["XPENDING events mailers (7-0 + 200 worker-1"]);
            let empty = json!({ "part": "pending", "pending": [] });
            assert_eq!(paused(&next(&context(), &empty, &following)), following);
        }

        #[test]
        fn the_groups_end_there() {
            let (args, read) = recorded("groups");
            assert_eq!(next(&context(), &to_json(&read), &args).next, ReadNext::End);
        }
    }
}
