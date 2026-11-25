//! Ported from `src/features/pubsub/text.ts`
//! The text of the interface of the Pub/Sub area, word for word as its cards write it (R10.1).

use datardo_shared::text_units::group_thousands;

/// `3 keys`, `1 key`: the count with its thousands grouped, and the word for one or for many.
fn count(number: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(number), if number == 1.0 { one } else { many })
}

/// The texts of `show`.
pub mod show {
    use crate::pubsub::text::count;
    use datardo_shared::text_units::group_thousands;
    use datardo_shared::text_units::js_number_text;

    /// *Pub/Sub*
    pub const TITLE: &str = "Pub/Sub";

    /// *Channel or pattern*
    pub const NAME_FIELD: &str = "Channel or pattern";

    /// The texts of `kinds`.
    pub mod kinds {
        /// *Auto*
        pub const AUTO: &str = "Auto";

        /// *Channel*
        pub const CHANNEL: &str = "Channel";

        /// *Pattern*
        pub const PATTERN: &str = "Pattern";
    }

    /// *Subscribe*
    pub const SUBSCRIBE: &str = "Subscribe";

    /// *Filter messages*
    pub const FILTER: &str = "Filter messages";

    /// *Events of*
    pub const EVENTS_OF: &str = "Events of";

    /// *Off*
    pub const OFF: &str = "Off";

    /// *Export…*
    pub const EXPORT: &str = "Export…";

    /// *Publish…*
    pub const PUBLISH: &str = "Publish…";

    /// *● Listening*
    pub const LISTENING: &str = "● Listening";

    /// *❚❚ Paused*
    pub const PAUSED: &str = "❚❚ Paused";

    /// `❚❚ Paused · ${groupThousands(held)} new`
    #[must_use]
    pub fn paused_new(held: f64) -> String {
        format!("❚❚ Paused · {} new", group_thousands(held))
    }

    /// *○ Connecting…*
    pub const CONNECTING: &str = "○ Connecting…";

    /// *■ Disconnected*
    pub const DISCONNECTED: &str = "■ Disconnected";

    /// `■ Disconnected · trying again in ${String(seconds)} s`
    #[must_use]
    pub fn retrying_in(seconds: f64) -> String {
        format!("■ Disconnected · trying again in {} s", js_number_text(seconds))
    }

    /// *■ Not subscribed*
    pub const NOT_SUBSCRIBED: &str = "■ Not subscribed";

    /// *■ Not connected*
    pub const NOT_CONNECTED: &str = "■ Not connected";

    /// *Connect*
    pub const CONNECT: &str = "Connect";

    /// `${count(subscriptions, 'subscription', 'subscriptions')} · ${messages}`
    #[must_use]
    pub fn counts(subscriptions: f64, messages: &str) -> String {
        format!("{} · {messages}", count(subscriptions, "subscription", "subscriptions"))
    }

    /// *Read-only*
    pub const READ_ONLY: &str = "Read-only";

    /// `The connection ${connection} is read-only.`
    #[must_use]
    pub fn read_only_publish(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }

    /// `${mongo} has no channel prefix: the pattern * receives every message of ${redis}, not only the events of redis-oplog.`
    #[must_use]
    pub fn no_prefix(mongo: &str, redis: &str) -> String {
        format!(
            "{mongo} has no channel prefix: the pattern * receives every message of {redis}, not only the events of redis-oplog."
        )
    }

    /// *Nothing is written: the page only opens.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written: the page only opens.";

    /// `keep the kind and the filter of the Pub/Sub page of ${connection} with its tab`
    #[must_use]
    pub fn keep_step(connection: &str) -> String {
        format!("keep the kind and the filter of the Pub/Sub page of {connection} with its tab")
    }
}

/// The texts of `subscribe`.
pub mod subscribe {
    /// `Subscribe to ${names}`
    #[must_use]
    pub fn title(names: &str) -> String {
        format!("Subscribe to {names}")
    }

    /// *Subscribe to a channel*
    pub const QUESTION: &str = "Subscribe to a channel";

    /// *Kind*
    pub const KIND: &str = "Kind";

    /// `Already subscribed to ${names}.`
    #[must_use]
    pub fn already_subscribed(names: &str) -> String {
        format!("Already subscribed to {names}.")
    }

    /// *A Pub/Sub page holds up to 100 subscriptions. Use a pattern to follow many channels.*
    pub const TOO_MANY: &str = "A Pub/Sub page holds up to 100 subscriptions. Use a pattern to follow many channels.";

    /// `${connection} is not connected.`
    #[must_use]
    pub fn not_connected(connection: &str) -> String {
        format!("{connection} is not connected.")
    }

    /// `open a connection to ${hosts} for Pub/Sub`
    #[must_use]
    pub fn open(hosts: &str) -> String {
        format!("open a connection to {hosts} for Pub/Sub")
    }

    /// `add ${names} to the subscriptions of the Pub/Sub page of ${connection}`
    #[must_use]
    pub fn add(names: &str, connection: &str) -> String {
        format!("add {names} to the subscriptions of the Pub/Sub page of {connection}")
    }

    /// `The user of this connection may not subscribe to ${names}: ${message}`
    #[must_use]
    pub fn not_allowed(names: &str, message: &str) -> String {
        format!("The user of this connection may not subscribe to {names}: {message}")
    }

    /// *Nothing is written: a subscription changes only what the server sends to Datardo’s own connection. Unsubscribe ends it.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written: a subscription changes only what the server sends to Datardo’s own connection. Unsubscribe ends it.";
}

/// The texts of `unsubscribe`.
pub mod unsubscribe {
    /// `Unsubscribe from ${names}`
    #[must_use]
    pub fn title(names: &str) -> String {
        format!("Unsubscribe from {names}")
    }

    /// *Unsubscribe from all*
    pub const ALL: &str = "Unsubscribe from all";

    /// `remove ${names} from the subscriptions of the Pub/Sub page of ${connection}`
    #[must_use]
    pub fn remove(names: &str, connection: &str) -> String {
        format!("remove {names} from the subscriptions of the Pub/Sub page of {connection}")
    }

    /// `close the Pub/Sub connection to ${connection}`
    #[must_use]
    pub fn close(connection: &str) -> String {
        format!("close the Pub/Sub connection to {connection}")
    }

    /// *Nothing is written. Subscribing again starts it again; the messages published in between are not received.*
    pub const CANNOT_UNDO: &str =
        "Nothing is written. Subscribing again starts it again; the messages published in between are not received.";
}

/// The texts of `pause`.
pub mod pause {
    use datardo_shared::text_units::group_thousands;

    /// *Pause*
    pub const PAUSE: &str = "Pause";

    /// *Resume*
    pub const RESUME: &str = "Resume";

    /// `Resume (${groupThousands(held)})`
    #[must_use]
    pub fn resume_held(held: f64) -> String {
        format!("Resume ({})", group_thousands(held))
    }

    /// *Pause Pub/Sub messages*
    pub const PAUSE_TITLE: &str = "Pause Pub/Sub messages";

    /// *Resume Pub/Sub messages*
    pub const RESUME_TITLE: &str = "Resume Pub/Sub messages";

    /// `pause the messages of the Pub/Sub page of ${connection}`
    #[must_use]
    pub fn pause_step(connection: &str) -> String {
        format!("pause the messages of the Pub/Sub page of {connection}")
    }

    /// `resume the messages of the Pub/Sub page of ${connection}`
    #[must_use]
    pub fn resume_step(connection: &str) -> String {
        format!("resume the messages of the Pub/Sub page of {connection}")
    }

    /// *Nothing is written. Resume ends the pause.*
    pub const CANNOT_UNDO: &str = "Nothing is written. Resume ends the pause.";
}

/// The texts of `clear`.
pub mod clear {
    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// *Clear Pub/Sub messages*
    pub const TITLE: &str = "Clear Pub/Sub messages";

    /// *Empty the list. The messages are not kept anywhere else.*
    pub const TOOLTIP: &str = "Empty the list. The messages are not kept anywhere else.";

    /// `clear the messages of the Pub/Sub page of ${connection}`
    #[must_use]
    pub fn step(connection: &str) -> String {
        format!("clear the messages of the Pub/Sub page of {connection}")
    }

    /// *The messages are kept nowhere else, and Redis does not have them any more.*
    pub const CANNOT_UNDO: &str = "The messages are kept nowhere else, and Redis does not have them any more.";
}

/// The texts of `copy`.
pub mod copy {
    use crate::pubsub::text::count;

    /// *Copy message*
    pub const MESSAGE: &str = "Copy message";

    /// *Copy channel*
    pub const CHANNEL: &str = "Copy channel";

    /// *Copy as JSON*
    pub const JSON: &str = "Copy as JSON";

    /// *Copy as PUBLISH command*
    pub const COMMAND: &str = "Copy as PUBLISH command";

    /// *Copy*
    pub const COPY: &str = "Copy";

    /// *Copy messages*
    pub const TITLE: &str = "Copy messages";

    /// `copy ${count(messages, 'message', 'messages')} to the clipboard`
    #[must_use]
    pub fn step(messages: f64) -> String {
        format!("copy {} to the clipboard", count(messages, "message", "messages"))
    }

    /// `Copied ${count(messages, 'message', 'messages')}.`
    #[must_use]
    pub fn copied(messages: f64) -> String {
        format!("Copied {}.", count(messages, "message", "messages"))
    }

    /// *It changes only the clipboard.*
    pub const CANNOT_UNDO: &str = "It changes only the clipboard.";
}

/// The texts of `export`.
pub mod export {
    use crate::pubsub::text::count;
    use datardo_shared::text_units::group_thousands;

    /// `Export ${count(messages, 'message', 'messages')}`
    #[must_use]
    pub fn title(messages: f64) -> String {
        format!("Export {}", count(messages, "message", "messages"))
    }

    /// *Export Pub/Sub messages*
    pub const QUESTION: &str = "Export Pub/Sub messages";

    /// *Export*
    pub const BUTTON: &str = "Export";

    /// *Messages*
    pub const MESSAGES: &str = "Messages";

    /// `The ${groupThousands(rows)} selected`
    #[must_use]
    pub fn selected(rows: f64) -> String {
        format!("The {} selected", group_thousands(rows))
    }

    /// `The ${groupThousands(rows)} shown by the filter`
    #[must_use]
    pub fn shown(rows: f64) -> String {
        format!("The {} shown by the filter", group_thousands(rows))
    }

    /// `All ${groupThousands(rows)}`
    #[must_use]
    pub fn all(rows: f64) -> String {
        format!("All {}", group_thousands(rows))
    }

    /// *Format*
    pub const FORMAT: &str = "Format";

    /// The texts of `formats`.
    pub mod formats {
        /// *JSON Lines*
        pub const JSONL: &str = "JSON Lines";

        /// *JSON*
        pub const JSON: &str = "JSON";

        /// *CSV*
        pub const CSV: &str = "CSV";
    }

    /// *File*
    pub const FILE: &str = "File";

    /// `Exported ${count(messages, 'message', 'messages')} to ${file}.`
    #[must_use]
    pub fn exported(messages: f64, file: &str) -> String {
        format!("Exported {} to {file}.", count(messages, "message", "messages"))
    }

    /// *There are no messages to export.*
    pub const EMPTY: &str = "There are no messages to export.";

    /// *It writes a file, which the user can delete.*
    pub const CANNOT_UNDO: &str = "It writes a file, which the user can delete.";
}

/// The texts of `publish`.
pub mod publish {
    use crate::pubsub::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Publish a message*
    pub const QUESTION: &str = "Publish a message";

    /// *Publish*
    pub const BUTTON: &str = "Publish";

    /// *Channel*
    pub const CHANNEL: &str = "Channel";

    /// *Message*
    pub const MESSAGE: &str = "Message";

    /// *Send as*
    pub const SEND_AS: &str = "Send as";

    /// The texts of `formats`.
    pub mod formats {
        /// *Text*
        pub const TEXT: &str = "Text";

        /// *JSON*
        pub const JSON: &str = "JSON";

        /// *Hexadecimal*
        pub const HEX: &str = "Hexadecimal";
    }

    /// *A published message cannot be taken back.*
    pub const TAKEN_BACK: &str = "A published message cannot be taken back.";

    /// `Publish to ${channel}`
    #[must_use]
    pub fn title(channel: &str) -> String {
        format!("Publish to {channel}")
    }

    /// `The connection ${connection} is read-only.`
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }

    /// *Type the channel to publish to.*
    pub const NO_CHANNEL: &str = "Type the channel to publish to.";

    /// `The message is not valid JSON: ${message}.`
    #[must_use]
    pub fn invalid_json(message: &str) -> String {
        format!("The message is not valid JSON: {message}.")
    }

    /// `Hexadecimal is pairs of the digits 0-9 and a-f: ${groupThousands(digits)} digits is not a whole number of bytes.`
    #[must_use]
    pub fn odd_hex(digits: f64) -> String {
        format!(
            "Hexadecimal is pairs of the digits 0-9 and a-f: {} digits is not a whole number of bytes.",
            group_thousands(digits)
        )
    }

    /// `Hexadecimal is pairs of the digits 0-9 and a-f: ${character} is not one.`
    #[must_use]
    pub fn not_hex(character: &str) -> String {
        format!("Hexadecimal is pairs of the digits 0-9 and a-f: {character} is not one.")
    }

    /// `The message is ${size}: this form sends up to 1 MB.`
    #[must_use]
    pub fn too_large(size: &str) -> String {
        format!("The message is {size}: this form sends up to 1 MB.")
    }

    /// clients === 0 ? `Published to ${channel}: no client is subscribed, so nobody received it.` : `Published to ${channel}: ${count(clients, 'client', 'clients')} received it.`
    #[must_use]
    pub fn published(channel: &str, clients: f64) -> String {
        if clients == 0.0 {
            format!("Published to {channel}: no client is subscribed, so nobody received it.")
        } else {
            format!("Published to {channel}: {} received it.", count(clients, "client", "clients"))
        }
    }

    /// *A message that was delivered cannot be withdrawn, and Redis keeps no copy of it.*
    pub const CANNOT_UNDO: &str = "A message that was delivered cannot be withdrawn, and Redis keeps no copy of it.";
}

/// The texts of `reconnect`.
pub mod reconnect {
    /// `The Pub/Sub connection closed at ${time}. Messages published since then are not received: Redis does not keep them.`
    #[must_use]
    pub fn banner(time: &str) -> String {
        format!(
            "The Pub/Sub connection closed at {time}. Messages published since then are not received: Redis does not keep them."
        )
    }

    /// *Reconnect now*
    pub const RECONNECT_NOW: &str = "Reconnect now";

    /// *Subscribe again*
    pub const TITLE: &str = "Subscribe again";

    /// `Disconnected from ${from} to ${to}: messages published in between were not received.`
    #[must_use]
    pub fn gap(from: &str, to: &str) -> String {
        format!("Disconnected from {from} to {to}: messages published in between were not received.")
    }

    /// *Nothing is written.*
    pub const CANNOT_UNDO: &str = "Nothing is written.";
}

/// The texts of `follow`.
pub mod follow {
    /// `Follow the events of ${mongo}`
    #[must_use]
    pub fn title(mongo: &str) -> String {
        format!("Follow the events of {mongo}")
    }

    /// *Follow events*
    pub const FOLLOW_EVENTS: &str = "Follow events";

    /// `open the Pub/Sub page of ${redis}`
    #[must_use]
    pub fn open_page(redis: &str) -> String {
        format!("open the Pub/Sub page of {redis}")
    }

    /// `show the events of ${mongo}`
    #[must_use]
    pub fn show_events(mongo: &str) -> String {
        format!("show the events of {mongo}")
    }

    /// *Show every message*
    pub const OFF_TITLE: &str = "Show every message";

    /// `show every message as its own row on the Pub/Sub page of ${redis}`
    #[must_use]
    pub fn off_step(redis: &str) -> String {
        format!("show every message as its own row on the Pub/Sub page of {redis}")
    }

    /// `${mongo} has no linked Redis connection. Link one in its connection form.`
    #[must_use]
    pub fn no_link(mongo: &str) -> String {
        format!("{mongo} has no linked Redis connection. Link one in its connection form.")
    }

    /// `${redis} is not connected.`
    #[must_use]
    pub fn not_connected(redis: &str) -> String {
        format!("{redis} is not connected.")
    }

    /// *Nothing is written. Events of › Off and Unsubscribe end it.*
    pub const CANNOT_UNDO: &str = "Nothing is written. Events of › Off and Unsubscribe end it.";
}

/// The texts of `subscriptions`.
pub mod subscriptions {
    /// *Subscriptions*
    pub const HEADER: &str = "Subscriptions";

    /// *Unsubscribe from all*
    pub const UNSUBSCRIBE_ALL: &str = "Unsubscribe from all";

    /// The texts of `kinds`.
    pub mod kinds {
        /// *channel*
        pub const CHANNEL: &str = "channel";

        /// *pattern*
        pub const PATTERN: &str = "pattern";
    }

    /// *Subscribing…*
    pub const SUBSCRIBING: &str = "Subscribing…";

    /// *Unsubscribe*
    pub const UNSUBSCRIBE: &str = "Unsubscribe";

    /// *Show only its messages*
    pub const SHOW_ONLY: &str = "Show only its messages";

    /// *Publish to this channel…*
    pub const PUBLISH_TO: &str = "Publish to this channel…";

    /// *Copy name*
    pub const COPY_NAME: &str = "Copy name";

    /// *No subscriptions.*
    pub const NONE: &str = "No subscriptions.";
}

/// The texts of `channels`.
pub mod channels {
    use crate::pubsub::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Active channels*
    pub const HEADER: &str = "Active channels";

    /// *Refresh*
    pub const REFRESH: &str = "Refresh";

    /// *Filter channels*
    pub const FILTER: &str = "Filter channels";

    /// *Subscribe*
    pub const SUBSCRIBE: &str = "Subscribe";

    /// *Publish to this channel…*
    pub const PUBLISH_TO: &str = "Publish to this channel…";

    /// *Copy name*
    pub const COPY_NAME: &str = "Copy name";

    /// *(this page too)*
    pub const THIS_PAGE: &str = "(this page too)";

    /// `${groupThousands(shown)} of ${count(all, 'channel', 'channels')}`
    #[must_use]
    pub fn more(shown: f64, all: f64) -> String {
        format!("{} of {}", group_thousands(shown), count(all, "channel", "channels"))
    }

    /// `${count(patterns, 'pattern', 'patterns')} subscribed on the server`
    #[must_use]
    pub fn patterns(patterns: f64) -> String {
        format!("{} subscribed on the server", count(patterns, "pattern", "patterns"))
    }

    /// *No active channels: nobody is subscribed to a channel by name.*
    pub const NONE: &str = "No active channels: nobody is subscribed to a channel by name.";

    /// `PUBSUB CHANNELS needs a user that may run it: ${message}`
    #[must_use]
    pub fn not_allowed(message: &str) -> String {
        format!("PUBSUB CHANNELS needs a user that may run it: {message}")
    }

    /// `This server does not allow PUBSUB CHANNELS: ${message}`
    #[must_use]
    pub fn unknown(message: &str) -> String {
        format!("This server does not allow PUBSUB CHANNELS: {message}")
    }
}

/// The texts of `messages`.
pub mod messages {
    use crate::pubsub::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Time*
    pub const TIME: &str = "Time";

    /// *Channel*
    pub const CHANNEL: &str = "Channel";

    /// *Message*
    pub const MESSAGE: &str = "Message";

    /// *Operation*
    pub const OPERATION: &str = "Operation";

    /// *Collection*
    pub const COLLECTION: &str = "Collection";

    /// *Document*
    pub const DOCUMENT: &str = "Document";

    /// *Fields*
    pub const FIELDS: &str = "Fields";

    /// `through the pattern ${pattern}`
    #[must_use]
    pub fn through_pattern(pattern: &str) -> String {
        format!("through the pattern {pattern}")
    }

    /// rows === 1 ? 'The list keeps the last 10,000 messages: 1 older one was dropped.' : `The list keeps the last 10,000 messages: ${groupThousands(rows)} older ones were dropped.`
    #[must_use]
    pub fn dropped(rows: f64) -> String {
        if rows == 1.0 {
            "The list keeps the last 10,000 messages: 1 older one was dropped.".to_owned()
        } else {
            format!("The list keeps the last 10,000 messages: {} older ones were dropped.", group_thousands(rows))
        }
    }

    /// *Publish again…*
    pub const PUBLISH_AGAIN: &str = "Publish again…";

    /// *Subscribe to this channel*
    pub const SUBSCRIBE_TO: &str = "Subscribe to this channel";

    /// `${groupThousands(rows)} selected`
    #[must_use]
    pub fn selected(rows: f64) -> String {
        format!("{} selected", group_thousands(rows))
    }

    /// *Clear selection*
    pub const CLEAR_SELECTION: &str = "Clear selection";

    /// `${groupThousands(rows)} new`
    #[must_use]
    pub fn new_rows(rows: f64) -> String {
        format!("{} new", group_thousands(rows))
    }

    /// count(rows, 'new message', 'new messages')
    #[must_use]
    pub fn announce(rows: f64) -> String {
        count(rows, "new message", "new messages")
    }

    /// *Subscribe to a channel or to a pattern to see its messages. A message published before you subscribe is not shown: Redis does not keep it.*
    pub const NOT_SUBSCRIBED: &str = "Subscribe to a channel or to a pattern to see its messages. A message published before you subscribe is not shown: Redis does not keep it.";

    /// *Listening. No message has arrived yet.*
    pub const LISTENING: &str = "Listening. No message has arrived yet.";

    /// *No message matches the filter.*
    pub const NO_MATCH: &str = "No message matches the filter.";
}

/// The texts of `inspect`.
pub mod inspect {
    use crate::pubsub::text::count;

    /// *Received*
    pub const RECEIVED: &str = "Received";

    /// *Through*
    pub const THROUGH: &str = "Through";

    /// `the channel ${channel}`
    #[must_use]
    pub fn through_channel(channel: &str) -> String {
        format!("the channel {channel}")
    }

    /// `the pattern ${pattern}`
    #[must_use]
    pub fn through_pattern(pattern: &str) -> String {
        format!("the pattern {pattern}")
    }

    /// *Size*
    pub const SIZE: &str = "Size";

    /// count(bytes, 'byte', 'bytes')
    #[must_use]
    pub fn bytes(bytes: f64) -> String {
        count(bytes, "byte", "bytes")
    }

    /// *Operation*
    pub const OPERATION: &str = "Operation";

    /// *Collection*
    pub const COLLECTION: &str = "Collection";

    /// *Document*
    pub const DOCUMENT: &str = "Document";

    /// *Fields*
    pub const FIELDS: &str = "Fields";

    /// *Channels*
    pub const CHANNELS: &str = "Channels";

    /// *Format*
    pub const FORMAT: &str = "Format";

    /// The texts of `formats`.
    pub mod formats {
        /// *Text*
        pub const TEXT: &str = "Text";

        /// *JSON*
        pub const JSON: &str = "JSON";

        /// *Hexadecimal*
        pub const HEX: &str = "Hexadecimal";
    }
}

/// The texts of `commands`.
pub mod commands {
    /// *Pub/Sub*
    pub const SHOW: &str = "Pub/Sub";

    /// *Subscribe to a channel…*
    pub const SUBSCRIBE: &str = "Subscribe to a channel…";

    /// *Unsubscribe*
    pub const UNSUBSCRIBE: &str = "Unsubscribe";

    /// *Unsubscribe from all channels*
    pub const UNSUBSCRIBE_ALL: &str = "Unsubscribe from all channels";

    /// *Pause Pub/Sub messages*
    pub const PAUSE: &str = "Pause Pub/Sub messages";

    /// *Resume Pub/Sub messages*
    pub const RESUME: &str = "Resume Pub/Sub messages";

    /// *Clear Pub/Sub messages*
    pub const CLEAR: &str = "Clear Pub/Sub messages";

    /// *Copy message*
    pub const COPY_MESSAGE: &str = "Copy message";

    /// *Copy channel*
    pub const COPY_CHANNEL: &str = "Copy channel";

    /// *Copy as JSON*
    pub const COPY_JSON: &str = "Copy as JSON";

    /// *Copy as PUBLISH command*
    pub const COPY_COMMAND: &str = "Copy as PUBLISH command";

    /// *Export Pub/Sub messages…*
    pub const EXPORT: &str = "Export Pub/Sub messages…";

    /// *Publish a message…*
    pub const PUBLISH: &str = "Publish a message…";

    /// *Follow redis-oplog events*
    pub const FOLLOW: &str = "Follow redis-oplog events";
}
