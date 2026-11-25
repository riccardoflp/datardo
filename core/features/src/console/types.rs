//! Ported from `src/features/console/types.ts`
//! What the cards of the console area share: a reply with every RESP type kept apart, the session of the console's
//! own connection, the flags and the documentation of a command, and the console's state as the plans and the views
//! read it.

use datardo_shared::feature::{Answers, Context};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, JsonObject, serialize_js_number};
use datardo_shared::state::AppState;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

pub use datardo_shared::state::consoles::{
    CommandArguments, ConsoleSession, ConsoleState, ConsolesState, OutputEntry, Protocol, Transaction,
};

/// A reply of the server with every RESP type kept apart (`console.reply`).
pub type Reply = datardo_shared::typed_reply::TypedReply;

/// What the server says a command does (`console.command-flags`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CommandFlags {
    /// The server told its flags.
    Told {
        /// The flags, in lower case.
        flags: Vec<String>,
    },
    /// The server does not know the command.
    Unknown,
    /// The server refused `COMMAND`.
    NotTold,
}

/// The types of an argument in `COMMAND DOCS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ArgumentType {
    String,
    Integer,
    Double,
    Key,
    Pattern,
    UnixTime,
    PureToken,
    Oneof,
    Block,
}

/// One argument of a command, as `COMMAND DOCS` describes it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgumentDoc {
    /// Its name.
    pub name: String,
    /// Its type.
    #[serde(rename = "type")]
    pub kind: ArgumentType,
    /// What the syntax shows for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_text: Option<String>,
    /// The word that comes before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// `optional`, `multiple`, `multiple_token`.
    pub flags: Vec<String>,
    /// The version it came in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// For `oneof` and `block`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<ArgumentDoc>>,
}

/// Since when a command is deprecated, and what replaces it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deprecated {
    /// The version.
    pub since: String,
    /// What replaces it.
    pub replaced_by: String,
}

/// One command, or one subcommand named `<command>|<subcommand>`, as `COMMAND DOCS` describes it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDoc {
    /// In lower case, as the server names it: `set`, `config|set`.
    pub name: String,
    /// What it does.
    pub summary: String,
    /// The version it came in.
    pub since: String,
    /// Its group.
    pub group: String,
    /// Its arguments.
    pub arguments: Vec<ArgumentDoc>,
    /// Its subcommands.
    pub subcommands: Vec<CommandDoc>,
    /// Whether it is deprecated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<Deprecated>,
    /// The flags of `COMMAND INFO`, in the built-in list only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<Vec<String>>,
}

/// The connection a console is on, as `console.classify` reads it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleConnection {
    /// Its name.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// `redis_version` of the server; empty when it is not known.
    pub version: String,
}

/// The keys of every database, from `INFO keyspace`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ServerKeys {
    /// The keys.
    #[serde(serialize_with = "serialize_js_number")]
    pub keys: f64,
    /// The databases that hold keys.
    #[serde(serialize_with = "serialize_js_number")]
    pub databases: f64,
}

/// The numbers of keys `console.run` read before a confirmation that says how many keys are touched.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct KeyCounts {
    /// `DBSIZE` of the console's database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<f64>,
    /// The keys of every database, from `INFO keyspace`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerKeys>,
}

/// The console of a connection in the app's state, when one is open (the part of the state named `consoles`).
#[must_use]
pub fn console_of<'a>(state: &'a AppState, connection: &ConnectionId) -> Option<&'a ConsoleState> {
    state.consoles.get(connection.as_str())
}

/// What the id of the console's client adds to the id of its connection.
const CONSOLE_SUFFIX: &str = "#console";

/// The client of the console's own connection, as the engines know it: one apart from the ordinary client of the
/// connection, so that `SELECT`, `MULTI` and a command that waits change nothing for the other pages.
#[must_use]
pub fn console_client(connection: &ConnectionId) -> ConnectionId {
    ConnectionId::from(format!("{connection}{CONSOLE_SUFFIX}"))
}

/// The connection whose console a client of the engines is, or none when it is an ordinary client.
#[must_use]
pub fn console_owner(client: &ConnectionId) -> Option<ConnectionId> {
    client.as_str().strip_suffix(CONSOLE_SUFFIX).map(ConnectionId::from)
}

/// The connection a feature of the console was started on.
#[must_use]
pub fn console_connection(context: &Context) -> Option<ConnectionId> {
    context.target.connection().cloned()
}

/// The arguments an Operation was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonObject {
    answers.get("args").and_then(Json::as_object).cloned().unwrap_or_default()
}

/// A field of a Json object, when the value is one.
#[must_use]
pub fn json_field<'a>(value: &'a Json, name: &str) -> Option<&'a Json> {
    value.as_object().and_then(|object| object.get(name))
}

/// Bytes as text, as JavaScript's `TextDecoder` reads them: what is not UTF-8 becomes U+FFFD, and a byte order mark
/// at the start is left out.
#[must_use]
pub fn decoded(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{FEFF}').map_or_else(|| text.to_string(), str::to_owned)
}

/// An argument as text, for comparing names and option words; bytes that are not text become U+FFFD.
#[must_use]
pub fn argument_text(argument: Option<&Bytes>) -> String {
    argument.map_or_else(String::new, |bytes| decoded(bytes.as_slice()))
}

/// The words of a command in upper case, for the rules that compare names and option words without case.
#[must_use]
pub fn upper_words(command: &[Bytes]) -> Vec<String> {
    command.iter().map(|argument| argument_text(Some(argument)).to_uppercase()).collect()
}

/// The commands whose second word is a subcommand (the containers of Redis 7.2).
pub const CONTAINERS: &[&str] = &[
    "ACL", "CLIENT", "CLUSTER", "COMMAND", "CONFIG", "FUNCTION", "LATENCY", "MEMORY", "MODULE", "OBJECT", "PUBSUB",
    "SCRIPT", "SLOWLOG", "XGROUP", "XINFO",
];

/// A text as JavaScript's `Number.parseInt(text, 10)` reads it, `None` for `NaN`: the digits at its start, after white
/// space and a sign.
#[must_use]
pub fn js_parse_int(text: &str) -> Option<f64> {
    let text = text.trim_start_matches(datardo_shared::text_units::is_js_space);
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let value = digits.parse::<f64>().ok()?;
    Some(if negative { -value } else { value })
}

/// A text as JavaScript's `Number(text)` reads it: white space at its ends left out, the empty text 0, `0x`, `0o` and
/// `0b` numbers, `Infinity`, and decimal numbers; `NaN` for anything else.
#[must_use]
pub fn js_number_of(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            if digits.is_empty() || !digits.chars().all(|each| each.is_digit(radix)) {
                return f64::NAN;
            }
            return digits
                .chars()
                .filter_map(|each| each.to_digit(radix))
                .fold(0.0, |sum, digit| sum * f64::from(radix) + f64::from(digit));
        }
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (unsigned.get(..at).unwrap_or(""), unsigned.get(at + 1..)),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.chars().all(|each| each.is_ascii_digit());
    let mantissa_ok = digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !exponent.is_empty() && digits(exponent)
    });
    if !mantissa_ok || !exponent_ok {
        return f64::NAN;
    }
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// The version numbers of a version: `7.2.4` gives `[7, 2, 4]`.
#[must_use]
pub fn version_numbers(version: &str) -> Vec<f64> {
    version.split('.').map(|part| js_parse_int(part).filter(|number| *number != 0.0).unwrap_or(0.0)).collect()
}

/// Whether `version` is at least `least`, number by number; an unknown (empty) version is taken as the newest.
#[must_use]
pub fn is_at_least(version: &str, least: &str) -> bool {
    if version.is_empty() {
        return true;
    }
    let have = version_numbers(version);
    let want = version_numbers(least);
    for (index, wanted) in want.iter().enumerate() {
        let difference = have.get(index).copied().unwrap_or(0.0) - wanted;
        if difference != 0.0 {
            return difference > 0.0;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    mod console_connect {
        use super::*;

        #[test]
        fn names_the_console_client_apart_from_the_ordinary_client_and_finds_its_connection_back() {
            let cache = ConnectionId::from("c-cache");
            assert_eq!(console_client(&cache), ConnectionId::from("c-cache#console"));
            assert_eq!(console_owner(&console_client(&cache)), Some(cache.clone()));
            assert_eq!(console_owner(&cache), None);
        }
    }

    #[test]
    fn reads_versions_and_numbers_as_javascript_does() {
        assert!(is_at_least("7.2.4", "7.0.0"));
        assert!(!is_at_least("6.2.14", "7.0.0"));
        assert!(is_at_least("", "7.0.0"));
        assert_eq!(version_numbers("7.x.4"), vec![7.0, 0.0, 4.0]);
        assert_eq!(js_number_of(" 12 "), 12.0);
        assert_eq!(js_number_of(""), 0.0);
        assert_eq!(js_number_of("0x10"), 16.0);
        assert_eq!(js_number_of("1e2"), 100.0);
        assert!(js_number_of("inf").is_nan());
        assert!(js_number_of("1.2.3").is_nan());
        assert_eq!(js_number_of("-Infinity"), f64::NEG_INFINITY);
    }
}
