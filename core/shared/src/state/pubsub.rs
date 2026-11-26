//! The part of the app's state about the Pub/Sub pages of Redis connections (`pubsub.show`): for each connection whose
//! Pub/Sub tab is open, its subscriptions, its own connection, and the list of the messages it received
//! (`pubsub.keep`). The main process decides every change with the functions of the pubsub area and sends it as an
//! event; a page's list changes by the rows added, replaced and dropped (`kept`), so that a flood of messages crosses
//! the bridge as the new rows only, never as the whole list again. The messages are kept nowhere else. Ported from
//! `src/shared/state/pubsub.ts`.

use super::record::Record;
use crate::ids::ConnectionId;
use crate::js::serialize_opt_js_number;
use crate::json::{Bytes, serialize_js_number};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;

/// What a subscription follows: one channel by its name, or every channel whose name matches a pattern.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SubscriptionKind {
    Channel,
    Pattern,
}

/// The kind chosen beside the field **Channel or pattern**: **Auto** reads a name with `*`, `?` or `[` as a pattern.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum NameKind {
    Auto,
    Channel,
    Pattern,
}

/// A channel or a pattern the page is subscribed to (glossary, "subscription").
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Subscription {
    /// What it follows.
    pub kind: SubscriptionKind,
    /// The channel or the pattern.
    pub name: Bytes,
    /// Whether the server answered its command; until then it is shown dimmed, *Subscribing…*
    pub answered: bool,
    /// The messages received through it since it was made, or since **Clear**.
    pub received: u64,
}

/// A message the page received (glossary, "message"), numbered from 1 since the tab was opened (`pubsub.keep`). It
/// crosses with `kind: 'message'`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// Its number.
    pub number: u64,
    /// When Datardo received it, in milliseconds since 1970: a message carries no time of its own.
    #[serde(serialize_with = "serialize_js_number")]
    pub received_at: f64,
    /// Its channel.
    pub channel: Bytes,
    /// The pattern it arrived through, for a message of a pattern subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Bytes>,
    /// The message.
    pub message: Bytes,
}

/// The row that marks where the page's connection was closed and messages may be missing (`pubsub.reconnect`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Gap {
    /// Its number.
    pub number: u64,
    /// When the connection closed.
    #[serde(serialize_with = "serialize_js_number")]
    pub from: f64,
    /// When it opened again.
    #[serde(serialize_with = "serialize_js_number")]
    pub to: f64,
}

/// What a message published for redis-oplog does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum OplogOperation {
    Insert,
    Update,
    Remove,
}

/// The kind of channel a redis-oplog message arrived on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum OplogChannelKind {
    Collection,
    Namespace,
    Document,
}

/// What a message published for redis-oplog is about (`pubsub.oplog-event`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OplogEvent {
    /// What it does.
    pub operation: OplogOperation,
    /// The collection.
    pub collection: String,
    /// The `_id` in mongosh syntax: `"abc"`, `3`, `ObjectId("…")`.
    pub document: String,
    /// The fields of an update, when it says them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
    /// The kind of its channel.
    pub channel_kind: OplogChannelKind,
    /// The redis-oplog namespace of a namespace's channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}

/// One event shown once, with the messages that brought it on each of its channels (`pubsub.event-rows`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EventRow {
    /// The number of its first message.
    pub number: u64,
    /// The event.
    pub event: OplogEvent,
    /// Its messages in the order they arrived; their bytes are equal, their channels differ.
    #[serde(serialize_with = "serialize_messages", deserialize_with = "deserialize_messages")]
    pub messages: Vec<Message>,
}

/// A message with its tag, as it crosses alone.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum TaggedRef<'a> {
    Message(&'a Message),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Tagged {
    Message(Message),
}

fn serialize_messages<S: Serializer>(messages: &[Message], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(messages.iter().map(TaggedRef::Message))
}

fn deserialize_messages<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Message>, D::Error> {
    let tagged = Vec::<Tagged>::deserialize(deserializer)?;
    Ok(tagged.into_iter().map(|Tagged::Message(message)| message).collect())
}

/// A row of the list of messages.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Row {
    /// A message.
    Message(Message),
    /// A gap.
    Gap(Gap),
    /// An event of redis-oplog.
    Event(EventRow),
}

impl Row {
    /// Its number.
    #[must_use]
    pub fn number(&self) -> u64 {
        match self {
            Self::Message(row) => row.number,
            Self::Gap(row) => row.number,
            Self::Event(row) => row.number,
        }
    }
}

/// What a MongoDB connection publishes with for redis-oplog: its channel prefix and its namespaces.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OplogLink {
    /// The channel prefix.
    pub prefix: String,
    /// The namespaces.
    pub namespaces: Vec<String>,
}

/// What the list keeps (`pubsub.keep`): the rows, those a pause holds, and how many were dropped.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Kept {
    /// The rows listed.
    pub listed: Vec<Row>,
    /// The rows a pause holds.
    pub held: Vec<Row>,
    /// Whether the list is paused.
    pub paused: bool,
    /// How many rows were dropped.
    pub dropped: u64,
    /// The number the next message gets.
    pub next: u64,
    /// With **Events of** on, the link whose events are made rows of (`pubsub.event-rows`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<OplogLink>,
}

/// A subscription chosen in **Show only its messages**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SubscriptionChoice {
    /// Its kind.
    pub kind: SubscriptionKind,
    /// Its name.
    pub name: Bytes,
}

/// What the field **Filter messages** and **Show only its messages** hold (`pubsub.filter`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MessageFilter {
    /// The text.
    pub text: String,
    /// The subscription whose messages only are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription: Option<SubscriptionChoice>,
}

/// The page's own connection: none yet, being opened, open, closed by the server or the network (retrying), or
/// closed because the user disconnected the saved connection (no retry).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum PageConnection {
    Closed,
    Connecting,
    Open,
    Disconnected,
    NotConnected,
}

/// Everything of a page but its list of messages: what a `changed` event sets (`Omit<PubSubPage, 'kept'>`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageFields {
    /// The connection.
    pub connection: ConnectionId,
    /// The page's own connection.
    pub page_connection: PageConnection,
    /// In the order they were made.
    pub subscriptions: Vec<Subscription>,
    /// The filter.
    pub filter: MessageFilter,
    /// The kind chosen beside the field.
    pub name_kind: NameKind,
    /// The MongoDB connection whose events the list shows (`pubsub.follow-oplog`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events_of: Option<ConnectionId>,
    /// The channel published to last from this page (`pubsub.publish`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_channel: Option<String>,
    /// When the page's connection closed, while it is disconnected.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub disconnected_at: Option<f64>,
    /// How many tries failed since it closed.
    pub tries: u64,
    /// When the next try is.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<f64>,
    /// The error of the last try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_error: Option<String>,
    /// What the server answered to the last subscription that it refused, shown under the field (`pubsub.subscribe`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_error: Option<String>,
    /// The numbers of the rows selected.
    pub selected: Vec<u64>,
    /// The number of the row the inspector island shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspected: Option<u64>,
    /// The computer's time zone, in minutes east of UTC, for the times the page writes.
    pub offset_minutes: i64,
}

/// The Pub/Sub page of one Redis connection, as the main process keeps it: its fields, and its list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PubSubPage {
    /// Everything but its list.
    #[serde(flatten)]
    pub fields: PageFields,
    /// Its list of messages.
    pub kept: Kept,
}

/// The Pub/Sub pages, by connection.
pub type PubSubPages = Record<PubSubPage>;

/// How a list of rows changed: the oldest dropped, rows replaced by their numbers, and rows added at the end.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RowsChange {
    /// How many dropped from the start.
    pub drop: u64,
    /// The rows replaced, by their numbers.
    pub replaced: Vec<Row>,
    /// The rows added at the end.
    pub added: Vec<Row>,
}

/// How the list of a page changed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeptChange {
    /// How the rows listed changed.
    pub listed: RowsChange,
    /// How the rows held changed.
    pub held: RowsChange,
    /// Whether the list is paused.
    pub paused: bool,
    /// How many rows were dropped.
    pub dropped: u64,
    /// The number the next message gets.
    pub next: u64,
    /// The link of **Events of**, or `null` when it is off.
    pub link: Option<OplogLink>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum PubSubEvent {
    /// A page was opened.
    Opened {
        /// The page.
        page: PubSubPage,
    },
    /// Everything of a page but its list changed.
    Changed {
        /// The connection.
        connection: ConnectionId,
        /// The page's fields.
        page: PageFields,
    },
    /// The list of a page changed.
    Kept {
        /// The connection.
        connection: ConnectionId,
        /// How.
        change: KeptChange,
    },
    /// The page's tab was closed.
    Forgotten {
        /// The connection.
        connection: ConnectionId,
    },
}

/// No Pub/Sub page open.
#[must_use]
pub fn initial_pubsub_pages() -> PubSubPages {
    Record::new()
}

/// Every row of `after`, as a change from `before`.
fn wholly(before: &[Row], after: &[Row]) -> RowsChange {
    RowsChange { drop: before.len() as u64, replaced: Vec::new(), added: after.to_vec() }
}

/// How `before` became `after`: the rows dropped from its start, those of the same number that changed (an event that
/// joined a message), and those added at its end; every row again when it changed otherwise (a resume, **Events
/// of**). A row is replaced when it is not equal to the one before; TypeScript compares the objects themselves.
#[must_use]
pub fn rows_change(before: &[Row], after: &[Row]) -> RowsChange {
    let start = match after.first() {
        None => Some(before.len()),
        Some(first) => before.iter().position(|row| row.number() == first.number()),
    };
    let Some(start) = start else {
        return wholly(before, after);
    };
    let overlap = before.len() - start;
    if overlap > after.len() {
        return wholly(before, after);
    }
    let mut replaced = Vec::new();
    for (was, now) in before[start..].iter().zip(after) {
        if was.number() != now.number() {
            return wholly(before, after);
        }
        if was != now {
            replaced.push(now.clone());
        }
    }
    RowsChange { drop: start as u64, replaced, added: after[overlap..].to_vec() }
}

/// The rows after a change.
#[must_use]
pub fn rows_after(rows: Vec<Row>, change: &RowsChange) -> Vec<Row> {
    let drop = usize::try_from(change.drop).unwrap_or(usize::MAX).min(rows.len());
    let mut rest: Vec<Row> = rows.into_iter().skip(drop).collect();
    if !change.replaced.is_empty() {
        let replacing: HashMap<u64, &Row> = change.replaced.iter().map(|row| (row.number(), row)).collect();
        for row in &mut rest {
            if let Some(replacement) = replacing.get(&row.number()) {
                *row = (*replacement).clone();
            }
        }
    }
    rest.extend(change.added.iter().cloned());
    rest
}

/// How a page's list changed, from what it was to what it is.
#[must_use]
pub fn kept_change(before: &Kept, after: &Kept) -> KeptChange {
    KeptChange {
        listed: rows_change(&before.listed, &after.listed),
        held: rows_change(&before.held, &after.held),
        paused: after.paused,
        dropped: after.dropped,
        next: after.next,
        link: after.link.clone(),
    }
}

/// The list after a change.
#[must_use]
pub fn kept_after(kept: Kept, change: &KeptChange) -> Kept {
    Kept {
        listed: rows_after(kept.listed, &change.listed),
        held: rows_after(kept.held, &change.held),
        paused: change.paused,
        dropped: change.dropped,
        next: change.next,
        link: change.link.clone(),
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_pubsub(mut pages: PubSubPages, event: &PubSubEvent) -> PubSubPages {
    match event {
        PubSubEvent::Opened { page } => pages.insert(page.fields.connection.as_str(), page.clone()),
        PubSubEvent::Changed { connection, page: fields } => {
            pages.change(connection.as_str(), |page| Some(PubSubPage { fields: fields.clone(), kept: page.kept }));
        }
        PubSubEvent::Kept { connection, change } => {
            pages.change(connection.as_str(), |page| {
                Some(PubSubPage { kept: kept_after(page.kept, change), fields: page.fields })
            });
        }
        PubSubEvent::Forgotten { connection } => {
            pages.remove(connection.as_str());
        }
    }
    pages
}
