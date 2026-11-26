//! Ported from `src/features/pubsub/types.ts`
//! What the cards of the Pub/Sub area share: a subscription, a message as it arrived (its bytes kept, R5.5), the rows
//! of the list of messages, the redis-oplog event a message may be, the Pub/Sub page as the main process keeps it, and
//! how bytes are shown on one line (the rules of `value.format`, until that card is built).

use crate::console::copy_reply::hex_text;
use crate::console::reply::{quoted_string, utf8_text};
use crate::javascript::date_parts;
use datardo_shared::feature::Context;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, serialize_js_number};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use datardo_shared::text_units::{group_thousands, js_trim};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use crate::console::types::start_args;
pub use datardo_shared::state::pubsub::{
    EventRow, Gap, Kept, Message, MessageFilter, NameKind, OplogEvent, OplogLink, OplogOperation, PageConnection,
    PageFields, PubSubPage, PubSubPages, Row, Subscription, SubscriptionKind,
};

/// A message as it arrived, before `pubsub.keep` numbers it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Arrival {
    /// When Datardo received it, in milliseconds since 1970.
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

/// What arrives to the list, before `pubsub.keep` numbers it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Arrived {
    /// A message.
    Message(Arrival),
    /// The time the page's connection was closed.
    Gap {
        /// When the connection closed.
        #[serde(serialize_with = "serialize_js_number")]
        from: f64,
        /// When it opened again.
        #[serde(serialize_with = "serialize_js_number")]
        to: f64,
    },
}

/// What a message is delivered on: its channel, and the pattern it came through (`Pick<Message, 'channel' |
/// 'pattern'>`).
pub trait Delivered {
    /// Its channel.
    fn channel(&self) -> &Bytes;
    /// The pattern it arrived through.
    fn pattern(&self) -> Option<&Bytes>;
}

impl Delivered for Message {
    fn channel(&self) -> &Bytes {
        &self.channel
    }

    fn pattern(&self) -> Option<&Bytes> {
        self.pattern.as_ref()
    }
}

impl Delivered for Arrival {
    fn channel(&self) -> &Bytes {
        &self.channel
    }

    fn pattern(&self) -> Option<&Bytes> {
        self.pattern.as_ref()
    }
}

/// A Pub/Sub page just opened: nothing subscribed, nothing listed.
#[must_use]
pub fn opened_page(connection: ConnectionId, offset_minutes: i64) -> PubSubPage {
    PubSubPage {
        fields: PageFields {
            connection,
            page_connection: PageConnection::Closed,
            subscriptions: vec![],
            filter: MessageFilter { text: String::new(), subscription: None },
            name_kind: NameKind::Auto,
            events_of: None,
            last_channel: None,
            disconnected_at: None,
            tries: 0,
            retry_at: None,
            retry_error: None,
            field_error: None,
            selected: vec![],
            inspected: None,
            offset_minutes,
        },
        kept: Kept { listed: vec![], held: vec![], paused: false, dropped: 0, next: 1, link: None },
    }
}

/// The Pub/Sub page of a connection in the app's state, when one is open (the part of the state named `pubsubPages`).
#[must_use]
pub fn pubsub_page_of<'a>(state: &'a AppState, connection: &ConnectionId) -> Option<&'a PubSubPage> {
    state.pubsub_pages.get(connection.as_str())
}

/// What ends the id of a page's own client among the clients of the engines.
const PUBSUB_SUFFIX: &str = "#pubsub";

/// The name the server sees for the page's connection (`CLIENT LIST` shows `name=datardo-pubsub`).
pub const PUBSUB_CLIENT_NAME: &str = "datardo-pubsub";

/// The client of the page's own connection, as the engines know it: apart from the connection's ordinary client and
/// from the console's, since a connection that subscribes runs no other command on RESP2 and a flood of messages must
/// not delay the keys tabs.
#[must_use]
pub fn pubsub_client(connection: &ConnectionId) -> ConnectionId {
    ConnectionId::from(format!("{}{PUBSUB_SUFFIX}", connection.as_str()).as_str())
}

/// The connection whose Pub/Sub page a client of the engines is, or none when it is another client.
#[must_use]
pub fn pubsub_owner(client: &ConnectionId) -> Option<ConnectionId> {
    client.as_str().strip_suffix(PUBSUB_SUFFIX).map(ConnectionId::from)
}

/// The Redis connection a feature of the page was started on.
#[must_use]
pub fn page_connection_of(context: &Context) -> Option<ConnectionId> {
    match &context.target {
        Target::App | Target::Tab { .. } => context.state.nav.current.clone(),
        target => target.connection().cloned(),
    }
}

/// Text as the bytes Redis receives, in UTF-8.
#[must_use]
pub fn bytes_of(text: &str) -> Bytes {
    Bytes::from_text(text)
}

/// Whether two byte strings are equal, byte for byte.
#[must_use]
pub fn same_bytes(first: &[u8], second: &[u8]) -> bool {
    first == second
}

/// The bytes of lower-case hexadecimal digits, or none when they are not pairs of digits.
#[must_use]
pub fn bytes_of_hex(hex: &str) -> Option<Bytes> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    hex.as_bytes()
        .chunks(2)
        .map(|pair| std::str::from_utf8(pair).ok().and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect::<Option<Vec<u8>>>()
        .map(Bytes)
}

/// The bytes in lower-case hexadecimal, without spaces: `00ff41`.
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    hex_text(bytes)
}

/// The text of bytes that are valid UTF-8, strictly, or none.
#[must_use]
pub fn text_of(bytes: &[u8]) -> Option<String> {
    utf8_text(bytes)
}

/// A name as the lists write it: its text, or, when it is not valid UTF-8, as the console writes a string (`\xNN`).
#[must_use]
pub fn name_text(name: &[u8]) -> String {
    text_of(name).unwrap_or_else(|| quoted_string(name))
}

/// How bytes are shown when the user chose nothing (`value.format`, rules 1 to 5).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ShownFormat {
    Text,
    Json,
    Hex,
}

/// Text of at most this many bytes may be shown as JSON (`value.format`, Datardo's choice).
pub const JSON_MOST_BYTES: usize = 1_048_576;

/// Whether text holds a control character other than tab, line feed and carriage return: it is shown in hexadecimal.
fn holds_control_character(text: &str) -> bool {
    text.chars().any(|character| {
        let code = u32::from(character);
        let is_line_or_tab = code == 0x09 || code == 0x0a || code == 0x0d;
        !is_line_or_tab && (code < 0x20 || (0x7f..=0x9f).contains(&code))
    })
}

/// Whether `JSON.parse` reads the text: the grammar of JSON, with JavaScript's white space between tokens (space,
/// tab, line feed, carriage return) and any escape `\uXXXX`, a lone surrogate too.
pub(crate) fn parses_as_json(text: &str) -> bool {
    let mut reader = JsonReader { bytes: text.as_bytes(), at: 0 };
    reader.space();
    if !reader.value(0) {
        return false;
    }
    reader.space();
    reader.at == reader.bytes.len()
}

/// Reads JSON byte by byte, only to say whether it is valid.
struct JsonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl JsonReader<'_> {
    /// Deeper than this, the text is not read as JSON (JavaScript would run out of stack long before).
    const DEEPEST: usize = 10_000;

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &[u8]) -> bool {
        if self.bytes.get(self.at..self.at + word.len()) == Some(word) {
            self.at += word.len();
            true
        } else {
            false
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> bool {
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return false,
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if self.digits() == 0 {
                return false;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                return false;
            }
        }
        true
    }

    fn string(&mut self) -> bool {
        self.at += 1;
        loop {
            match self.peek() {
                None => return false,
                Some(b'"') => {
                    self.at += 1;
                    return true;
                }
                Some(b'\\') => {
                    self.at += 1;
                    match self.peek() {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => self.at += 1,
                        Some(b'u') => {
                            self.at += 1;
                            for _ in 0..4 {
                                if !self.peek().is_some_and(|byte| byte.is_ascii_hexdigit()) {
                                    return false;
                                }
                                self.at += 1;
                            }
                        }
                        _ => return false,
                    }
                }
                Some(byte) if byte < 0x20 => return false,
                Some(_) => self.at += 1,
            }
        }
    }

    fn items(&mut self, end: u8, depth: usize, object: bool) -> bool {
        self.at += 1;
        self.space();
        if self.peek() == Some(end) {
            self.at += 1;
            return true;
        }
        loop {
            if object {
                if self.peek() != Some(b'"') || !self.string() {
                    return false;
                }
                self.space();
                if self.peek() != Some(b':') {
                    return false;
                }
                self.at += 1;
                self.space();
            }
            if !self.value(depth + 1) {
                return false;
            }
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.space();
                }
                Some(byte) if byte == end => {
                    self.at += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn value(&mut self, depth: usize) -> bool {
        if depth > Self::DEEPEST {
            return false;
        }
        match self.peek() {
            Some(b'{') => self.items(b'}', depth, true),
            Some(b'[') => self.items(b']', depth, false),
            Some(b'"') => self.string(),
            Some(b't') => self.word(b"true"),
            Some(b'f') => self.word(b"false"),
            Some(b'n') => self.word(b"null"),
            Some(_) => self.number(),
            None => false,
        }
    }
}

fn is_json(text: &str) -> bool {
    let trimmed = js_trim(text);
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
        return false;
    }
    // Not JSON: the value is shown as text.
    parses_as_json(trimmed)
}

/// Text, JSON or hexadecimal, as `value.format` decides with no choice.
#[must_use]
pub fn shown_format(bytes: &[u8]) -> ShownFormat {
    let Some(text) = text_of(bytes).filter(|text| !holds_control_character(text)) else {
        return ShownFormat::Hex;
    };
    if bytes.len() <= JSON_MOST_BYTES && is_json(&text) { ShownFormat::Json } else { ShownFormat::Text }
}

/// A value on one line is cut after this many characters, with `…` (`value.format`, compact; Datardo's choice).
pub const LINE_MOST_CHARACTERS: usize = 200;

/// A value in hexadecimal on one line shows this many bytes, then `…` and its length (Datardo's choice).
pub const LINE_MOST_BYTES: usize = 32;

/// Bytes on one line, as `value.format` writes them compact: text with `↵` and `→`, or pairs of hexadecimal digits.
#[must_use]
pub fn line_text(bytes: &[u8]) -> String {
    if shown_format(bytes) == ShownFormat::Hex {
        let pairs = bytes.iter().take(LINE_MOST_BYTES).map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
        return if bytes.len() > LINE_MOST_BYTES {
            format!("{pairs} … ({} bytes)", group_thousands(bytes.len() as f64))
        } else {
            pairs
        };
    }
    // `/\r?\n|\r/gu` as `↵`, then `\t` as `→`.
    let text = text_of(bytes).unwrap_or_default().replace("\r\n", "↵").replace(['\n', '\r'], "↵").replace('\t', "→");
    let characters: Vec<char> = text.chars().collect();
    if characters.len() > LINE_MOST_CHARACTERS {
        let mut cut: String = characters.iter().take(LINE_MOST_CHARACTERS).collect();
        cut.push('…');
        cut
    } else {
        text
    }
}

/// The text a value is searched and copied as: its text, or its hexadecimal digits when it is shown in hexadecimal.
#[must_use]
pub fn searched_text(bytes: &[u8]) -> String {
    if shown_format(bytes) == ShownFormat::Hex { hex_of(bytes) } else { text_of(bytes).unwrap_or_default() }
}

/// A message or a gap: a row of the list that is not an event (`Message | Gap`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MessageOrGap {
    /// A message.
    Message(Message),
    /// A gap.
    Gap(Gap),
}

impl MessageOrGap {
    /// Its number.
    #[must_use]
    pub fn number(&self) -> u64 {
        match self {
            Self::Message(message) => message.number,
            Self::Gap(gap) => gap.number,
        }
    }

    /// It as a row of its own.
    #[must_use]
    pub fn into_row(self) -> Row {
        match self {
            Self::Message(message) => Row::Message(message),
            Self::Gap(gap) => Row::Gap(gap),
        }
    }
}

/// The messages of the rows, in the order they arrived; a gap stays a row of its own.
#[must_use]
pub fn messages_of(rows: &[Row]) -> Vec<MessageOrGap> {
    let mut messages: Vec<MessageOrGap> = rows
        .iter()
        .flat_map(|row| match row {
            Row::Event(event) => event.messages.iter().cloned().map(MessageOrGap::Message).collect::<Vec<_>>(),
            Row::Message(message) => vec![MessageOrGap::Message(message.clone())],
            Row::Gap(gap) => vec![MessageOrGap::Gap(gap.clone())],
        })
        .collect();
    messages.sort_by_key(MessageOrGap::number);
    messages
}

/// An operation as its event says it: `insert`, `update`, `remove`.
#[must_use]
pub fn operation_text(operation: OplogOperation) -> &'static str {
    match operation {
        OplogOperation::Insert => "insert",
        OplogOperation::Update => "update",
        OplogOperation::Remove => "remove",
    }
}

/// The rows the list keeps, the held ones last: what is selected, copied and exported is found among them.
#[must_use]
pub fn kept_rows(kept: &Kept) -> Vec<Row> {
    kept.listed.iter().chain(&kept.held).cloned().collect()
}

/// A channel or a pattern named in the arguments of an intent or a step as `{ kind, hex }`, its name in hexadecimal.
pub type NamedSubscription = datardo_shared::state::pubsub::SubscriptionChoice;

/// A subscription as a [`NamedSubscription`]: its kind and its name.
#[must_use]
pub fn named(subscription: &Subscription) -> NamedSubscription {
    NamedSubscription { kind: subscription.kind, name: subscription.name.clone() }
}

/// The subscription `{ kind, hex }` names, when it is one.
#[must_use]
pub fn named_subscription(value: Option<&Json>) -> Option<NamedSubscription> {
    let fields = value?.as_object()?;
    let name = fields.get("hex").and_then(Json::as_str).and_then(bytes_of_hex);
    let kind = match fields.get("kind").and_then(Json::as_str) {
        Some("channel") => SubscriptionKind::Channel,
        Some("pattern") => SubscriptionKind::Pattern,
        _ => return None,
    };
    name.map(|name| NamedSubscription { kind, name })
}

/// A subscription as the arguments of an intent or a step name it: `{ kind, hex }`.
#[must_use]
pub fn subscription_args(subscription: &NamedSubscription) -> Json {
    json!({ "kind": subscription.kind, "hex": hex_of(subscription.name.as_slice()) })
}

/// Whether a message arrived through a subscription: a channel by its name, or a pattern it matched.
#[must_use]
pub fn is_through<T: Delivered + ?Sized>(message: &T, subscription: &NamedSubscription) -> bool {
    match subscription.kind {
        SubscriptionKind::Pattern => message.pattern().is_some_and(|pattern| pattern == &subscription.name),
        SubscriptionKind::Channel => message.pattern().is_none() && message.channel() == &subscription.name,
    }
}

/// The rows whose numbers are given, in the order of the list.
#[must_use]
pub fn rows_numbered(rows: &[Row], numbers: &[u64]) -> Vec<Row> {
    rows.iter().filter(|row| numbers.contains(&row.number())).cloned().collect()
}

/// A moment as the computer's clock shows it, in the time zone `offsetMinutes` east of UTC, each part as written.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct LocalTime {
    pub year: String,
    pub month: String,
    pub day: String,
    pub hours: String,
    pub minutes: String,
    pub seconds: String,
    pub milliseconds: String,
}

/// The parts of a moment, in milliseconds since 1970, on the computer's clock. An invalid date gives `NaN` in each
/// part, as the getters of `Date` do.
#[must_use]
pub fn local_time(milliseconds: f64, offset_minutes: i64) -> LocalTime {
    let Some(parts) = date_parts(milliseconds + offset_minutes as f64 * 60_000.0) else {
        let nan = || "NaN".to_owned();
        return LocalTime {
            year: nan(),
            month: nan(),
            day: nan(),
            hours: nan(),
            minutes: nan(),
            seconds: nan(),
            milliseconds: nan(),
        };
    };
    LocalTime {
        year: parts.year.to_string(),
        month: format!("{:02}", parts.month),
        day: format!("{:02}", parts.day),
        hours: format!("{:02}", parts.hours),
        minutes: format!("{:02}", parts.minutes),
        seconds: format!("{:02}", parts.seconds),
        milliseconds: format!("{:03}", parts.milliseconds),
    }
}

/// The time of day to the second: `14:05:09`.
#[must_use]
pub fn clock_text(milliseconds: f64, offset_minutes: i64) -> String {
    let time = local_time(milliseconds, offset_minutes);
    format!("{}:{}:{}", time.hours, time.minutes, time.seconds)
}

/// The number of messages, by the cards' words: *1 message*, *1,204 messages*.
#[must_use]
pub fn messages_text(count: usize) -> String {
    format!("{} {}", group_thousands(count as f64), if count == 1 { "message" } else { "messages" })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_as_json_parse_does() {
        for valid in ["{}", "[]", r#"{"a":[1,-2.5e+3,true,false,null,"é\ud800"]}"#, " [ 0 ] "] {
            assert!(parses_as_json(valid), "{valid}");
        }
        for invalid in ["{", "[1,]", "{\"a\":}", "01", "1.", "\"\t\"", "[1] x", "{'a':1}", ""] {
            assert!(!parses_as_json(invalid), "{invalid}");
        }
    }

    #[test]
    fn writes_bytes_on_one_line() {
        assert_eq!(line_text(&[0, 255, 65]), "00 ff 41");
        assert_eq!(line_text(b"a\r\nb\rc\nd\te"), "a↵b↵c↵d→e");
        assert_eq!(shown_format(b" {\"a\":1}"), ShownFormat::Json);
        assert_eq!(shown_format(b"{nope"), ShownFormat::Text);
        assert_eq!(line_text(&[0; 40]), format!("{} … (40 bytes)", vec!["00"; 32].join(" ")));
    }

    #[test]
    fn names_the_client_of_a_page() {
        let client = pubsub_client(&ConnectionId::from("c-cache"));
        assert_eq!(client.as_str(), "c-cache#pubsub");
        assert_eq!(pubsub_owner(&client), Some(ConnectionId::from("c-cache")));
        assert_eq!(pubsub_owner(&ConnectionId::from("c-cache")), None);
    }
}
