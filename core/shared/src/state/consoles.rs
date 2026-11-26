//! The part of the app's state about the console tabs of Redis connections (`console.show`): for each connection whose
//! console is open, what its own connection is in (`console.session`), its output (`console.output`) and its history
//! of commands (`console.history`). The main process changes it as commands are sent and answered; the history is
//! also kept in `state/<connection id>.json`, the output is not kept anywhere. Ported from
//! `src/shared/state/consoles.ts`.

use super::js::nullable;
use super::record::Record;
use crate::ids::ConnectionId;
use crate::js::serialize_opt_js_number;
use crate::json::{Bytes, serialize_js_number};
use crate::typed_reply::TypedReply;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};

/// The arguments of a command, the name first, each as the bytes the server receives.
pub type CommandArguments = Vec<Bytes>;

/// The protocol the console's connection reads replies in: RESP2 or RESP3, written `2` or `3`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Protocol {
    /// RESP2.
    Resp2,
    /// RESP3.
    Resp3,
}

impl Serialize for Protocol {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(match self {
            Self::Resp2 => 2,
            Self::Resp3 => 3,
        })
    }
}

impl<'de> Deserialize<'de> for Protocol {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        if number.to_bits() == 2.0_f64.to_bits() {
            Ok(Self::Resp2)
        } else if number.to_bits() == 3.0_f64.to_bits() {
            Ok(Self::Resp3)
        } else {
            Err(de::Error::custom(format!("a protocol is 2 or 3, not {number}")))
        }
    }
}

/// A transaction of the console: the commands queued, and whether the server rejected one of them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Transaction {
    /// The commands queued.
    pub queued: Vec<CommandArguments>,
    /// Whether the server rejected one of them.
    pub rejected: bool,
}

/// What the console's connection is in (glossary, "session (of the console)").
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConsoleSession {
    /// The database selected.
    pub database: u32,
    /// The transaction open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transaction: Option<Transaction>,
    /// Whether keys are watched.
    pub watching: bool,
    /// The protocol.
    pub protocol: Protocol,
}

/// A refusal shown under its command.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryRefusal {
    /// Its code.
    pub code: String,
    /// Its message.
    pub message: String,
    /// Whether it offers the Pub/Sub page.
    pub offers_pub_sub: bool,
}

/// One command of the output and what came of it (`console.output`); a line of notes alone when `line` is empty.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputEntry {
    /// Its number.
    pub id: u64,
    /// The prompt it was typed at: `db0>`.
    pub prompt: String,
    /// The line as typed, each secret argument written `***`; empty for notes that follow no command.
    pub line: String,
    /// When it was sent, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub sent_at: f64,
    /// How long the reply took, once it arrived.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub took_ms: Option<f64>,
    /// The reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<TypedReply>,
    /// The protocol the reply was read in.
    pub protocol: Protocol,
    /// The refusal shown under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<EntryRefusal>,
    /// What went wrong before a reply could arrive: the connection could not be opened, or closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The notes under the reply: a transaction that did not run, a stop, a connection opened again.
    pub notes: Vec<String>,
}

/// Where the console's own connection is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ConsoleStatus {
    Connecting,
    Ready,
    Running,
    Closed,
}

/// The console of one connection, as the main process keeps it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleState {
    /// The connection.
    pub connection: ConnectionId,
    /// Where its own connection is.
    pub status: ConsoleStatus,
    /// The name of the command waiting for its reply, in upper case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// What its connection is in.
    pub session: ConsoleSession,
    /// How many times the console's connection was opened: the flags read are kept for one opening.
    pub opened: u64,
    /// The output.
    pub entries: Vec<OutputEntry>,
    /// The history of commands of the connection, the oldest first (`console.history`).
    pub history: Vec<String>,
    /// How long the last reply took.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub last_reply_ms: Option<f64>,
}

/// The consoles, by connection.
pub type ConsolesState = Record<ConsoleState>;

/// The output keeps the last 500 commands with their replies (Datardo's choice).
pub const OUTPUT_KEEPS: usize = 500;

/// What a `changed` event sets; `running: null` (`Some(None)`) says that nothing runs any more.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct ConsoleChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ConsoleStatus>,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Option::is_none")]
    pub running: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<ConsoleSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<String>>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub last_reply_ms: Option<f64>,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum ConsolesEvent {
    /// A console was opened.
    Opened {
        /// The console.
        console: ConsoleState,
    },
    /// A console changed.
    Changed {
        /// Its connection.
        connection: ConnectionId,
        /// What changed.
        change: ConsoleChange,
    },
    /// Adds an entry to the output, or replaces the one of the same id.
    Entry {
        /// Its connection.
        connection: ConnectionId,
        /// The entry.
        entry: OutputEntry,
    },
    /// The output was cleared.
    Cleared {
        /// Its connection.
        connection: ConnectionId,
    },
    /// The console's tab was closed.
    Forgotten {
        /// Its connection.
        connection: ConnectionId,
    },
}

/// No console open.
#[must_use]
pub fn initial_consoles_state() -> ConsolesState {
    Record::new()
}

/// The output once cleared: only the command still waiting for its reply, when one is.
#[must_use]
pub fn cleared_entries(entries: Vec<OutputEntry>) -> Vec<OutputEntry> {
    entries
        .into_iter()
        .filter(|entry| {
            !entry.line.is_empty()
                && entry.reply.is_none()
                && entry.refusal.is_none()
                && entry.failure.is_none()
                && entry.took_ms.is_none()
        })
        .collect()
}

/// The output once an entry is added or replaced: the oldest dropped from the top beyond 500.
#[must_use]
pub fn entries_with(mut entries: Vec<OutputEntry>, entry: &OutputEntry) -> Vec<OutputEntry> {
    if let Some(found) = entries.iter_mut().find(|each| each.id == entry.id) {
        *found = entry.clone();
        return entries;
    }
    entries.push(entry.clone());
    let over = entries.len().saturating_sub(OUTPUT_KEEPS);
    entries.drain(..over);
    entries
}

fn changed(console: ConsoleState, change: &ConsoleChange) -> ConsoleState {
    let change = change.clone();
    ConsoleState {
        status: change.status.unwrap_or(console.status),
        running: change.running.unwrap_or(console.running),
        session: change.session.unwrap_or(console.session),
        opened: change.opened.unwrap_or(console.opened),
        history: change.history.unwrap_or(console.history),
        last_reply_ms: change.last_reply_ms.or(console.last_reply_ms),
        ..console
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_consoles(mut state: ConsolesState, event: &ConsolesEvent) -> ConsolesState {
    match event {
        ConsolesEvent::Opened { console } => state.insert(console.connection.as_str(), console.clone()),
        ConsolesEvent::Changed { connection, change } => {
            state.change(connection.as_str(), |console| Some(changed(console, change)));
        }
        ConsolesEvent::Entry { connection, entry } => {
            state.change(connection.as_str(), |console| {
                Some(ConsoleState { entries: entries_with(console.entries, entry), ..console })
            });
        }
        ConsolesEvent::Cleared { connection } => {
            state.change(connection.as_str(), |console| {
                Some(ConsoleState { entries: cleared_entries(console.entries), ..console })
            });
        }
        ConsolesEvent::Forgotten { connection } => {
            state.remove(connection.as_str());
        }
    }
    state
}
