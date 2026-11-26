//! Ported from `src/features/server/types.ts`
//! What the features of the Server area share: the sections of the page, what a read of a part gives (its value, or
//! the sentence of `server.unavailable`), the controls the views return, and how the replies of Redis are read (bytes
//! as text, a map on RESP3 or a flat array on RESP2, numbers written as text).

use super::text;
use datardo_shared::engine_request::{RedisReply, RedisRequest, redis_command_bytes};
use datardo_shared::feature::Reply;
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{is_integer, js_number_text, js_trim, string_to_number, text_decode};
use datardo_shared::json::{Bytes, Json, JsonObject};
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use datardo_shared::zone::LocalZone;
use serde::ser::{Error as _, SerializeMap};
use serde::{Deserialize, Serialize, Serializer};
use std::cmp::Ordering;

pub use crate::connection::overview::size_text;

/// The sections of the Server page, in the order of the section bar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ServerSection {
    Overview,
    Clients,
    SlowLog,
    Memory,
    Replication,
    Configuration,
}

impl ServerSection {
    /// The section as the TypeScript writes it: `slow-log`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Clients => "clients",
            Self::SlowLog => "slow-log",
            Self::Memory => "memory",
            Self::Replication => "replication",
            Self::Configuration => "configuration",
        }
    }
}

/// The sections in the order of the section bar.
pub const SERVER_SECTIONS: [ServerSection; 6] = [
    ServerSection::Overview,
    ServerSection::Clients,
    ServerSection::SlowLog,
    ServerSection::Memory,
    ServerSection::Replication,
    ServerSection::Configuration,
];

/// How long the server may take for each command of the page, in ms (R9.2; Datardo's choice, as the tree's).
pub const SERVER_TIME_LIMIT_MS: u64 = 5000;

/// The kinds of `server.unavailable`: the user lacks a permission, the server lacks the command, it is loading.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum UnavailableKind {
    NotAllowed,
    NotThere,
    Loading,
    Other,
}

/// A command the server refused, as a part of the page says it (`server.unavailable`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unavailable {
    /// The command as the page sent it, with its subcommand and without its arguments: `CLIENT LIST`.
    pub command: String,
    /// Its kind.
    pub kind: UnavailableKind,
    /// The sentence.
    pub sentence: String,
    /// Whether the automatic refresh sends the command again; otherwise only **Refresh** and choosing the section do.
    pub retries: bool,
}

/// What the read of one part of a section gave: its value, or the sentence of the command the server refused. A value
/// that is JSON's nothing (`undefined` in TypeScript) is left out, as `{ kind: 'read' }`.
#[derive(Clone, PartialEq, Debug)]
pub enum PartRead<T> {
    /// `{ kind: 'read', value }`.
    Read(T),
    /// `{ kind: 'unavailable', unavailable }`.
    Unavailable(Unavailable),
}

impl<T: Serialize> Serialize for PartRead<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Read(value) => {
                let value = serde_json::to_value(value).map_err(S::Error::custom)?;
                map.serialize_entry("kind", "read")?;
                if !value.is_null() {
                    map.serialize_entry("value", &value)?;
                }
            }
            Self::Unavailable(unavailable) => {
                map.serialize_entry("kind", "unavailable")?;
                map.serialize_entry("unavailable", unavailable)?;
            }
        }
        map.end()
    }
}

impl<T> PartRead<T> {
    /// The value of a part, when it was read.
    #[must_use]
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Read(value) => Some(value),
            Self::Unavailable(_) => None,
        }
    }

    /// What the server refused, when it did.
    #[must_use]
    pub fn unavailable(&self) -> Option<&Unavailable> {
        match self {
            Self::Read(_) => None,
            Self::Unavailable(unavailable) => Some(unavailable),
        }
    }
}

impl PartRead<Json> {
    /// A part as the JSON of a read gives it back (`{ kind: 'read', value }`), its value as JSON, `null` when absent.
    #[must_use]
    pub fn from_json(value: Option<&Json>) -> Option<Self> {
        let object = value?.as_object()?;
        match object.get("kind").and_then(Json::as_str) {
            Some("read") => Some(Self::Read(object.get("value").cloned().unwrap_or(Json::Null))),
            Some("unavailable") => {
                serde_json::from_value(object.get("unavailable")?.clone()).ok().map(Self::Unavailable)
            }
            _ => None,
        }
    }
}

/// A part that was read.
#[must_use]
pub fn read_part<T>(value: T) -> PartRead<T> {
    PartRead::Read(value)
}

/// The value of a part, when it was read.
#[must_use]
pub fn value_of<T>(part: Option<&PartRead<T>>) -> Option<&T> {
    part.and_then(PartRead::value)
}

/// The sentence of a part the server refused, for the error line of the part.
#[must_use]
pub fn sentence_of<T>(part: Option<&PartRead<T>>) -> Option<String> {
    part.and_then(PartRead::unavailable).map(|unavailable| unavailable.sentence.clone())
}

/// A name and its value, as the inspector island shows every field the server gave.
pub type NamedValue = (String, String);

/// What the inspector island shows of the row or tile selected: every field with its value.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Inspection {
    /// Its title.
    pub title: String,
    /// The fields.
    pub fields: Vec<NamedValue>,
}

/// How a number is colored: as the rest, or in the warning or the error color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Tone {
    Ordinary,
    Warning,
    Error,
}

/// A line of a tile, with its color.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ToneLine {
    /// The text.
    pub text: String,
    /// Its color.
    pub tone: Tone,
}

/// A control of the page: a feature it starts, or something the window does itself (copy a text).
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ServerControl {
    /// A control that starts a feature.
    Start {
        /// Its text.
        label: String,
        /// The control's identifier, written whole, as `data-feature` carries it; absent when the card of the
        /// feature it starts lists no place for it here.
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// The feature.
        feature: String,
        /// On what.
        target: Target,
        /// Whether it is enabled.
        enabled: bool,
        /// With what.
        #[serde(skip_serializing_if = "Option::is_none")]
        args: Option<Json>,
        /// The sentence of its tooltip when it is disabled.
        #[serde(rename = "disabledBecause", skip_serializing_if = "Option::is_none")]
        disabled_because: Option<String>,
    },
    /// A control that copies a text.
    Copy {
        /// Its text.
        label: String,
        /// What it copies.
        text: String,
    },
}

/// What a control that starts a feature starts it on, and whether it is enabled.
#[derive(Clone, PartialEq, Debug)]
pub struct StartOn {
    /// The target.
    pub target: Target,
    /// The arguments.
    pub args: Option<Json>,
    /// Why it is disabled.
    pub disabled_because: Option<String>,
    /// Disabled with no sentence: while what it started runs.
    pub busy: bool,
}

impl StartOn {
    /// On a target, enabled, with no arguments.
    #[must_use]
    pub fn target(target: Target) -> Self {
        Self { target, args: None, disabled_because: None, busy: false }
    }
}

/// A control that starts a feature. `element` is written whole by the caller, or `None` when it has none.
#[must_use]
pub fn start_control(label: &str, element: Option<&str>, feature: &str, on: StartOn) -> ServerControl {
    ServerControl::Start {
        label: label.to_owned(),
        element: element.map(str::to_owned),
        feature: feature.to_owned(),
        enabled: on.disabled_because.is_none() && !on.busy,
        target: on.target,
        args: on.args,
        disabled_because: on.disabled_because,
    }
}

/// A control that copies a text.
#[must_use]
pub fn copy_control(label: &str, text: &str) -> ServerControl {
    ServerControl::Copy { label: label.to_owned(), text: text.to_owned() }
}

/// The target of a connection.
#[must_use]
pub fn connection_target(connection: &ConnectionId) -> Target {
    Target::Connection { connection: connection.clone() }
}

/// A command of the page on the connection's ordinary client, in db0, with the page's time limit.
#[must_use]
pub fn server_command(words: &[&str]) -> RedisRequest {
    server_command_bytes(words.iter().map(|word| Bytes::from_text(word)).collect())
}

/// A command of the page of words of bytes.
#[must_use]
pub fn server_command_bytes(words: Vec<Bytes>) -> RedisRequest {
    RedisRequest { time_limit_ms: Some(SERVER_TIME_LIMIT_MS), ..redis_command_bytes(0, words) }
}

/// The reply of Redis a reply is, when it is one.
#[must_use]
pub fn redis_of(reply: Option<&Reply>) -> Option<&RedisReply> {
    match reply {
        Some(Reply::Redis(reply)) => Some(reply),
        _ => None,
    }
}

/// A reply of text (bytes, or a string) as text; anything else as an empty text.
#[must_use]
pub fn text_of(reply: Option<&RedisReply>) -> String {
    match reply {
        Some(RedisReply::Bytes(bytes)) => text_decode(bytes.as_slice()),
        Some(RedisReply::Number(number)) => js_number_text(*number),
        _ => String::new(),
    }
}

/// The message of a request that failed, given to `parse` in place of its reply (`{ kind: 'error', message }`, as the
/// tree's reads take it); `None` for a reply.
#[must_use]
pub fn failure_of(reply: Option<&Reply>) -> Option<String> {
    match reply? {
        Reply::Failed { message, .. } => Some(message.clone()),
        Reply::Redis(RedisReply::Error { message, .. }) => Some(message.clone()),
        Reply::Mongo(json) | Reply::App(json) => {
            let object = json.as_object()?;
            (object.get("kind").and_then(Json::as_str) == Some("error"))
                .then(|| object.get("message").and_then(Json::as_str).map(str::to_owned))
                .flatten()
        }
        Reply::Redis(_) => None,
    }
}

/// The pairs of a reply of names and values: a map on RESP3, a flat array of names and values on RESP2.
#[must_use]
pub fn pairs_of(reply: Option<&RedisReply>) -> Vec<(String, Option<&RedisReply>)> {
    match reply {
        Some(RedisReply::Array(items)) => items
            .iter()
            .enumerate()
            .step_by(2)
            .map(|(index, name)| (text_of(Some(name)), items.get(index + 1)))
            .collect(),
        Some(RedisReply::Map { entries, .. }) => {
            entries.iter().map(|(name, value)| (text_of(Some(name)), Some(value))).collect()
        }
        _ => Vec::new(),
    }
}

/// A number of a reply: an integer or a double, or text that is a number (`63.42`, as RESP2 writes a double).
#[must_use]
pub fn number_of_reply(reply: Option<&RedisReply>) -> Option<f64> {
    match reply {
        Some(RedisReply::Number(number)) => Some(*number),
        Some(RedisReply::Bytes(_)) => number_of_text(Some(&text_of(reply))),
        _ => None,
    }
}

/// Whether a text is `-?\d+(\.\d+)?(e[+-]?\d+)?`, without case.
fn is_number_text(text: &str) -> bool {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let rest = text.strip_prefix('-').unwrap_or(text);
    let whole = digits(rest);
    if whole == 0 {
        return false;
    }
    let mut rest = rest.get(whole..).unwrap_or_default();
    if let Some(fraction) = rest.strip_prefix('.') {
        let count = digits(fraction);
        if count == 0 {
            return false;
        }
        rest = fraction.get(count..).unwrap_or_default();
    }
    if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        let count = digits(exponent);
        return count > 0 && count == exponent.len();
    }
    rest.is_empty()
}

/// A number written as text, `-1`, `1.08`; `None` when it is missing or not a number.
#[must_use]
pub fn number_of_text(value: Option<&str>) -> Option<f64> {
    let value = value?;
    is_number_text(js_trim(value)).then(|| string_to_number(value))
}

/// The fields of the arguments of a read or of an intent, as an object.
#[must_use]
pub fn args_of(args: Option<&Json>) -> Option<&JsonObject> {
    args.and_then(Json::as_object)
}

/// A text field of the arguments, or an empty text.
#[must_use]
pub fn text_arg(args: Option<&Json>, name: &str) -> String {
    text_arg_or(args, name, "")
}

/// A text field of the arguments, or the default.
#[must_use]
pub fn text_arg_or(args: Option<&Json>, name: &str, otherwise: &str) -> String {
    args_of(args).and_then(|args| args.get(name)).and_then(Json::as_str).unwrap_or(otherwise).to_owned()
}

/// A whole number field of the arguments, or the default.
#[must_use]
pub fn whole_arg(args: Option<&Json>, name: &str, otherwise: f64) -> f64 {
    args_of(args)
        .and_then(|args| args.get(name))
        .and_then(Json::as_f64)
        .filter(|value| is_integer(*value) && *value >= 0.0)
        .unwrap_or(otherwise)
}

/// The hexadecimal of bytes: how a key's name travels in the arguments of a read.
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes of a hexadecimal text: each pair of hexadecimal digits found, as `/[0-9a-f]{2}/giu` finds them.
#[must_use]
pub fn bytes_of_hex(hex: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut high: Option<u8> = None;
    for character in hex.chars() {
        match (character.to_digit(16), high) {
            (Some(low), Some(first)) => {
                bytes.push(first * 16 + u8::try_from(low).unwrap_or_default());
                high = None;
            }
            (Some(digit), None) => high = u8::try_from(digit).ok(),
            (None, _) => high = None,
        }
    }
    bytes
}

/// Bytes compared as bytes, the shorter first when one starts the other.
#[must_use]
pub fn compare_bytes(one: &[u8], other: &[u8]) -> Ordering {
    one.cmp(other)
}

/// A number of bytes as a size (by 1,024, one decimal: `512 B`, `1.2 GB`), or `—` when it is missing.
#[must_use]
pub fn size_or_missing(bytes: Option<f64>) -> String {
    bytes.map_or_else(|| text::MISSING.to_owned(), size_text)
}

/// The tooltip of a size: *1,288,490,188 bytes*.
#[must_use]
pub fn bytes_tooltip(bytes: Option<f64>) -> Option<String> {
    bytes.map(|bytes| text::bytes(&group_thousands(bytes)))
}

/// A count with a separator of thousands, or `—` when it is missing.
#[must_use]
pub fn count_text(value: Option<f64>) -> String {
    value.map_or_else(|| text::MISSING.to_owned(), group_thousands)
}

const TIME_UNITS: [(f64, &str); 4] = [(86_400.0, "d"), (3600.0, "h"), (60.0, "min"), (1.0, "s")];

/// A time in seconds with its two largest units among `d`, `h`, `min` and `s`: `3 d 5 h`, `4 h 12 min`, `12 min 5 s`,
/// `42 s`. A second unit of 0 is left out (`1 h`).
#[must_use]
pub fn time_text(seconds: f64) -> String {
    let mut left = seconds.floor().max(0.0);
    let mut parts: Vec<String> = Vec::new();
    for (size, unit) in TIME_UNITS {
        let count = (left / size).floor();
        left -= count * size;
        if !parts.is_empty() || count > 0.0 {
            parts.push(if count > 0.0 { format!("{} {unit}", group_thousands(count)) } else { String::new() });
        }
    }
    let shown: Vec<&str> = parts.iter().take(2).map(String::as_str).filter(|part| !part.is_empty()).collect();
    if shown.is_empty() { "0 s".to_owned() } else { shown.join(" ") }
}

/// A time in seconds, or `—` when it is missing.
#[must_use]
pub fn time_or_missing(seconds: Option<f64>) -> String {
    seconds.map_or_else(|| text::MISSING.to_owned(), time_text)
}

/// A percentage rounded to a whole number.
#[must_use]
pub fn whole_percent(value: f64) -> f64 {
    datardo_shared::js::math_round(value)
}

fn two_digits(value: i64) -> String {
    format!("{value:02}")
}

/// The time of the day of an instant, as the toolbars write the time of the last read: `14:02:11`.
#[must_use]
pub fn clock_text(milliseconds: f64, zone: &LocalZone) -> String {
    zone.fields(milliseconds).map_or_else(
        || "NaN:NaN:NaN".to_owned(),
        |date| format!("{}:{}:{}", two_digits(date.hours), two_digits(date.minutes), two_digits(date.seconds)),
    )
}

/// The day of an instant, as the slow log writes it before the time of another day: `11-16`.
#[must_use]
pub fn day_text(milliseconds: f64, zone: &LocalZone) -> String {
    zone.fields(milliseconds).map_or_else(
        || "NaN-NaN".to_owned(),
        |date| format!("{}-{}", two_digits(date.month + 1), two_digits(date.date)),
    )
}

/// Whether two instants are on the same day, where Datardo runs.
#[must_use]
pub fn is_same_day(one: f64, other: f64, zone: &LocalZone) -> bool {
    match (zone.fields(one), zone.fields(other)) {
        (Some(first), Some(second)) => {
            first.year == second.year && first.month == second.month && first.date == second.date
        }
        _ => false,
    }
}

/// Whether a text holds another, without case: how the filters of the page look.
#[must_use]
pub fn holds_without_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_from_its_text_as_the_pattern_of_the_typescript_reads_it() {
        assert_eq!(number_of_text(Some("-1")), Some(-1.0));
        assert_eq!(number_of_text(Some(" 1.08 ")), Some(1.08));
        assert_eq!(number_of_text(Some("2E+3")), Some(2000.0));
        assert_eq!(number_of_text(Some("1.")), None);
        assert_eq!(number_of_text(Some("abc")), None);
        assert_eq!(number_of_text(Some("")), None);
        assert_eq!(number_of_text(None), None);
    }

    #[test]
    fn times_have_their_two_largest_units() {
        assert_eq!(time_text(3.0 * 86_400.0 + 5.0 * 3600.0 + 7.0), "3 d 5 h");
        assert_eq!(time_text(3600.0 + 5.0), "1 h");
        assert_eq!(time_text(725.0), "12 min 5 s");
        assert_eq!(time_text(0.0), "0 s");
    }

    #[test]
    fn hexadecimal_goes_both_ways() {
        assert_eq!(hex_of(&[0, 15, 255]), "000fff");
        assert_eq!(bytes_of_hex("000fFf"), vec![0, 15, 255]);
    }
}
