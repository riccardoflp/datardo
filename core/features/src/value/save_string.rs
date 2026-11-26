//! Ported from `src/features/value/save-string.ts`
//! Feature: value.save-string — replaces the value of a string with what the editor holds, keeping the key's expiry
//! with `SET … KEEPTTL`. When the value in the database is no longer the one loaded, the confirmation asks to
//! overwrite it; when the key is gone, to create it again, without an expiry.

use super::check::{
    Confirm, GuardCodes, Guarded, WriteInput, current_replies, guard, nothing_to_write, read_current,
    read_only_refusal, typed_answer, write_plan,
};
use super::text::hash_text;
use super::typed_bytes::Typed;
use super::types::{
    ValueType, Word, bytes_of, is_same_bytes, key_of, name_text, reply_bytes, server_is_at_least, text_word, write_step,
};
use datardo_shared::feature::{Answers, Context, Decided, Outcome, refuse};
use datardo_shared::json::Json;

/// `KEEPTTL` is in `SET` since Redis 6.0.
const KEEP_TTL_VERSION: [f64; 2] = [6.0, 0.0];

/// Feature: value.save-string — `answers.value` is what the editor holds (`{ text, format }`), `answers.loaded` the
/// bytes it was loaded with. Then `TYPE` and `GET` are read, and the plan is `SET <key> <value> KEEPTTL`.
///
/// # Errors
/// When the feature is not started on a key, or what was typed is not `{ text, format }`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(read_only) = read_only_refusal(context, "value.save-string/read-only")? {
        return Ok(read_only);
    }
    let loaded = bytes_of(answers.get("loaded"));
    let typed = match typed_answer(answers.get("value"), loaded.as_deref())? {
        Typed::Problem(problem) => return Ok(refuse("value.save-string/invalid", problem)),
        Typed::Bytes { bytes, .. } => bytes,
    };
    if loaded.as_deref().is_some_and(|loaded| is_same_bytes(&typed, loaded)) {
        return Ok(nothing_to_write(&hash_text::save_title(&name_text(&key_of(context)?.key))));
    }
    let codes = GuardCodes {
        read_only: "value.save-string/read-only",
        gone: None,
        type_changed: "value.save-string/type-changed",
    };
    let (at, name, exists) = match guard(context, answers, ValueType::String, codes)? {
        Guarded::Stop(outcome) => return Ok(outcome),
        Guarded::Ready { at, name, exists } => (at, name, exists),
    };
    if !exists {
        let step = write_step(&at, &[text_word("SET"), Word::Bytes(at.key.clone()), Word::Bytes(typed)]);
        return Ok(write_plan(WriteInput {
            name: hash_text::save_title(&name),
            steps: vec![step],
            done: hash_text::saved(&name),
            confirm: Some(Confirm {
                question: hash_text::create_again(&name),
                detail: hash_text::CREATE_AGAIN_DETAIL.to_owned(),
                button: hash_text::CREATE_AGAIN_BUTTON.to_owned(),
            }),
            at,
        }));
    }
    if !server_is_at_least(context, &at, &KEEP_TTL_VERSION) {
        return Ok(refuse("value.save-string/unsupported", hash_text::NO_KEEP_TTL));
    }
    let Some(current) = current_replies(answers) else {
        return Ok(read_current(&[vec![text_word("GET"), Word::Bytes(at.key.clone())]]));
    };
    if answers.get("overwrite") == Some(&Json::Bool(false)) {
        return Ok(refuse("value.save-string/changed", hash_text::NOT_SAVED));
    }
    let now = reply_bytes(current.first());
    let changed = loaded.as_deref().is_some_and(|loaded| now.as_deref().is_none_or(|now| !is_same_bytes(now, loaded)));
    let step =
        write_step(&at, &[text_word("SET"), Word::Bytes(at.key.clone()), Word::Bytes(typed), text_word("KEEPTTL")]);
    Ok(write_plan(WriteInput {
        name: hash_text::save_title(&name),
        steps: vec![step],
        done: hash_text::saved(&name),
        confirm: changed.then(|| Confirm {
            question: hash_text::overwrite_string(&name),
            detail: String::new(),
            button: hash_text::OVERWRITE.to_owned(),
        }),
        at,
    }))
}

#[cfg(test)]
mod tests {
    mod value_save_string {
        use super::super::*;
        use crate::undo::types::key_name_of;
        use crate::value::testing::{
            KeyContext, answers, hex, key_context_with, need_of, needed_commands, plan_of, raw_text, read_answers,
            refusal_of, step_texts, typed, utf8, with,
        };
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn on(key: &str) -> Context {
            key_context_with("value.save-string", &KeyContext { key: Some(utf8(key)), ..KeyContext::default() })
        }

        fn given() -> Answers {
            answers(json!({ "loaded": hex("hello"), "value": typed("hello world", "text") }))
        }

        fn read(type_: &str, current: Option<Vec<Json>>) -> Answers {
            with(read_answers(type_, current), Json::Object(given()))
        }

        #[test]
        fn sends_type_get_then_set_orders_42_hello_world_keepttl() {
            let context = on("orders:42");
            assert_eq!(need_of(&plan(&context, &given()).unwrap())["key"], json!("check"));
            let reading = plan(&context, &read("string", None)).unwrap();
            assert_eq!(needed_commands(&reading, &context), vec!["GET orders:42"]);
            let outcome = plan(&context, &read("string", Some(vec![raw_text("hello")]))).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"SET orders:42 "hello world" KEEPTTL"#]);
            assert_eq!(to_json(&plan_of(&outcome).danger), json!({ "kind": "none" }));
            assert_eq!(
                to_json(&plan_of(&outcome).undo),
                json!({ "keeps": { "kind": "keys", "database": 0, "keys": [key_name_of(&utf8("orders:42"))] } })
            );
        }

        #[test]
        fn saves_41_edited_to_42_with_set_counter_42_keepttl() {
            let given = with(
                read_answers("string", Some(vec![raw_text("41")])),
                json!({ "loaded": hex("41"), "value": typed("42", "text") }),
            );
            assert_eq!(step_texts(&plan(&on("counter"), &given).unwrap()), vec!["SET counter 42 KEEPTTL"]);
        }

        #[test]
        fn asks_overwrite_when_the_value_changed_and_closing_it_writes_nothing() {
            let context = on("orders:42");
            let changed = read("string", Some(vec![raw_text("hullo")]));
            let outcome = plan(&context, &changed).unwrap();
            assert_eq!(plan_of(&outcome).title, "Edit orders:42");
            assert_eq!(
                to_json(&plan_of(&outcome).danger),
                json!({ "kind": "confirm",
                        "text": "orders:42 was changed in the database after it was loaded. Overwrite it?",
                        "button": "Overwrite" })
            );
            assert_eq!(
                refusal_of(&plan(&context, &with(changed, json!({ "overwrite": false }))).unwrap()),
                json!({ "code": "value.save-string/changed", "message": "Not saved: the value changed in the database." })
            );
        }

        #[test]
        fn creates_the_key_again_without_keepttl_when_it_expired_meanwhile() {
            let outcome = plan(&on("orders:42"), &read("none", None)).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"SET orders:42 "hello world""#]);
            assert_eq!(
                to_json(&plan_of(&outcome).danger),
                json!({ "kind": "confirm",
                        "text": "The key orders:42 no longer exists. Create it again?\nIt is created without an expiry.",
                        "button": "Create again" })
            );
        }

        #[test]
        fn refuses_text_that_is_not_json_saved_from_json_and_sends_nothing() {
            let given = answers(json!({ "loaded": hex(r#"{"a":1}"#), "value": typed(r#"{"a":"#, "json") }));
            let refusal = refusal_of(&plan(&on("orders:42"), &given).unwrap());
            assert_eq!(refusal["code"], json!("value.save-string/invalid"));
            assert!(refusal["message"].as_str().unwrap().starts_with("Not valid JSON: "));
        }

        #[test]
        fn refuses_on_a_read_only_connection_and_below_redis_6_0() {
            let read_only = key_context_with(
                "value.save-string",
                &KeyContext { key: Some(utf8("orders:42")), read_only: true, ..KeyContext::default() },
            );
            assert_eq!(refusal_of(&plan(&read_only, &given()).unwrap())["code"], json!("value.save-string/read-only"));
            let old = key_context_with(
                "value.save-string",
                &KeyContext {
                    key: Some(utf8("orders:42")),
                    version: Some("5.0.14".to_owned()),
                    ..KeyContext::default()
                },
            );
            assert_eq!(
                refusal_of(&plan(&old, &read("string", None)).unwrap()),
                json!({ "code": "value.save-string/unsupported",
                        "message": "This server does not support SET with KEEPTTL: saving would remove the expiry." })
            );
        }

        #[test]
        fn writes_nothing_for_a_value_saved_as_it_was() {
            let given = answers(json!({ "loaded": hex("hello"), "value": typed("hello", "text") }));
            assert!(plan_of(&plan(&on("orders:42"), &given).unwrap()).steps.is_empty());
        }

        #[test]
        fn reads_what_the_window_sends_under_args_the_value_typed_and_the_bytes_loaded() {
            let Some(datardo_shared::feature::RunnableFeature::Operation(feature)) =
                crate::value::features().into_iter().find(|feature| feature.id() == "value.save-string")
            else {
                panic!("value.save-string is not an operation");
            };
            let args = json!({ "loaded": hex("hello"), "value": { "text": "hello world", "format": "text" } });
            let given = with(read_answers("string", Some(vec![raw_text("hello")])), json!({ "args": args }));
            let outcome = (feature.plan)(&on("orders:42"), &given).unwrap();
            assert_eq!(step_texts(&outcome), vec![r#"SET orders:42 "hello world" KEEPTTL"#]);
        }

        #[test]
        fn keeps_the_key_for_its_undo_as_the_undo_history_keeps_keys_of_redis() {
            let at = crate::value::types::KeyAt {
                connection: crate::value::types::key_of(&on("x")).unwrap().connection,
                database: 3,
                key: utf8("a"),
            };
            assert_eq!(
                to_json(&crate::value::types::key_kept(&at)),
                json!({ "keeps": { "kind": "keys", "database": 3, "keys": [key_name_of(&utf8("a"))] } })
            );
        }

        #[test]
        fn lets_the_answers_of_the_runner_win_over_the_arguments_of_the_intent() {
            let given = answers(json!({ "args": { "value": "typed", "check": "x" }, "value": "answered" }));
            assert_eq!(crate::value::types::with_args(&given).get("value"), Some(&json!("answered")));
            let given = answers(json!({ "args": { "value": "typed", "check": "x" } }));
            assert!(!crate::value::types::with_args(&given).contains_key("check"));
        }
    }
}
