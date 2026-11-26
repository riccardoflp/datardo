//! Ported from `src/features/key/rename.ts`
//! Feature: key.rename
//!
//! Gives a key another name, keeping its value and its expiry, without ever replacing another key unless the user
//! says so: `RENAMENX`, and `RENAME` only after **Replace**, because `RENAME` deletes whatever has the new name.

use super::text;
use super::types::{
    KeyName, KeysPlace, ReplyOutcome, error_of, is_same_name, key_args, keys_undo, name_of_text, name_text, needs,
    notify_success, one_key_request, parse_exists, place_of, read_only_message, refresh_after, refused_reply,
    text_of_name, undo_note, words, write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, NO_DANGER, Outcome, Plan, ReadFeature, ReadStart, Reply, Step, ask, need_read,
    refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};

/// The identifier of the read that says whether the new name is taken.
pub const EXISTS_READ_ID: &str = "key.rename:read";

/// The dialog **Rename orders:42**, starting with the present name.
fn name_question(name: &[u8]) -> Outcome {
    let present = text_of_name(name).unwrap_or_default();
    ask(Question {
        title: text::rename::dialog(&name_text(name)),
        text: None,
        button: text::rename::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text::rename::FIELD.to_owned(),
            default: Some(present.clone()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![
                TextRule::NotEmpty { message: text::rename::DIFFERENT.to_owned() },
                TextRule::NotOneOf { values: vec![present], message: text::rename::DIFFERENT.to_owned() },
            ]),
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn replace_danger(from: &[u8], to: &[u8], undo_line: &str) -> Danger {
    Danger::Confirm {
        text: [
            text::rename::replace(&name_text(to)),
            format!("{} {undo_line}", text::rename::replace_detail(&name_text(to), &name_text(from))),
        ]
        .join("\n"),
        button: text::rename::REPLACE_BUTTON.to_owned(),
    }
}

/// What a rename does: from a name to another, replacing the key of that name or not.
struct Renaming {
    from: KeyName,
    to: KeyName,
    replaces: bool,
}

fn rename_plan(context: &Context, place: &KeysPlace, renaming: Renaming) -> Decided<Outcome> {
    let Renaming { from, to, replaces } = renaming;
    let names = [from.clone(), to.clone()];
    let mut command = words(&[if replaces { "RENAME" } else { "RENAMENX" }]);
    command.extend(names.iter().cloned());
    let danger = if replaces {
        replace_danger(from.as_slice(), to.as_slice(), &undo_note(context, place, names.len())?.line)
    } else {
        NO_DANGER
    };
    Ok(run(Plan {
        title: text::rename::title(&name_text(from.as_slice()), &name_text(to.as_slice())),
        steps: vec![Step::Engine(write_step(place, command, None))],
        danger,
        touches: None,
        undo: keys_undo(context, place, &names, None)?,
        publishes: false,
        after: vec![
            notify_success(text::rename::done(&name_text(from.as_slice()), &name_text(to.as_slice())), vec![]),
            refresh_after(place),
        ],
    }))
}

/// Feature: key.rename — asks the new name, reads `EXISTS <new name>`, then `RENAMENX orders:42 orders:43`; when the
/// name is taken, `RENAME orders:42 orders:43` after the confirmation **Replace**.
///
/// # Errors
/// When it was not started on a key of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let Some((place, key)) = place.as_ref().and_then(|place| Some((place, place.key.clone()?))) else {
        return Err(needs("key.rename needs a key of a Redis connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("key.rename/read-only", read_only_message(place)));
    }
    let Some(typed) = answers.get("name").and_then(Json::as_str) else {
        return Ok(name_question(key.as_slice()));
    };
    let to = name_of_text(typed);
    if typed.is_empty() || is_same_name(to.as_slice(), key.as_slice()) {
        return Ok(refuse("key.rename/invalid", text::rename::DIFFERENT));
    }
    let Some(exists) = answers.get("exists").and_then(Json::as_bool) else {
        return Ok(need_read("exists", EXISTS_READ_ID, key_args(place, to.as_slice(), None)));
    };
    rename_plan(context, place, Renaming { from: key, to, replaces: exists })
}

/// Whether a server's message says `no such key`, in any case (`/no such key/iu`).
fn says_no_such_key(message: &str) -> bool {
    regress::Regex::with_flags("no such key", "iu").is_ok_and(|said| said.find(message).is_some())
}

/// What the reply of the step means: `RENAMENX` that answers 0 refuses with `/exists`, and nothing has changed;
/// `ERR no such key` is the key that is gone (`/gone`).
#[must_use]
#[allow(clippy::float_cmp)]
pub fn after_reply(reply: &RedisReply, from: &[u8], to: &[u8]) -> ReplyOutcome {
    if error_of(Some(reply)).is_some_and(says_no_such_key) {
        return refused_reply("key.rename/gone", text::gone(&name_text(from)));
    }
    if reply.number() == Some(0.0) {
        refused_reply("key.rename/exists", text::rename::created_meanwhile(&name_text(to)))
    } else {
        ReplyOutcome::Done
    }
}

fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(one_key_request("EXISTS", args)))
}

fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Bool(parse_exists(replies)))
}

/// `key.rename:read`: `EXISTS <new name>`.
pub const READ: ReadFeature = ReadFeature { id: EXISTS_READ_ID, request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::testing::{
        answers, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_key, on_key_of,
        plan_of, recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.rename", on_key(name("orders:42")))
    }

    mod key_rename {
        use super::*;

        #[test]
        fn asks_the_new_name_reads_exists_orders_43_sends_renamenx_orders_42_orders_43_and_says_it_renamed() {
            assert_match(
                &plan(&context(), &Answers::new()).unwrap(),
                &json!({
                    "kind": "ask",
                    "question": { "title": "Rename orders:42", "fields": [{ "key": "name", "default": "orders:42" }] },
                }),
            );
            assert_json(
                &plan(&context(), &answers(json!({ "name": "orders:43" }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "exists",
                        "read": "key.rename:read",
                        "args": { "connection": "c-cache", "database": 0, "key": hex_of(b"orders:43") },
                    },
                }),
            );
            let renamed = plan(&context(), &answers(json!({ "name": "orders:43", "exists": false }))).unwrap();
            assert_eq!(commands_of(&renamed), ["RENAMENX orders:42 orders:43"]);
            assert_json(&plan_of(&renamed).danger, &json!({ "kind": "none" }));
            assert_match(
                &plan_of(&renamed).after[0],
                &json!({ "kind": "notify", "text": "Renamed orders:42 to orders:43." }),
            );
        }

        #[test]
        fn keeps_the_expiry_renamenx_moves_the_key_with_its_time_left_and_sets_none() {
            let steps =
                commands_of(&plan(&context(), &answers(json!({ "name": "orders:43", "exists": false }))).unwrap());
            assert!(!steps.iter().any(|step| step.contains("EXPIRE") || step.contains("PERSIST")));
        }

        #[test]
        fn asks_before_replacing_orders_43_and_sends_rename_orders_42_orders_43_on_replace() {
            let replacing =
                plan_of(&plan(&context(), &answers(json!({ "name": "orders:43", "exists": true }))).unwrap());
            assert_json(
                &replacing.danger,
                &json!({
                    "kind": "confirm",
                    "text": ([
                        "A key named orders:43 already exists. Replace it?",
                        "Its value and its expiry are lost: orders:43 becomes what orders:42 is now. It can be undone from the Undo history.",
                    ].join("\n")),
                    "button": "Replace",
                }),
            );
            assert_eq!(replacing.steps.iter().map(Step::text).collect::<Vec<_>>(), ["RENAME orders:42 orders:43"]);
        }

        #[test]
        fn says_not_renamed_when_renamenx_answers_0_and_gone_on_err_no_such_key() {
            let taken = recorded_replies("renamenx-taken").into_iter().next().unwrap_or(RedisReply::Null);
            assert_json(
                &after_reply(&taken, b"orders:42", b"orders:43"),
                &json!({
                    "kind": "refuse",
                    "code": "key.rename/exists",
                    "message": "Not renamed: a key named orders:43 was created meanwhile.",
                }),
            );
            let no_such_key = recorded_replies("rename-gone").into_iter().next().unwrap_or(RedisReply::Null);
            assert_json(
                &after_reply(&no_such_key, b"orders:42", b"orders:43"),
                &json!({
                    "kind": "refuse",
                    "code": "key.rename/gone",
                    "message": "The key orders:42 no longer exists: it was deleted or it expired.",
                }),
            );
        }

        #[test]
        fn keeps_both_keys_in_the_undo_history_recorded_as_rename_orders_42_to_orders_43() {
            let renamed = plan_of(&plan(&context(), &answers(json!({ "name": "orders:43", "exists": true }))).unwrap());
            assert_eq!(renamed.title, "Rename orders:42 to orders:43");
            assert_json(
                &renamed.undo,
                &json!({
                    "keeps": {
                        "kind": "keys",
                        "database": 0,
                        "keys": undo_names(&[hex_of(b"orders:42"), hex_of(b"orders:43")]),
                    },
                }),
            );
        }

        #[test]
        fn renames_a_key_of_the_type_rejson_rl_as_any_other() {
            let context = key_context("key.rename", on_key(name("doc")));
            let renamed = plan(&context, &answers(json!({ "name": "doc2", "exists": false }))).unwrap();
            assert_eq!(commands_of(&renamed), ["RENAMENX doc doc2"]);
        }

        #[test]
        fn refuses_an_empty_name_or_the_same_name_and_on_a_read_only_connection() {
            assert_match(
                &plan(&context(), &answers(json!({ "name": "orders:42" }))).unwrap(),
                &json!({ "code": "key.rename/invalid", "message": "Enter a different name." }),
            );
            assert_match(
                &plan(&context(), &answers(json!({ "name": "" }))).unwrap(),
                &json!({ "code": "key.rename/invalid" }),
            );
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.rename",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({ "kind": "refuse", "code": "key.rename/read-only" }),
            );
        }
    }
}
