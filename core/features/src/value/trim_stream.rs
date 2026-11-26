//! Ported from `src/features/value/trim-stream.ts`
//! Feature: value.trim-stream — keeps the newest entries of a stream, by number (`XTRIM … MAXLEN`) or from an ID or a
//! date (`XTRIM … MINID`), and deletes the older ones. The trim is exact: neither is sent with `~`.

use super::add_field::{form, text_field};
use super::check::{
    Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, read_current, read_only_refusal, write_plan,
};
use super::read_stream::stream_bound;
use super::text::{read_text, stream_text};
use super::types::{KeyAt, ValueType, Word, key_of, name_text, reply_number, text_of, text_word, write_step};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::js::{js_number_text, js_trim, string_to_number};
use datardo_shared::question::{Choice, Field, PickOne};

/// How a stream is trimmed: to its newest entries, or from an ID.
#[derive(Clone, PartialEq, Debug)]
pub enum StreamTrim {
    /// The newest `count` entries are kept.
    Newest {
        /// How many.
        count: f64,
    },
    /// The entries from `id` are kept.
    From {
        /// The first ID kept.
        id: String,
    },
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

fn trim_form(key: &str) -> Outcome {
    form(
        stream_text::trim_form(key),
        stream_text::TRIM_BUTTON,
        vec![
            Field::PickOne(PickOne {
                key: "by".to_owned(),
                label: stream_text::trim_form(key),
                choices: vec![choice("newest", stream_text::KEEP_NEWEST), choice("from", stream_text::KEEP_FROM)],
                default: Some("newest".to_owned()),
            }),
            text_field("count", stream_text::KEEP_NEWEST),
            text_field("from", stream_text::KEEP_FROM),
        ],
    )
}

/// The trim the form asks, or the message of what cannot be read.
///
/// # Errors
/// The message of what cannot be read: an ID or a date that is not one, or a count that is not a whole number.
pub fn trim_of(context: &Context, answers: &Answers) -> Result<StreamTrim, String> {
    if answers.get("by").and_then(|by| by.as_str()) == Some("from") {
        return match stream_bound(&text_of(answers.get("from"), ""), &context.zone) {
            Some(id) if !id.is_empty() => Ok(StreamTrim::From { id }),
            _ => Err(read_text::STREAM_BOUND.to_owned()),
        };
    }
    let count = text_of(answers.get("count"), "");
    let count = js_trim(&count);
    if !count.is_empty() && count.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(StreamTrim::Newest { count: string_to_number(count) })
    } else {
        Err(stream_text::BAD_COUNT.to_owned())
    }
}

fn trim_plan(at: KeyAt, name: &str, trim: &StreamTrim, count: f64) -> Outcome {
    match trim {
        StreamTrim::From { id } => {
            let step = write_step(
                &at,
                &[text_word("XTRIM"), Word::Bytes(at.key.clone()), text_word("MINID"), Word::Text(id.clone())],
            );
            write_plan(WriteInput {
                name: stream_text::trim_from_title(name, id),
                steps: vec![step],
                done: stream_text::trimmed_from(name, id),
                confirm: Some(Confirm {
                    question: stream_text::trim_from_question(name, id),
                    detail: stream_text::TRIM_FROM_DETAIL.to_owned(),
                    button: stream_text::TRIM_BUTTON.to_owned(),
                }),
                at,
            })
        }
        StreamTrim::Newest { count: kept } => {
            let deleted = count - kept;
            let step = write_step(
                &at,
                &[
                    text_word("XTRIM"),
                    Word::Bytes(at.key.clone()),
                    text_word("MAXLEN"),
                    Word::Text(js_number_text(*kept)),
                ],
            );
            write_plan(WriteInput {
                name: stream_text::trim_newest_title(name, *kept),
                steps: vec![step],
                done: stream_text::trimmed(deleted, name),
                confirm: Some(Confirm {
                    question: stream_text::trim_newest_question(name, *kept),
                    detail: stream_text::trim_newest_detail(deleted, count),
                    button: stream_text::TRIM_BUTTON.to_owned(),
                }),
                at,
            })
        }
    }
}

/// Feature: value.trim-stream — `answers.by` (`newest` or `from`) with `answers.count` or `answers.from`, asked by the
/// form **Trim events**. Then `TYPE`, `XLEN`, the confirmation, and `XTRIM <key> MAXLEN <n>` or `XTRIM <key> MINID <id>`.
///
/// # Errors
/// When the feature is not started on a key.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.trim-stream/read-only")? {
        return Ok(read_only);
    }
    if !answers.contains_key("by") {
        return Ok(trim_form(&name_text(&key_of(context)?.key)));
    }
    let trim = match trim_of(context, answers) {
        Err(problem) => return Ok(refuse("value.trim-stream/invalid", problem)),
        Ok(trim) => trim,
    };
    let codes = GuardCodes {
        read_only: "value.trim-stream/read-only",
        gone: Some("value.trim-stream/gone"),
        type_changed: "value.trim-stream/type-changed",
    };
    let (at, name) = match guard(context, answers, ValueType::Stream, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, .. } => (at, name),
    };
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("XLEN"), Word::Bytes(at.key.clone())]]));
    };
    let count = reply_number(current.first()).unwrap_or(0.0);
    if let StreamTrim::Newest { count: kept } = trim
        && kept >= count
    {
        return Ok(refuse("value.trim-stream/nothing", stream_text::nothing_to_trim(&name, count)));
    }
    Ok(trim_plan(at, &name, &trim, count))
}

/// What the notification says once the server answered: how many entries it deleted.
#[must_use]
pub fn trimmed_text(reply: Option<&RedisReply>, key: &str) -> String {
    stream_text::trimmed(reply_number(reply).unwrap_or(0.0), key)
}

#[cfg(test)]
mod tests {
    mod value_trim_stream {
        use super::super::*;
        use crate::value::testing::{
            KeyContext, answers, detail_of, key_context_with, needed_commands, plan_of, question_of, read_answers,
            refusal_of, step_texts, utf8, with,
        };
        use datardo_shared::feature::Danger;
        use datardo_shared::json::Json;
        use serde_json::json;

        fn on() -> Context {
            key_context_with("value.trim-stream", &KeyContext { key: Some(utf8("events")), ..KeyContext::default() })
        }

        fn given(more: Json, current: Option<Vec<Json>>) -> Answers {
            with(read_answers("stream", current), more)
        }

        #[test]
        fn asks_trim_events_to_its_newest_1_000_entries_on_a_stream_of_5_200() {
            let context = on();
            let newest = json!({ "by": "newest", "count": "1000" });
            assert_eq!(
                needed_commands(&plan(&context, &given(newest.clone(), None)).unwrap(), &context),
                vec!["XLEN events"]
            );
            let outcome = plan(&context, &given(newest, Some(vec![json!(5200)]))).unwrap();
            let plan = plan_of(&outcome);
            assert_eq!(question_of(plan).as_deref(), Some("Trim events to its newest 1,000 entries?"));
            assert_eq!(detail_of(plan).as_deref(), Some("4,200 of 5,200 entries are deleted."));
            let Danger::Confirm { button, .. } = &plan.danger else { panic!("a confirmation") };
            assert_eq!(button, "Trim");
            assert_eq!(step_texts(&outcome), vec!["XTRIM events MAXLEN 1000"]);
        }

        #[test]
        fn keeps_the_entries_from_1700000000000_0_with_xtrim_events_minid_1700000000000_0() {
            let from = json!({ "by": "from", "from": "1700000000000-0" });
            assert_eq!(
                step_texts(&plan(&on(), &given(from, Some(vec![json!(5200)]))).unwrap()),
                vec!["XTRIM events MINID 1700000000000-0"]
            );
        }

        #[test]
        fn refuses_keeping_the_newest_6000_of_5_200() {
            let newest = json!({ "by": "newest", "count": "6000" });
            assert_eq!(
                refusal_of(&plan(&on(), &given(newest, Some(vec![json!(5200)]))).unwrap()),
                json!({ "code": "value.trim-stream/nothing", "message": "events has 5,200 entries: there is nothing to trim." })
            );
        }

        #[test]
        fn keeps_the_newest_0_with_xtrim_events_maxlen_0() {
            let newest = json!({ "by": "newest", "count": "0" });
            assert_eq!(
                step_texts(&plan(&on(), &given(newest, Some(vec![json!(5200)]))).unwrap()),
                vec!["XTRIM events MAXLEN 0"]
            );
        }

        #[test]
        fn refuses_a_count_that_is_not_a_whole_number() {
            assert_eq!(
                refusal_of(&plan(&on(), &answers(json!({ "by": "newest", "count": "-3" }))).unwrap()),
                json!({ "code": "value.trim-stream/invalid", "message": "Enter a whole number of entries, 0 or more." })
            );
        }
    }
}
