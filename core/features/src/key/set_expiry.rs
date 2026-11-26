//! Ported from `src/features/key/set-expiry.ts`
//! Feature: key.set-expiry
//!
//! Makes a key expire after a time (`EXPIRE orders:42 3600`), or at a date (`PEXPIREAT orders:42 1796083200000`).

use super::format_expiry::{joined_expiry_text, local_date_text, time_left_text};
use super::parse_duration::{Duration, seconds};
use super::text;
use super::types::{
    ReplyOutcome, args_of, keys_undo, name_text, needs, notify_success, place_of, read_only_message, refresh_after,
    refused_reply, write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, Outcome, Plan, Step, ask, refuse, run};
use datardo_shared::js::{js_number_text, js_trim};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField};
use datardo_shared::zone::LocalZone;

/// The date offered by **On** for a persistent key: one hour from now.
pub const ONE_HOUR: f64 = 3_600_000.0;

/// The parts of `^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?(Z)?$`: the six numbers, and the `Z`.
fn date_parts(typed: &str) -> Option<([i64; 6], bool)> {
    let bytes = typed.as_bytes();
    let digits = |from: usize, count: usize| -> Option<i64> {
        let part = bytes.get(from..from + count)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |sum, digit| sum * 10 + i64::from(digit - b'0')))
    };
    let at = |index: usize| bytes.get(index).copied();
    if at(4) != Some(b'-') || at(7) != Some(b'-') || !matches!(at(10), Some(b' ' | b'T')) || at(13) != Some(b':') {
        return None;
    }
    let (second, after) = if at(16) == Some(b':') { (digits(17, 2)?, 19) } else { (0, 16) };
    let utc = match bytes.len().checked_sub(after)? {
        0 => false,
        1 if at(after) == Some(b'Z') => true,
        _ => return None,
    };
    Some(([digits(0, 4)?, digits(5, 2)?, digits(8, 2)?, digits(11, 2)?, digits(14, 2)?, second], utc))
}

/// A date and time typed in the local time zone, `2026-12-01 09:30` or `2026-12-01 09:30:15`, or in UTC with a `Z` at
/// the end; in milliseconds since 1970, or none when it is not one.
#[must_use]
pub fn date_of_text(typed: &str, zone: &LocalZone) -> Option<f64> {
    let ([year, month, day, hour, minute, second], utc) = date_parts(js_trim(typed))?;
    // `Date.UTC` and `new Date(…)` read a year from 0 to 99 as 1900 and more, and carry fields out of their range.
    let used = if utc { LocalZone::UTC } else { *zone };
    let at = used.time(year, month - 1, day, hour, minute, second)?;
    let date = used.fields(at)?;
    (date.date == day && date.month == month - 1).then_some(at)
}

/// The present expiry the form says: *Now: in 2 h 5 min · 2026-11-18 14:05:09*, or *Now: persistent*.
#[must_use]
pub fn present_expiry(expires_at: Option<f64>, now: f64, zone: &LocalZone) -> String {
    match expires_at {
        None => text::set_expiry::NOW_PERSISTENT.to_owned(),
        Some(_) => text::set_expiry::now(&joined_expiry_text(expires_at, now, zone)),
    }
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

fn text_field(key: &str, label: &str, value: String) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(value),
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    })
}

fn expiry_form(name: &[u8], expires_at: Option<f64>, now: f64, zone: &LocalZone) -> Outcome {
    ask(Question {
        title: text::set_expiry::form(&name_text(name)),
        text: Some(present_expiry(expires_at, now, zone)),
        button: text::set_expiry::BUTTON.to_owned(),
        fields: vec![
            Field::PickOne(PickOne {
                key: "when".to_owned(),
                label: text::set_expiry::title(&name_text(name)),
                choices: vec![choice("in", text::set_expiry::IN), choice("on", text::set_expiry::ON)],
                default: Some("in".to_owned()),
            }),
            text_field("duration", text::set_expiry::DURATION, String::new()),
            text_field("date", text::set_expiry::DATE, local_date_text(expires_at.unwrap_or(now + ONE_HOUR), zone)),
        ],
        element: None,
        about: None,
        key: None,
    })
}

/// The command and the time left it gives, or the refusal of what was typed.
#[allow(clippy::result_large_err)]
fn command(name: &[u8], answers: &Answers, now: f64, zone: &LocalZone) -> Result<(Vec<Bytes>, f64), Outcome> {
    let typed = |key: &str| answers.get(key).and_then(Json::as_str).unwrap_or("");
    if answers.get("when").and_then(Json::as_str) == Some("on") {
        let Some(at) = date_of_text(typed("date"), zone) else {
            return Err(refuse("key.set-expiry/invalid", text::set_expiry::BAD_DATE));
        };
        if at <= now {
            return Err(refuse("key.set-expiry/invalid", text::set_expiry::PAST_DATE));
        }
        return Ok((
            vec![Bytes::from("PEXPIREAT"), Bytes::from(name), Bytes::from_text(&js_number_text(at))],
            at - now,
        ));
    }
    match seconds(typed("duration")) {
        Duration::Error { message } => Err(refuse("key.set-expiry/invalid", message)),
        Duration::Seconds { seconds } => Ok((
            vec![Bytes::from("EXPIRE"), Bytes::from(name), Bytes::from_text(&js_number_text(seconds))],
            seconds * 1000.0,
        )),
    }
}

/// Feature: key.set-expiry — the form **Set expiry of orders:42**, then `EXPIRE orders:42 3600` for **In** or
/// `PEXPIREAT orders:42 1796083200000` for **On**; recorded as `Set expiry of orders:42`. `args.expiresAt` is the
/// present date of expiry as `key.inspect` read it, absent for a persistent key.
///
/// # Errors
/// When it was not started on a key of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let Some((place, key)) = place.as_ref().and_then(|place| Some((place, place.key.clone()?))) else {
        return Err(needs("key.set-expiry needs a key of a Redis connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("key.set-expiry/read-only", read_only_message(place)));
    }
    let present = args_of(answers).get("expiresAt").and_then(Json::as_f64);
    if answers.get("when").is_none() {
        return Ok(expiry_form(key.as_slice(), present, context.now, &context.zone));
    }
    let (command_words, left) = match command(key.as_slice(), answers, context.now, &context.zone) {
        Ok(chosen) => chosen,
        Err(refused) => return Ok(refused),
    };
    let name = name_text(key.as_slice());
    Ok(run(Plan {
        title: text::set_expiry::title(&name),
        steps: vec![Step::Engine(write_step(place, command_words, None))],
        danger: NO_DANGER,
        touches: None,
        undo: keys_undo(context, place, &[key], None)?,
        publishes: false,
        after: vec![notify_success(text::set_expiry::done(&name, &time_left_text(left)), vec![]), refresh_after(place)],
    }))
}

/// What the reply means: 0 is a key that expired or was deleted meanwhile (`/gone`).
#[must_use]
#[allow(clippy::float_cmp)]
pub fn after_reply(reply: &RedisReply, name: &[u8]) -> ReplyOutcome {
    if reply.number() == Some(0.0) {
        refused_reply("key.set-expiry/gone", text::gone(&name_text(name)))
    } else {
        ReplyOutcome::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::testing::{
        answers, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_key, on_key_of,
        plan_of, recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use datardo_shared::js::date_utc;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.set-expiry", on_key(name("orders:42")))
    }

    const DURATION_ERROR: &str = "Enter a duration, for example 90, 15m, 2h or 7d.";

    mod key_set_expiry {
        use super::*;

        #[test]
        fn sends_expire_orders_42_3600_for_in_1h_and_says_orders_42_expires_in_1_h() {
            let set = plan(&context(), &answers(json!({ "when": "in", "duration": "1h" }))).unwrap();
            assert_eq!(commands_of(&set), ["EXPIRE orders:42 3600"]);
            assert_match(&plan_of(&set).after[0], &json!({ "text": "orders:42 expires in 1 h." }));
        }

        #[test]
        fn sends_pexpireat_orders_42_1796083200000_for_on_2026_12_01_00_00_00_utc() {
            assert_eq!(date_utc(2026, 11, 1, 0), 1_796_083_200_000.0);
            assert_eq!(date_of_text("2026-12-01 00:00:00Z", &LocalZone::UTC), Some(1_796_083_200_000.0));
            let set = plan(&context(), &answers(json!({ "when": "on", "date": "2026-12-01 00:00Z" }))).unwrap();
            assert_eq!(commands_of(&set), ["PEXPIREAT orders:42 1796083200000"]);
        }

        #[test]
        fn refuses_0_and_1_5h_and_sends_nothing() {
            for duration in ["0", "1.5h"] {
                assert_json(
                    &plan(&context(), &answers(json!({ "when": "in", "duration": duration }))).unwrap(),
                    &json!({ "kind": "refuse", "code": "key.set-expiry/invalid", "message": DURATION_ERROR }),
                );
            }
        }

        #[test]
        fn refuses_a_date_one_minute_ago() {
            let mut later = context();
            later.now = date_utc(2026, 10, 18, 12);
            assert_json(
                &plan(&later, &answers(json!({ "when": "on", "date": "2026-11-18 11:59Z" }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.set-expiry/invalid",
                    "message": "The date is in the past: the key would be deleted at once. Use Delete key instead.",
                }),
            );
        }

        #[test]
        fn says_the_key_no_longer_exists_when_expire_answers_0() {
            assert_eq!(recorded_replies("expire-gone"), [RedisReply::Number(0.0)]);
            assert_json(
                &after_reply(&RedisReply::Number(0.0), b"orders:42"),
                &json!({
                    "kind": "refuse",
                    "code": "key.set-expiry/gone",
                    "message": "The key orders:42 no longer exists: it was deleted or it expired.",
                }),
            );
        }

        #[test]
        fn keeps_the_key_for_the_undo_which_makes_a_key_that_was_persistent_persistent_again() {
            let set = plan_of(&plan(&context(), &answers(json!({ "when": "in", "duration": "1h" }))).unwrap());
            assert_eq!(set.title, "Set expiry of orders:42");
            assert_json(
                &set.undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&[hex_of(b"orders:42")]) } }),
            );
        }

        #[test]
        fn gives_a_key_of_the_type_rejson_rl_an_expiry() {
            let context = key_context("key.set-expiry", on_key(name("doc")));
            let set = plan(&context, &answers(json!({ "when": "in", "duration": "90" }))).unwrap();
            assert_eq!(commands_of(&set), ["EXPIRE doc 90"]);
        }

        #[test]
        fn asks_in_or_on_with_the_present_expiry_starting_on_one_hour_from_now_for_a_persistent_key() {
            assert_match(
                &plan(&context(), &Answers::new()).unwrap(),
                &json!({ "kind": "ask", "question": { "title": "Set expiry of orders:42", "text": "Now: persistent" } }),
            );
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.set-expiry",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(&plan(&context, &Answers::new()).unwrap(), &json!({ "code": "key.set-expiry/read-only" }));
        }
    }

    #[test]
    fn reads_a_local_date_and_leaves_out_a_day_that_does_not_exist() {
        let paris = LocalZone { standard: 3600, daylight: None };
        assert_eq!(date_of_text(" 2026-12-01 09:30 ", &paris), Some(date_utc(2026, 11, 1, 8) + 30.0 * 60_000.0));
        assert_eq!(date_of_text("2026-02-30 09:30", &LocalZone::UTC), None);
        assert_eq!(date_of_text("2026-12-01T09:30:15Z", &LocalZone::UTC), Some(date_utc(2026, 11, 1, 9) + 1_815_000.0));
        assert_eq!(date_of_text("2026-12-01 9:30", &LocalZone::UTC), None);
        assert_eq!(date_of_text("2026-12-01 09:30Zx", &LocalZone::UTC), None);
    }
}
