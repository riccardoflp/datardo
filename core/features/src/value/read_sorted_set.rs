//! Ported from `src/features/value/read-sorted-set.ts`
//! Feature: value.read-sorted-set — reads the members of a sorted set with their scores, by rank, a page at a time,
//! lowest or highest first, all of them or those in a range of scores, with `ZCARD` (and `ZCOUNT` for a range) in the
//! same pipeline. A server that refuses `REV` and `BYSCORE` in `ZRANGE` is read with the older commands.

use super::format::Form;
use super::read_hash::form_arg;
use super::text::read_text;
use super::types::{
    COMPACT_ITEMS, PAGE_SIZE, Word, engine_read, fields_of, key_of, redis_replies, reply_bytes, reply_items,
    reply_number, reply_text, text_of, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply, refuse};
use datardo_shared::js::{js_number_text, js_trim, serialize_opt_js_number};
use datardo_shared::json::{Bytes, Json, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// The order of the members shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ScoreOrder {
    Lowest,
    Highest,
}

/// What a read of a sorted set is started with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SortedSetArgs {
    /// The form.
    pub form: Form,
    /// The order.
    pub order: ScoreOrder,
    /// **Min score** as typed; empty for none.
    pub min: String,
    /// **Max score** as typed; empty for none.
    pub max: String,
    /// The page.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
    /// Read with `ZREVRANGE`, `ZRANGEBYSCORE` and `ZREVRANGEBYSCORE`: the server refused `REV` or `BYSCORE`.
    pub older: bool,
}

/// The arguments of a read, from JSON.
#[must_use]
pub fn sorted_set_args(args: &Json) -> SortedSetArgs {
    let fields = fields_of(Some(args));
    SortedSetArgs {
        form: form_arg(args),
        order: if fields.get("order").and_then(Json::as_str) == Some("highest") {
            ScoreOrder::Highest
        } else {
            ScoreOrder::Lowest
        },
        min: text_of(fields.get("min"), ""),
        max: text_of(fields.get("max"), ""),
        page: fields.get("page").and_then(Json::as_f64).unwrap_or(0.0),
        older: fields.get("older") == Some(&Json::Bool(true)),
    }
}

/// `/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/u`
fn is_number(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (unsigned.get(..at).unwrap_or_default(), Some(unsigned.get(at + 1..).unwrap_or_default())),
        None => (unsigned, None),
    };
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        None => !mantissa.is_empty() && digits(mantissa),
        Some((whole, fraction)) => digits(whole) && digits(fraction) && (!whole.is_empty() || !fraction.is_empty()),
    };
    let exponent_ok = exponent.is_none_or(|exponent| {
        let digits_part = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !digits_part.is_empty() && digits(digits_part)
    });
    mantissa_ok && exponent_ok
}

/// Which bound of a range of scores.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(missing_docs)]
pub enum BoundSide {
    Min,
    Max,
}

/// A bound as sent: a number, `-inf`, `+inf`, or `(` before a number to leave it out; empty is the end.
#[must_use]
pub fn score_bound(typed: &str, side: BoundSide) -> Option<String> {
    let text = js_trim(typed).to_lowercase();
    if text.is_empty() {
        return Some(if side == BoundSide::Min { "-inf" } else { "+inf" }.to_owned());
    }
    if text == "-inf" || text == "+inf" {
        return Some(text);
    }
    if text == "inf" {
        return Some("+inf".to_owned());
    }
    let value = text.strip_prefix('(').unwrap_or(&text);
    is_number(value).then(|| js_trim(typed).to_owned())
}

/// Whether the read has a range of scores: a bound was typed.
#[must_use]
pub fn has_range(asked: &SortedSetArgs) -> bool {
    !js_trim(&asked.min).is_empty() || !js_trim(&asked.max).is_empty()
}

#[allow(clippy::cast_precision_loss)]
const PAGE: f64 = PAGE_SIZE as f64;

fn words(key: &[u8], before: &[&str], after: &[String]) -> Vec<Word> {
    let mut words: Vec<Word> = before.iter().take(1).map(|word| text_word(word)).collect();
    words.push(Word::Bytes(key.to_vec()));
    words.extend(before.iter().skip(1).map(|word| text_word(word)));
    words.extend(after.iter().map(|word| Word::Text(word.clone())));
    words
}

#[allow(clippy::cast_precision_loss)]
fn rank_command(key: &[u8], asked: &SortedSetArgs) -> Vec<Word> {
    let start = if asked.form == Form::Compact { 0.0 } else { asked.page * PAGE };
    let stop = js_number_text(start + if asked.form == Form::Compact { COMPACT_ITEMS as f64 } else { PAGE } - 1.0);
    let start = js_number_text(start);
    let tail: Vec<String> = match (asked.order, asked.older) {
        (ScoreOrder::Lowest, _) => vec![start, stop, "WITHSCORES".to_owned()],
        (ScoreOrder::Highest, true) => vec![start, stop, "WITHSCORES".to_owned()],
        (ScoreOrder::Highest, false) => vec![start, stop, "REV".to_owned(), "WITHSCORES".to_owned()],
    };
    let command = if asked.order == ScoreOrder::Highest && asked.older { "ZREVRANGE" } else { "ZRANGE" };
    words(key, &[command], &tail)
}

fn score_command(key: &[u8], asked: &SortedSetArgs, min: &str, max: &str) -> Vec<Word> {
    let limit = ["LIMIT".to_owned(), js_number_text(asked.page * PAGE), js_number_text(PAGE)];
    let with = |parts: &[&str], limit_at: usize| {
        let mut tail: Vec<String> = parts.iter().map(|part| (*part).to_owned()).collect();
        let rest = tail.split_off(limit_at.min(tail.len()));
        tail.extend(limit.iter().cloned());
        tail.extend(rest);
        tail
    };
    let (command, tail) = match (asked.older, asked.order) {
        (true, ScoreOrder::Lowest) => ("ZRANGEBYSCORE", with(&[min, max, "WITHSCORES"], 3)),
        (true, ScoreOrder::Highest) => ("ZREVRANGEBYSCORE", with(&[max, min, "WITHSCORES"], 3)),
        (false, ScoreOrder::Lowest) => ("ZRANGE", with(&[min, max, "BYSCORE", "WITHSCORES"], 3)),
        (false, ScoreOrder::Highest) => ("ZRANGE", with(&[max, min, "BYSCORE", "REV", "WITHSCORES"], 4)),
    };
    words(key, &[command], &tail)
}

/// Feature: value.read-sorted-set — `ZCARD`, the page by rank or by score, and `ZCOUNT` for a range; a bad bound is
/// refused.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    let asked = sorted_set_args(args);
    let card = vec![text_word("ZCARD"), Word::Bytes(at.key.clone())];
    if asked.form == Form::Compact || !has_range(&asked) {
        return Ok(ReadStart::Request(engine_read(&at, &[card, rank_command(&at.key, &asked)])));
    }
    let (Some(min), Some(max)) = (score_bound(&asked.min, BoundSide::Min), score_bound(&asked.max, BoundSide::Max))
    else {
        return Ok(ReadStart::Outcome(refuse("value.read-sorted-set/invalid", read_text::SCORE_BOUND)));
    };
    let count = words(&at.key, &["ZCOUNT"], &[min.clone(), max.clone()]);
    Ok(ReadStart::Request(engine_read(&at, &[card, score_command(&at.key, &asked, &min, &max), count])))
}

/// A member with its score as the server writes it, and its rank in the order shown when there is no range.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScoredMember {
    /// The member.
    pub member: Bytes,
    /// Its score as the server writes it.
    pub score: String,
    /// Its rank in the order shown, when there is no range.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub rank: Option<f64>,
}

/// A page of a sorted set.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortedSetPage {
    /// The count of members.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// With a range of scores: how many members it holds (`ZCOUNT`).
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub in_range: Option<f64>,
    /// The members.
    pub members: Vec<ScoredMember>,
    /// Whether more can be loaded.
    pub more: bool,
}

/// A score as the server writes it: `1.5`, `3`, `inf`, `-inf`.
#[must_use]
pub fn score_text(reply: Option<&RedisReply>) -> String {
    if let Some(RedisReply::Number(number)) = reply {
        if *number == f64::INFINITY {
            return "inf".to_owned();
        }
        return if *number == f64::NEG_INFINITY { "-inf".to_owned() } else { js_number_text(*number) };
    }
    reply_text(reply).unwrap_or_default()
}

/// The pairs of a reply `WITHSCORES`: pairs in RESP3, one flat list in RESP2.
#[must_use]
pub fn scored_pairs(reply: Option<&RedisReply>) -> Vec<(Vec<u8>, String)> {
    let items = reply_items(reply);
    if items.iter().all(|each| matches!(each, RedisReply::Array(_))) {
        return items
            .iter()
            .map(|pair| {
                let pair = reply_items(Some(pair));
                (reply_bytes(pair.first()).unwrap_or_default(), score_text(pair.get(1)))
            })
            .collect();
    }
    items
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[member, score]| (reply_bytes(Some(member)).unwrap_or_default(), score_text(Some(score))))
        .collect()
}

/// The members with their scores, and their ranks without a range.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn sorted_set_page(replies: &[RedisReply], args: &Json) -> SortedSetPage {
    let asked = sorted_set_args(args);
    let count = reply_number(replies.first()).unwrap_or(0.0);
    let ranged = asked.form == Form::Full && has_range(&asked);
    let first = if asked.form == Form::Compact { 0.0 } else { asked.page * PAGE };
    let members: Vec<ScoredMember> = scored_pairs(replies.get(1))
        .into_iter()
        .enumerate()
        .map(|(place, (member, score))| ScoredMember {
            member: Bytes(member),
            score,
            rank: (!ranged).then_some(first + place as f64),
        })
        .collect();
    let in_range = if ranged { reply_number(replies.get(2)) } else { None };
    let total = in_range.unwrap_or(count);
    let more = asked.form == Form::Full && first + (members.len() as f64) < total && !members.is_empty();
    SortedSetPage { count, in_range, members, more }
}

/// Feature: value.read-sorted-set — the members with their scores, and their ranks without a range.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&sorted_set_page(&redis_replies(replies), args)))
}

/// Feature: value.read-sorted-set.
pub const READ_SORTED_SET: ReadFeature = ReadFeature { id: "value.read-sorted-set", request, parse, after: None };

/// The note of a range of scores: *38 members of 1,204*.
#[must_use]
pub fn range_note(page: &SortedSetPage) -> Option<String> {
    page.in_range.map(|in_range| read_text::in_scores(in_range, page.count))
}

#[cfg(test)]
mod tests {
    mod value_read_sorted_set {
        use super::super::*;
        use crate::value::testing::{KeyContext, key_context_with, read_commands, read_refusal, recorded_read, utf8};
        use serde_json::json;

        fn context() -> Context {
            key_context_with("value.read-sorted-set", &KeyContext { key: Some(utf8("board")), ..KeyContext::default() })
        }

        fn commands(args: &Json) -> Vec<String> {
            read_commands(&request(&context(), args).unwrap())
        }

        fn recorded(name: &str) -> SortedSetPage {
            let (args, replies) = recorded_read(name);
            sorted_set_page(&redis_replies(&replies), &args)
        }

        fn text(bytes: &Bytes) -> String {
            String::from_utf8_lossy(&bytes.0).into_owned()
        }

        #[test]
        fn opens_with_zcard_and_zrange_0_199_withscores_the_lowest_score_first() {
            assert_eq!(commands(&json!({})), vec!["ZCARD board", "ZRANGE board 0 199 WITHSCORES"]);
            let members: Vec<(String, String, Option<f64>)> = recorded("zset-lowest")
                .members
                .iter()
                .map(|each| (text(&each.member), each.score.clone(), each.rank))
                .collect();
            assert_eq!(
                members,
                vec![
                    ("dave".to_owned(), "-inf".to_owned(), Some(0.0)),
                    ("bob".to_owned(), "2.5".to_owned(), Some(1.0)),
                    ("alice".to_owned(), "10".to_owned(), Some(2.0)),
                    ("carol".to_owned(), "inf".to_owned(), Some(3.0)),
                ]
            );
        }

        #[test]
        fn reads_highest_first_with_rev() {
            assert_eq!(
                commands(&json!({ "order": "highest" })),
                vec!["ZCARD board", "ZRANGE board 0 199 REV WITHSCORES"]
            );
            assert_eq!(recorded("zset-highest").members[0].score, "inf");
        }

        #[test]
        fn reads_a_range_of_scores_with_byscore_and_zcount_lowest_and_highest_first() {
            assert_eq!(
                commands(&json!({ "min": "10", "max": "(20" })),
                vec!["ZCARD board", "ZRANGE board 10 (20 BYSCORE LIMIT 0 200 WITHSCORES", "ZCOUNT board 10 (20"]
            );
            assert_eq!(
                commands(&json!({ "min": "10", "max": "(20", "order": "highest" }))[1],
                "ZRANGE board (20 10 BYSCORE REV LIMIT 0 200 WITHSCORES"
            );
        }

        #[test]
        fn reads_only_min_score_10_as_10_inf_without_a_rank() {
            assert_eq!(commands(&json!({ "min": "10" }))[1], "ZRANGE board 10 +inf BYSCORE LIMIT 0 200 WITHSCORES");
            let page = recorded("zset-range");
            assert_eq!(page.in_range, Some(3.0));
            assert!(page.members.iter().all(|each| each.rank.is_none()));
            assert_eq!(range_note(&page).as_deref(), Some("3 members of 4"));
        }

        #[test]
        fn refuses_ten_in_min_score() {
            assert_eq!(
                read_refusal(&request(&context(), &json!({ "min": "ten" })).unwrap()),
                json!({ "code": "value.read-sorted-set/invalid",
                        "message": "Enter a number, -inf or +inf; put ( before it to leave it out." })
            );
        }

        #[test]
        fn reads_with_zrevrange_on_a_server_that_refused_rev() {
            let (args, _) = recorded_read("zset-older");
            assert_eq!(commands(&args)[1], "ZREVRANGE board 0 199 WITHSCORES");
            let members: Vec<String> = recorded("zset-older").members.iter().map(|each| text(&each.member)).collect();
            assert_eq!(members, vec!["carol", "alice", "bob", "dave"]);
        }

        #[test]
        fn reads_the_older_commands_of_a_range() {
            let older =
                |order: &str| commands(&json!({ "min": "1", "max": "5", "order": order, "older": true }))[1].clone();
            assert_eq!(older("lowest"), "ZRANGEBYSCORE board 1 5 WITHSCORES LIMIT 0 200");
            assert_eq!(older("highest"), "ZREVRANGEBYSCORE board 5 1 WITHSCORES LIMIT 0 200");
            assert_eq!(score_bound(" INF ", BoundSide::Max).as_deref(), Some("+inf"));
            assert_eq!(score_bound("(.5e3", BoundSide::Min).as_deref(), Some("(.5e3"));
            assert_eq!(score_bound("1.", BoundSide::Min).as_deref(), Some("1."));
            assert_eq!(score_bound(".", BoundSide::Min), None);
            assert_eq!(score_bound("1e", BoundSide::Min), None);
        }
    }
}
