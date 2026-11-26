//! Ported from `src/features/value/stream-groups.ts`
//! Feature: value.stream-groups — the **Groups** section of a stream's key tab: the stream's lines, its consumer
//! groups, the consumers of the group selected and the entries it has pending, a page at a time. Nothing here writes.
//! Its reads are `XINFO STREAM`, `XINFO GROUPS`, `XINFO CONSUMERS` and `XPENDING`.

use super::read_stream::stream_entries;
use super::text::view_text;
use super::types::{
    PAGE_SIZE, Word, engine_read, fields_of, key_of, redis_replies, reply_items, reply_number, reply_text, text_of,
    text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::js::{js_number_text, math_max, math_round, serialize_opt_js_number};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::text_units::group_thousands;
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

/// Feature: value.stream-groups.
pub const STREAM_GROUPS: ReadFeature = ReadFeature { id: "value.stream-groups", request, parse, after: None };

/// A time as a time left is written: `850 ms`, `12 s`, `5 min 12 s`, `3 h 2 min`, `2 d 3 h`.
#[must_use]
pub fn duration_text(ms: f64) -> String {
    if ms < 1000.0 {
        return format!("{} ms", js_number_text(math_max(0.0, math_round(ms))));
    }
    let seconds = (ms / 1000.0).floor();
    let steps = [(86_400.0, "d", 3600.0, "h"), (3600.0, "h", 60.0, "min"), (60.0, "min", 1.0, "s")];
    let Some((size, unit, smaller, smaller_unit)) = steps.into_iter().find(|(size, ..)| seconds >= *size) else {
        return format!("{} s", js_number_text(seconds));
    };
    let rest = ((seconds % size) / smaller).floor();
    let whole = js_number_text((seconds / size).floor());
    if rest == 0.0 {
        format!("{whole} {unit}")
    } else {
        format!("{whole} {unit} {} {smaller_unit}", js_number_text(rest))
    }
}

/// The state of the section.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum GroupsStatus {
    Loading,
    Ready,
    Error,
}

/// What the section has read so far, and what is selected.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupsState {
    /// Its state.
    pub status: GroupsStatus,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamInfo>,
    /// The groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<ConsumerGroup>>,
    /// The group selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Its consumers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumers: Option<Vec<Consumer>>,
    /// The consumer selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumer: Option<String>,
    /// The entries pending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Vec<PendingEntry>>,
    /// How many entries the selection has pending: the group's count, or the consumer's.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub pending_count: Option<f64>,
}

/// A table of the section: its columns and its rows of text.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GroupsTable {
    /// Its columns.
    pub columns: Vec<String>,
    /// Its rows.
    pub rows: Vec<Vec<String>>,
    /// What it says when it has no row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// A control of the section and the feature it starts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GroupsControl {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
}

/// **Load more** of the pending entries.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LoadMore {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// The last ID shown.
    pub after: String,
}

/// What the section shows, from the top.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupsView {
    /// Its state.
    pub status: GroupsStatus,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// **Retry**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<GroupsControl>,
    /// The stream's lines.
    pub lines: Vec<(String, String)>,
    /// The groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<GroupsTable>,
    /// The consumers of the group selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumers: Option<GroupsTable>,
    /// The entries pending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<GroupsTable>,
    /// **Load more**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_more: Option<LoadMore>,
    /// The line that says the section is read-only.
    pub read_only_line: String,
    /// **Open the console**.
    pub open_console: GroupsControl,
}

fn stream_lines(stream: Option<&StreamInfo>) -> Vec<(String, String)> {
    let Some(stream) = stream else {
        return vec![];
    };
    vec![
        ("Entries".to_owned(), group_thousands(stream.entries)),
        ("Last generated ID".to_owned(), stream.last_generated_id.clone()),
        ("First entry".to_owned(), stream.first_entry.clone().unwrap_or_else(|| "—".to_owned())),
        ("Last entry".to_owned(), stream.last_entry.clone().unwrap_or_else(|| "—".to_owned())),
    ]
}

fn columns(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn tables(state: &GroupsState, view: &mut GroupsView) {
    let groups = state.groups.as_deref().unwrap_or_default();
    view.groups = Some(GroupsTable {
        columns: columns(&["Group", "Consumers", "Pending", "Last delivered ID", "Lag"]),
        rows: groups
            .iter()
            .map(|group| {
                vec![
                    group.name.clone(),
                    group_thousands(group.consumers),
                    group_thousands(group.pending),
                    group.last_delivered_id.clone(),
                    group.lag.map_or_else(|| "—".to_owned(), group_thousands),
                ]
            })
            .collect(),
        empty: groups.is_empty().then(|| view_text::NO_GROUPS.to_owned()),
    });
    if state.group.is_none() {
        return;
    }
    let consumers = state.consumers.as_deref().unwrap_or_default();
    let inactive = consumers.iter().any(|each| each.inactive_ms.is_some());
    view.consumers = Some(GroupsTable {
        columns: if inactive {
            columns(&["Consumer", "Pending", "Idle", "Inactive"])
        } else {
            columns(&["Consumer", "Pending", "Idle"])
        },
        rows: consumers
            .iter()
            .map(|each| {
                let mut row = vec![each.name.clone(), group_thousands(each.pending), duration_text(each.idle_ms)];
                if inactive {
                    row.push(match each.inactive_ms {
                        Some(inactive) if inactive >= 0.0 => duration_text(inactive),
                        _ => "—".to_owned(),
                    });
                }
                row
            })
            .collect(),
        empty: None,
    });
    let entries = state.pending.as_deref().unwrap_or_default();
    view.pending = Some(GroupsTable {
        columns: columns(&["ID", "Consumer", "Idle", "Deliveries"]),
        rows: entries
            .iter()
            .map(|each| {
                vec![
                    each.id.clone(),
                    each.consumer.clone(),
                    duration_text(each.idle_ms),
                    group_thousands(each.deliveries),
                ]
            })
            .collect(),
        empty: entries.is_empty().then(|| view_text::NOTHING_PENDING.to_owned()),
    });
    #[allow(clippy::cast_precision_loss)]
    let more = (entries.len() as f64) < state.pending_count.unwrap_or(0.0);
    view.load_more = entries.last().filter(|_| more).map(|last| LoadMore {
        label: view_text::LOAD_MORE.to_owned(),
        feature: "value.stream-groups".to_owned(),
        after: last.id.clone(),
    });
}

/// Feature: value.stream-groups — what the section shows; the same on a read-only connection.
#[must_use]
pub fn view(state: &GroupsState) -> GroupsView {
    let status = state.status;
    let mut view = GroupsView {
        status,
        error: None,
        retry: None,
        lines: stream_lines(state.stream.as_ref()),
        groups: None,
        consumers: None,
        pending: None,
        load_more: None,
        read_only_line: view_text::GROUPS_READ_ONLY.to_owned(),
        open_console: GroupsControl { label: view_text::OPEN_CONSOLE.to_owned(), feature: "console.show".to_owned() },
    };
    match status {
        GroupsStatus::Error => {
            view.error = Some(state.error.clone().unwrap_or_default());
            view.retry =
                Some(GroupsControl { label: view_text::RETRY.to_owned(), feature: "value.stream-groups".to_owned() });
        }
        GroupsStatus::Loading => {}
        GroupsStatus::Ready => tables(state, &mut view),
    }
    view
}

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

        fn state(value: Json) -> GroupsState {
            serde_json::from_value(value).unwrap()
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

        #[test]
        fn shows_for_the_lag_and_no_inactive_column_on_redis_6_2() {
            let view = view(&state(json!({
                "status": "ready",
                "groups": [{ "name": "mailers", "consumers": 1, "pending": 2, "lastDeliveredId": "1-0" }],
                "group": "mailers",
                "consumers": [{ "name": "worker-1", "pending": 2, "idleMs": 5000 }],
                "pending": [],
            })));
            assert_eq!(view.groups.unwrap().rows[0][4], "—");
            assert_eq!(view.consumers.unwrap().columns, vec!["Consumer", "Pending", "Idle"]);
        }

        #[test]
        fn shows_200_of_450_pending_entries_and_load_more_after_the_last_id() {
            let pending: Vec<Json> = (0..200)
                .map(|index| json!({ "id": format!("{}-0", index + 1), "consumer": "worker-1", "idleMs": 10, "deliveries": 1 }))
                .collect();
            let view = view(&state(json!({
                "status": "ready", "groups": [], "group": "mailers", "consumers": [], "pending": pending,
                "pendingCount": 450,
            })));
            assert_eq!(view.pending.unwrap().rows.len(), 200);
            assert_eq!(view.load_more.unwrap().after, "200-0");
            assert_eq!(
                commands(&json!({ "part": "pending", "group": "mailers", "after": "200-0" })),
                vec!["XPENDING events mailers (200-0 + 200"]
            );
        }

        #[test]
        fn shows_no_consumer_groups_for_a_stream_without_groups_and_no_control_that_writes() {
            let view = to_json(&view(&state(json!({ "status": "ready", "groups": [] }))));
            assert_eq!(view["groups"]["empty"], json!("No consumer groups."));
            let mut keys: Vec<&String> = view.as_object().unwrap().keys().collect();
            keys.sort();
            assert_eq!(keys, vec!["groups", "lines", "openConsole", "readOnlyLine", "status"]);
        }

        #[test]
        fn writes_a_time_left() {
            assert_eq!(duration_text(850.0), "850 ms");
            assert_eq!(duration_text(12_000.0), "12 s");
            assert_eq!(duration_text(312_000.0), "5 min 12 s");
            assert_eq!(duration_text(3.0 * 3_600_000.0), "3 h");
            assert_eq!(duration_text(2.0 * 86_400_000.0 + 3.0 * 3_600_000.0), "2 d 3 h");
        }
    }
}
