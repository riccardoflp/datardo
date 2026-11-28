//! Ported from `src/features/pubsub/channels.ts`
//! Feature: pubsub.channels
//!
//! Lists the channels that have at least one subscriber right now, with how many, so that the user sees what there is
//! to follow. Three commands, on the connection's ordinary client and not on the page's own, one per call of a read
//! that goes on in the core (D84): `PUBSUB CHANNELS` (with the list's filter as a pattern), then `PUBSUB NUMSUB` with
//! the first 200 channels by name, and `PUBSUB NUMPAT`. Each call sends what it read as it comes; a command the server
//! refuses is read as its message (`refused`), so that it leaves the others. The arguments say which call: `{ command:
//! 'channels', filter }`, `{ command: 'numsub', channels }` (their names in hexadecimal) or `{ command: 'numpat' }`;
//! `sent` numbers the window's requests, and each call says it again, so that a reply that arrives after a newer
//! request was sent is dropped.

use super::text;
use super::types::{Subscription, SubscriptionKind, bytes_of, bytes_of_hex, hex_of, name_text, page_connection_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, RedisRequest, redis_command_bytes};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, FailedRequests, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep, Reply,
};
use datardo_shared::json::{Bytes, Json, to_json};
use datardo_shared::state::JsNumber;
use datardo_shared::text_units::js_trim;
use serde::Serialize;

/// The list shows this many channels, and `PUBSUB NUMSUB` counts them (Datardo's choice).
pub const CHANNELS_SHOWN: usize = 200;

/// The list is read again this long after the last key typed in its filter, in milliseconds (Datardo's choice).
pub const FILTER_WAIT_MS: f64 = 300.0;

/// The list is read again this often while the tab is active and the window visible, in milliseconds (Datardo's
/// choice).
pub const REFRESH_EVERY_MS: f64 = 5000.0;

/// Each command may take this long, in milliseconds (R9.2).
pub const CHANNELS_TIME_LIMIT_MS: u64 = 5000;

/// Feature: pubsub.channels, as the runner starts it: its three commands, one call each.
pub const CHANNELS: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "pubsub.channels", request: start, parse: parse_json, after: None },
    next,
};

/// What the read is asked: one of its three commands.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "command", rename_all = "lowercase")]
pub enum ChannelsArgs {
    /// `PUBSUB CHANNELS`, with the list's filter.
    Channels {
        /// The filter as typed.
        filter: String,
        /// The number of the request.
        #[serde(skip_serializing_if = "Option::is_none")]
        sent: Option<JsNumber>,
    },
    /// `PUBSUB NUMSUB`, with the channels in hexadecimal.
    Numsub {
        /// The names of the channels, in hexadecimal.
        channels: Vec<String>,
        /// The number of the request.
        #[serde(skip_serializing_if = "Option::is_none")]
        sent: Option<JsNumber>,
    },
    /// `PUBSUB NUMPAT`.
    Numpat {
        /// The number of the request.
        #[serde(skip_serializing_if = "Option::is_none")]
        sent: Option<JsNumber>,
    },
}

impl ChannelsArgs {
    /// The number of the request, 0 when it has none.
    fn sent(&self) -> f64 {
        match self {
            Self::Channels { sent, .. } | Self::Numsub { sent, .. } | Self::Numpat { sent } => {
                sent.map_or(0.0, |each| each.0)
            }
        }
    }
}

/// The names `PUBSUB CHANNELS` gave, sorted, the first 200 of them, with the number of request.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ChannelNames {
    /// The number of the request.
    pub sent: JsNumber,
    /// The first 200 names, sorted by name as bytes.
    pub names: Vec<Bytes>,
    /// How many names the server gave.
    pub total: usize,
}

/// The counts `PUBSUB NUMSUB` gave, with the number of the request.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ChannelCounts {
    /// The number of the request.
    pub sent: JsNumber,
    /// Each channel with its subscribers.
    pub counts: Vec<(Bytes, JsNumber)>,
}

/// The patterns `PUBSUB NUMPAT` counted, with the number of the request.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PatternCount {
    /// The number of the request.
    pub sent: JsNumber,
    /// The patterns subscribed on the server.
    pub patterns: JsNumber,
}

/// What the read gives back, with the number of its request.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "command", rename_all = "lowercase")]
pub enum ChannelsRead {
    /// The reply of `PUBSUB CHANNELS`.
    Channels(ChannelNames),
    /// The reply of `PUBSUB NUMSUB`.
    Numsub(ChannelCounts),
    /// The reply of `PUBSUB NUMPAT`.
    Numpat(PatternCount),
}

impl ChannelsRead {
    /// The number of its request.
    #[must_use]
    pub fn sent(&self) -> f64 {
        match self {
            Self::Channels(read) => read.sent.0,
            Self::Numsub(read) => read.sent.0,
            Self::Numpat(read) => read.sent.0,
        }
    }
}

/// The pattern `PUBSUB CHANNELS` is sent: the filter as typed when it holds `*`, `?` or `[`, else `*filter*`.
#[must_use]
pub fn channels_pattern(filter: &str) -> Option<String> {
    let typed = js_trim(filter);
    if typed.is_empty() {
        return None;
    }
    Some(if typed.contains(['*', '?', '[']) { typed.to_owned() } else { format!("*{}*", typed.replace('\\', "\\\\")) })
}

fn args_of(args: &Json) -> ChannelsArgs {
    let field = |name: &str| args.as_object().and_then(|fields| fields.get(name));
    let sent = field("sent").and_then(Json::as_f64).map(JsNumber);
    let command = field("command").and_then(Json::as_str);
    if command == Some("numsub")
        && let Some(channels) = field("channels").and_then(Json::as_array)
    {
        let channels = channels.iter().filter_map(Json::as_str).map(str::to_owned).collect();
        return ChannelsArgs::Numsub { channels, sent };
    }
    if command == Some("numpat") {
        return ChannelsArgs::Numpat { sent };
    }
    ChannelsArgs::Channels { filter: field("filter").and_then(Json::as_str).unwrap_or("").to_owned(), sent }
}

fn words(args: &ChannelsArgs) -> Vec<Bytes> {
    let mut words = vec![bytes_of("PUBSUB")];
    match args {
        ChannelsArgs::Channels { filter, .. } => {
            words.push(bytes_of("CHANNELS"));
            words.extend(channels_pattern(filter).map(|pattern| bytes_of(&pattern)));
        }
        ChannelsArgs::Numsub { channels, .. } => {
            words.push(bytes_of("NUMSUB"));
            words.extend(channels.iter().map(|each| bytes_of_hex(each).unwrap_or_else(|| bytes_of(each))));
        }
        ChannelsArgs::Numpat { .. } => words.push(bytes_of("NUMPAT")),
    }
    words
}

/// Feature: pubsub.channels — one of the three commands, on the connection's ordinary client.
#[must_use]
pub fn request(context: &Context, args: &Json) -> ReadRequest {
    let requests = page_connection_of(context)
        .map(|connection| {
            vec![ConnectionRequest {
                connection,
                request: EngineRequest::Redis(RedisRequest {
                    time_limit_ms: Some(CHANNELS_TIME_LIMIT_MS),
                    ..redis_command_bytes(0, words(&args_of(args)))
                }),
            }]
        })
        .unwrap_or_default();
    ReadRequest::Engine { requests, failed_requests: Some(FailedRequests::AreReplies) }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// The pairs of a reply of `PUBSUB NUMSUB`: a flat array on RESP2, a map on RESP3.
fn pairs_of(reply: Option<&RedisReply>) -> Vec<(Bytes, JsNumber)> {
    match reply {
        Some(RedisReply::Map { entries, .. }) => entries
            .iter()
            .filter_map(|(name, each)| match (name, each) {
                (RedisReply::Bytes(name), RedisReply::Number(each)) => Some((name.clone(), JsNumber(*each))),
                _ => None,
            })
            .collect(),
        Some(RedisReply::Array(items)) => items
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| match pair {
                [RedisReply::Bytes(name), RedisReply::Number(each)] => Some((name.clone(), JsNumber(*each))),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Feature: pubsub.channels — the reply of one command: the channels sorted by name as bytes, their counts, or the
/// patterns.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<ChannelsRead> {
    let asked = args_of(args);
    let reply = match replies.first() {
        Some(Reply::Redis(reply)) => Some(reply),
        _ => None,
    };
    let sent = JsNumber(asked.sent());
    Ok(match asked {
        ChannelsArgs::Channels { .. } => {
            let mut names: Vec<Bytes> = match reply {
                Some(RedisReply::Array(items)) => items
                    .iter()
                    .filter_map(|each| match each {
                        RedisReply::Bytes(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            names.sort();
            let total = names.len();
            names.truncate(CHANNELS_SHOWN);
            ChannelsRead::Channels(ChannelNames { sent, names, total })
        }
        ChannelsArgs::Numsub { .. } => ChannelsRead::Numsub(ChannelCounts { sent, counts: pairs_of(reply) }),
        ChannelsArgs::Numpat { .. } => ChannelsRead::Numpat(PatternCount {
            sent,
            patterns: JsNumber(match reply {
                Some(RedisReply::Number(patterns)) => *patterns,
                _ => 0.0,
            }),
        }),
    })
}

/// The command a call sent, as its reply names it.
fn command_of(args: &ChannelsArgs) -> &'static str {
    match args {
        ChannelsArgs::Channels { .. } => "channels",
        ChannelsArgs::Numsub { .. } => "numsub",
        ChannelsArgs::Numpat { .. } => "numpat",
    }
}

/// What a call gives: the reply of its command, or `{ command, sent, refused }` with the server's message when the
/// server refused it.
fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    if let Some(Reply::Failed { message, .. }) = replies.first() {
        let asked = args_of(args);
        return Ok(serde_json::json!({
            "command": command_of(&asked),
            "sent": JsNumber(asked.sent()),
            "refused": message,
        }));
    }
    parse(replies, args).map(|read| to_json(&read))
}

/// What follows a call: `PUBSUB NUMSUB` with the channels `PUBSUB CHANNELS` listed (or `PUBSUB NUMPAT` when it listed
/// none), then `PUBSUB NUMPAT`, then the end. A refused `PUBSUB CHANNELS` ends the read: the list says why.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let asked = args_of(args);
    let sent = JsNumber(asked.sent());
    let refused = result.get("refused").is_some();
    let next = match asked {
        ChannelsArgs::Channels { .. } if refused => ReadNext::End,
        ChannelsArgs::Channels { .. } => {
            let names: Vec<Bytes> =
                result.get("names").and_then(|names| serde_json::from_value(names.clone()).ok()).unwrap_or_default();
            ReadNext::Continue(to_json(&if names.is_empty() {
                ChannelsArgs::Numpat { sent: Some(sent) }
            } else {
                count_args(&names, sent.0)
            }))
        }
        ChannelsArgs::Numsub { .. } => ReadNext::Continue(to_json(&ChannelsArgs::Numpat { sent: Some(sent) })),
        ChannelsArgs::Numpat { .. } => ReadNext::End,
    };
    ReadStep { delta: result.clone(), next }
}

/// The arguments that count the channels listed: their names in hexadecimal.
#[must_use]
pub fn count_args(names: &[Bytes], sent: f64) -> ChannelsArgs {
    ChannelsArgs::Numsub {
        channels: names.iter().map(|each| hex_of(each.as_slice())).collect(),
        sent: Some(JsNumber(sent)),
    }
}

/// Whether a reply is still wanted: no newer request of the same command was sent since (rule 5).
#[must_use]
pub fn is_newest(read: &ChannelsRead, last_sent: f64) -> bool {
    read.sent() >= last_sent
}

/// Whether the list is read again now: the tab is active, the window visible, and the last read 5 seconds old.
#[must_use]
pub fn is_read_due(tab_active: bool, window_visible: bool, last_read_at: f64, now: f64) -> bool {
    tab_active && window_visible && now - last_read_at >= REFRESH_EVERY_MS
}

/// What the list shows when a command cannot run: a user that may not run it, or a server that does not allow it.
#[must_use]
pub fn channels_problem(message: &str) -> String {
    if message.starts_with("NOPERM") {
        return text::channels::not_allowed(message);
    }
    if message.starts_with("ERR unknown command") || message.starts_with("ERR unknown subcommand") {
        text::channels::unknown(message)
    } else {
        message.to_owned()
    }
}

/// One active channel of the list.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveChannel {
    /// Its name.
    pub name: Bytes,
    /// Its name as text.
    pub text: String,
    /// The clients subscribed to it by name; absent while unknown or when `PUBSUB NUMSUB` was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribers: Option<JsNumber>,
    /// *(this page too)*, when this page is subscribed to it by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub this_page: Option<String>,
}

/// What the list **Active channels** shows.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct ActiveChannels {
    /// The channels.
    pub channels: Vec<ActiveChannel>,
    /// *200 of 12,400 channels*, when there are more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// *3 patterns subscribed on the server*, unless `PUBSUB NUMPAT` was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patterns: Option<String>,
    /// *No active channels…*, or what the list shows in place of the channels when `PUBSUB CHANNELS` was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// What was read, as the page keeps it: each part absent until read, or the message of the server that refused it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ChannelsState {
    /// What `PUBSUB CHANNELS` gave.
    pub names: Option<ChannelNames>,
    /// What `PUBSUB NUMSUB` gave.
    pub counts: Option<ChannelCounts>,
    /// What `PUBSUB NUMPAT` gave.
    pub patterns: Option<PatternCount>,
    /// The server's message when `PUBSUB CHANNELS` was refused.
    pub refused: Option<String>,
}

fn count_of(state: &ChannelsState, name: &Bytes) -> Option<JsNumber> {
    state.counts.as_ref()?.counts.iter().find(|(each, _)| each == name).map(|(_, count)| *count)
}

/// The list from what was read and the page's subscriptions (rules 1 to 4).
#[must_use]
pub fn active_channels(state: &ChannelsState, subscriptions: &[Subscription]) -> ActiveChannels {
    if let Some(refused) = &state.refused {
        return ActiveChannels { empty: Some(channels_problem(refused)), ..ActiveChannels::default() };
    }
    let patterns = state.patterns.as_ref().map(|read| text::channels::patterns(read.patterns.0));
    let Some(read) = state.names.as_ref().filter(|read| read.total > 0) else {
        let empty = state.names.as_ref().map(|_| text::channels::NONE.to_owned());
        return ActiveChannels { channels: vec![], more: None, patterns, empty };
    };
    let channels = read
        .names
        .iter()
        .map(|name| {
            let ours = subscriptions.iter().any(|each| each.kind == SubscriptionKind::Channel && &each.name == name);
            ActiveChannel {
                name: name.clone(),
                text: name_text(name.as_slice()),
                subscribers: count_of(state, name),
                this_page: ours.then(|| text::channels::THIS_PAGE.to_owned()),
            }
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let more =
        (read.total > read.names.len()).then(|| text::channels::more(read.names.len() as f64, read.total as f64));
    ActiveChannels { channels, more, patterns, empty: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pubsub::testing::{NOW, bytes, cache_local, pubsub_context, pubsub_state, recorded_reply};
    use crate::runner::step_text::command_line;
    use serde_json::json;

    fn sent(args: &Json) -> String {
        match request(&pubsub_context("pubsub.channels", pubsub_state(vec![]), &cache_local()), args) {
            ReadRequest::Engine { requests, .. } => match requests.first().map(|each| &each.request) {
                Some(EngineRequest::Redis(redis)) => command_line(&redis.command),
                _ => String::new(),
            },
            ReadRequest::App { .. } => String::new(),
        }
    }

    fn redis(reply: RedisReply) -> Vec<Reply> {
        vec![Reply::Redis(reply)]
    }

    fn names_of(reply: RedisReply) -> ChannelNames {
        match parse(&redis(reply), &json!({ "command": "channels", "filter": "" })).unwrap() {
            ChannelsRead::Channels(read) => read,
            other => panic!("{other:?}"),
        }
    }

    fn listed(names: RedisReply, counts: Option<RedisReply>, patterns: Option<RedisReply>) -> ChannelsState {
        ChannelsState {
            names: Some(names_of(names)),
            counts: counts.map(|counts| {
                match parse(&redis(counts), &json!({ "command": "numsub", "channels": [] })).unwrap() {
                    ChannelsRead::Numsub(read) => read,
                    other => panic!("{other:?}"),
                }
            }),
            patterns: patterns.map(|patterns| {
                match parse(&redis(patterns), &json!({ "command": "numpat" })).unwrap() {
                    ChannelsRead::Numpat(read) => read,
                    other => panic!("{other:?}"),
                }
            }),
            refused: None,
        }
    }

    fn names_reply(names: Vec<Bytes>) -> RedisReply {
        RedisReply::Array(names.into_iter().map(RedisReply::Bytes).collect())
    }

    mod pubsub_channels {
        use super::*;

        /// One call of the read: what it sends, and the arguments of the next call, or `None` at the end.
        fn call(replies: &[Reply], args: &Json) -> (Json, Option<Json>) {
            let context = pubsub_context("pubsub.channels", pubsub_state(vec![]), &cache_local());
            let result = (CHANNELS.read.parse)(replies, args).unwrap();
            let step = (CHANNELS.next)(&context, &result, args);
            match step.next {
                ReadNext::Continue(next) => (step.delta, Some(next)),
                ReadNext::Pause(_) | ReadNext::End => (step.delta, None),
            }
        }

        fn refusal(message: &str) -> Vec<Reply> {
            vec![Reply::Failed { message: message.to_owned(), code: Some(json!("NOPERM")) }]
        }

        #[test]
        fn goes_on_in_the_core_from_pubsub_channels_to_pubsub_numsub_with_the_channels_then_to_pubsub_numpat() {
            let first = json!({ "command": "channels", "filter": "", "sent": 4 });
            let (listed, numsub) = call(&redis(names_reply(vec![bytes("orders"), bytes("invoices")])), &first);
            assert_eq!(listed["command"], "channels");
            assert_eq!(listed["total"], 2);
            let numsub = numsub.unwrap();
            assert_eq!(sent(&numsub), "PUBSUB NUMSUB invoices orders");
            let (counted, numpat) = call(&redis(recorded_reply("numsub")), &numsub);
            assert_eq!((counted["command"].clone(), counted["sent"].clone()), (json!("numsub"), json!(4)));
            let numpat = numpat.unwrap();
            assert_eq!(sent(&numpat), "PUBSUB NUMPAT");
            let (patterns, after) = call(&redis(RedisReply::Number(1.0)), &numpat);
            assert_eq!(patterns, json!({ "command": "numpat", "sent": 4, "patterns": 1 }));
            assert_eq!(after, None);
        }

        #[test]
        fn sends_no_pubsub_numsub_when_pubsub_channels_lists_none() {
            let (_, next) =
                call(&redis(names_reply(vec![])), &json!({ "command": "channels", "filter": "", "sent": 2 }));
            assert_eq!(next.as_ref().map(sent).as_deref(), Some("PUBSUB NUMPAT"));
        }

        #[test]
        fn ends_with_the_message_of_a_refused_pubsub_channels_and_goes_on_after_a_refused_pubsub_numsub() {
            let message = "NOPERM User reader has no permissions to run the 'pubsub|channels' command";
            let (refused, next) = call(&refusal(message), &json!({ "command": "channels", "filter": "", "sent": 1 }));
            assert_eq!(refused, json!({ "command": "channels", "sent": 1, "refused": message }));
            assert_eq!(next, None);
            let (refused, next) = call(&refusal(message), &json!({ "command": "numsub", "channels": [], "sent": 1 }));
            assert_eq!(refused["refused"], message);
            assert_eq!(next.as_ref().map(sent).as_deref(), Some("PUBSUB NUMPAT"));
        }

        #[test]
        fn sends_pubsub_channels_then_pubsub_numsub_with_the_channels_and_pubsub_numpat_on_the_ordinary_client() {
            assert_eq!(sent(&json!({ "command": "channels", "filter": "" })), "PUBSUB CHANNELS");
            assert_eq!(
                sent(&to_json(&count_args(&[bytes("orders"), bytes("invoices")], 1.0))),
                "PUBSUB NUMSUB orders invoices"
            );
            assert_eq!(sent(&json!({ "command": "numpat" })), "PUBSUB NUMPAT");
            let read = request(
                &pubsub_context("pubsub.channels", pubsub_state(vec![]), &cache_local()),
                &json!({ "command": "numpat" }),
            );
            let connection = match read {
                ReadRequest::Engine { requests, .. } => {
                    requests.first().map(|each| each.connection.as_str().to_owned())
                }
                ReadRequest::App { .. } => None,
            };
            assert_eq!(connection.as_deref(), Some("c-cache"));
        }

        #[test]
        fn sends_pubsub_channels_inv_for_the_filter_inv_and_pubsub_channels_inv_for_inv() {
            assert_eq!(sent(&json!({ "command": "channels", "filter": "inv" })), "PUBSUB CHANNELS *inv*");
            assert_eq!(sent(&json!({ "command": "channels", "filter": "inv:*" })), "PUBSUB CHANNELS inv:*");
        }

        #[test]
        fn lists_invoices_with_1_and_orders_with_2_in_that_order_from_the_replies_of_redis_7_4() {
            let shown = active_channels(
                &listed(recorded_reply("channels"), Some(recorded_reply("numsub")), Some(recorded_reply("numpat"))),
                &[],
            );
            assert_eq!(
                shown.channels.iter().map(|each| (each.text.as_str(), each.subscribers)).collect::<Vec<_>>(),
                vec![("datardo-record:invoices", Some(JsNumber(1.0))), ("datardo-record:orders", Some(JsNumber(2.0)))]
            );
            assert_eq!(shown.patterns.as_deref(), Some("1 pattern subscribed on the server"));
        }

        #[test]
        fn says_this_page_too_of_a_channel_this_page_is_subscribed_to_by_name() {
            let subscriptions = [Subscription {
                kind: SubscriptionKind::Channel,
                name: bytes("datardo-record:orders"),
                answered: true,
                received: 0,
            }];
            let shown = active_channels(
                &listed(recorded_reply("channels"), Some(recorded_reply("numsub")), None),
                &subscriptions,
            );
            assert_eq!(
                shown.channels.iter().map(|each| each.this_page.as_deref()).collect::<Vec<_>>(),
                vec![None, Some("(this page too)")]
            );
        }

        #[test]
        fn counts_the_first_200_of_12_400_channels_by_name_and_says_200_of_12_400_channels() {
            let many: Vec<Bytes> = (0..12_400).map(|index| bytes(&format!("c{index:05}"))).collect();
            let reply = names_reply(many.into_iter().rev().collect());
            let (_, numsub) = call(&redis(reply.clone()), &json!({ "command": "channels", "filter": "", "sent": 2 }));
            let counted = numsub.as_ref().and_then(|args| args["channels"].as_array()).map(Vec::len);
            assert_eq!(counted, Some(200));
            let names = names_of(reply);
            assert_eq!((names.names.len(), names.total), (CHANNELS_SHOWN, 12_400));
            let state = ChannelsState { names: Some(names), ..ChannelsState::default() };
            assert_eq!(active_channels(&state, &[]).more.as_deref(), Some("200 of 12,400 channels"));
        }

        #[test]
        fn sorts_the_channels_by_name_as_bytes() {
            let names = names_of(names_reply(vec![bytes("b"), Bytes(vec![0xff]), bytes("a"), bytes("B")]));
            assert_eq!(
                names.names.iter().map(|each| each.0.clone()).collect::<Vec<_>>(),
                vec![vec![0x42], vec![0x61], vec![0x62], vec![0xff]]
            );
        }

        #[test]
        fn reads_nothing_while_another_tab_is_active_or_the_window_hidden_and_every_5_seconds_otherwise() {
            assert!(!is_read_due(false, true, NOW - 30_000.0, NOW));
            assert!(!is_read_due(true, false, NOW - 30_000.0, NOW));
            assert!(!is_read_due(true, true, NOW - 4999.0, NOW));
            assert!(is_read_due(true, true, NOW - 5000.0, NOW));
        }

        #[test]
        fn shows_no_active_channels_on_a_server_with_no_subscriber() {
            assert_eq!(
                active_channels(&listed(RedisReply::Array(vec![]), None, None), &[]).empty.as_deref(),
                Some("No active channels: nobody is subscribed to a channel by name.")
            );
        }

        #[test]
        fn shows_pubsub_channels_needs_a_user_that_may_run_it_to_a_user_whose_acl_denies_pubsub() {
            let refused = match recorded_reply("datardo-record-no-pubsub") {
                RedisReply::Bytes(message) => String::from_utf8_lossy(&message.0).into_owned(),
                RedisReply::Error { message, .. } => message,
                other => panic!("{other:?}"),
            };
            assert!(refused.starts_with("NOPERM"));
            assert_eq!(
                active_channels(&ChannelsState { refused: Some(refused.clone()), ..ChannelsState::default() }, &[]),
                ActiveChannels {
                    empty: Some(format!("PUBSUB CHANNELS needs a user that may run it: {refused}")),
                    ..ActiveChannels::default()
                }
            );
        }

        #[test]
        fn says_that_the_server_does_not_allow_pubsub_channels_on_an_unknown_command_or_subcommand() {
            let state =
                ChannelsState { refused: Some("ERR unknown subcommand 'CHANNELS'".into()), ..ChannelsState::default() };
            assert_eq!(
                active_channels(&state, &[]).empty.as_deref(),
                Some("This server does not allow PUBSUB CHANNELS: ERR unknown subcommand 'CHANNELS'")
            );
        }

        #[test]
        fn lists_the_channels_without_counts_when_only_pubsub_numsub_is_refused_and_leaves_out_the_patterns() {
            let shown = active_channels(&listed(recorded_reply("channels"), None, None), &[]);
            assert!(shown.channels.iter().all(|each| each.subscribers.is_none()));
            assert_eq!(shown.patterns, None);
        }

        #[test]
        fn drops_a_reply_that_arrives_after_a_newer_request_was_sent() {
            let old =
                parse(&redis(RedisReply::Array(vec![])), &json!({ "command": "channels", "filter": "a", "sent": 3 }))
                    .unwrap();
            assert!(!is_newest(&old, 4.0));
            assert!(is_newest(&old, 3.0));
        }
    }
}
