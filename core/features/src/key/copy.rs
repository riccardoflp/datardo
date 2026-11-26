//! Ported from `src/features/key/copy.ts`
//! Feature: key.copy
//!
//! Makes a copy of a key, with its value and its expiry, under another name or in another database of the same
//! server: `COPY orders:42 orders:42-old`, `COPY orders:42 orders:42 DB 1`, with `REPLACE` after **Replace**. `COPY` is
//! in Redis since 6.2; a server without it is refused, and nothing is put together from other commands in its place.

use super::switch_database::database_list;
use super::text;
use super::types::{
    KeyName, KeysPlace, ReplyOutcome, args_of, database_name, error_of, is_same_name, key_args, keys_undo,
    name_of_text, name_text, needs, notify_success, one_key_request, parse_exists, place_of, read_only_message,
    redis_version_of, refresh_after, refused_reply, text_of_name, undo_note, words, write_step,
};
use crate::connection::server_info::is_version_at_least;
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, NO_DANGER, OperationFeature, Outcome, Plan, ReadFeature, ReadStart, Reply, Step,
    ask, need_read, refuse, run,
};
use datardo_shared::js::{is_integer, json_to_number};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField};

/// The identifier of the read that says whether the destination exists, in the destination's database.
pub const EXISTS_READ_ID: &str = "key.copy:read";

/// Where the copy goes: its name and its database.
#[derive(Clone, PartialEq, Debug)]
pub struct CopyDestination {
    /// The name of the copy.
    pub name: KeyName,
    /// The number of its database.
    pub database: u32,
}

/// The form **Copy orders:42**: the name of the copy, starting with the present one, and its database.
fn copy_form(place: &KeysPlace, name: &[u8], answers: &Answers) -> Outcome {
    let list = database_list(args_of(answers), place.database);
    ask(Question {
        title: text::copy::form(&name_text(name)),
        text: None,
        button: text::copy::BUTTON.to_owned(),
        fields: vec![
            Field::Text(TextField {
                key: "to".to_owned(),
                label: text::copy::TO.to_owned(),
                default: Some(text_of_name(name).unwrap_or_default()),
                placeholder: None,
                secret: None,
                selection: None,
                rules: None,
            }),
            Field::PickOne(PickOne {
                key: "database".to_owned(),
                label: text::copy::DATABASE.to_owned(),
                choices: list
                    .into_iter()
                    .map(|each| Choice {
                        value: each.database.to_string(),
                        label: each.label,
                        description: None,
                        color: None,
                        element: None,
                    })
                    .collect(),
                default: Some(place.database.to_string()),
            }),
        ],
        element: None,
        about: None,
        key: None,
    })
}

/// Whether the server has `COPY`: Redis 6.2 or later.
#[must_use]
pub fn has_copy(context: &Context, place: &KeysPlace) -> bool {
    redis_version_of(context, place.connection_id()).is_none_or(|version| is_version_at_least(&version, &[6.0, 2.0]))
}

/// `COPY <key> <to> [DB <n>] [REPLACE]`.
#[must_use]
pub fn copy_words(place: &KeysPlace, name: &[u8], to: &CopyDestination, replaces: bool) -> Vec<Bytes> {
    let mut command = words(&["COPY"]);
    command.push(Bytes(name.to_vec()));
    command.push(to.name.clone());
    if to.database != place.database {
        command.extend(words(&["DB", &to.database.to_string()]));
    }
    if replaces {
        command.extend(words(&["REPLACE"]));
    }
    command
}

fn replace_danger(to: &CopyDestination, undo_line: &str) -> Danger {
    Danger::Confirm {
        text: [
            text::copy::replace(&name_text(to.name.as_slice()), &database_name(to.database)),
            format!("{} {undo_line}", text::copy::REPLACE_DETAIL),
        ]
        .join("\n"),
        button: text::copy::REPLACE_BUTTON.to_owned(),
    }
}

fn copy_plan(
    context: &Context,
    place: &KeysPlace,
    name: &[u8],
    to: &CopyDestination,
    replaces: bool,
) -> Decided<Outcome> {
    let same_database = to.database == place.database;
    let from = name_text(name);
    let target = name_text(to.name.as_slice());
    let danger = if replaces { replace_danger(to, &undo_note(context, place, 1)?.line) } else { NO_DANGER };
    let done = if same_database {
        text::copy::done(&from, &target)
    } else {
        text::copy::done_in(&from, &target, &database_name(to.database))
    };
    Ok(run(Plan {
        title: text::copy::title(&from, &if same_database { target.clone() } else { database_name(to.database) }),
        steps: vec![Step::Engine(write_step(place, copy_words(place, name, to, replaces), None))],
        danger,
        touches: None,
        undo: keys_undo(context, place, std::slice::from_ref(&to.name), Some(to.database))?,
        publishes: false,
        after: vec![notify_success(done, vec![]), refresh_after(place)],
    }))
}

/// The destination answered, when the name of the copy is: the database answered when it is a database's number,
/// else the database of the place.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn destination_of(place: &KeysPlace, answers: &Answers) -> Option<CopyDestination> {
    let typed = answers.get("to").and_then(Json::as_str)?;
    let database = match answers.get("database").filter(|database| !database.is_null()) {
        None => Some(place.database),
        Some(answered) => {
            let database = json_to_number(Some(answered));
            // A number that is not a database's (negative, or beyond `u32`) is the place's database, as one that is
            // not whole is.
            (is_integer(database) && (0.0..=f64::from(u32::MAX)).contains(&database)).then_some(database as u32)
        }
    };
    Some(CopyDestination { name: name_of_text(typed), database: database.unwrap_or(place.database) })
}

/// Feature: key.copy — the form **Copy orders:42**, `EXISTS <name>` on the destination's database, then `COPY`; when
/// the destination exists, with `REPLACE` after the confirmation **Replace**.
///
/// # Errors
/// When it was not started on a key of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let Some((place, key)) = place.as_ref().and_then(|place| Some((place, place.key.clone()?))) else {
        return Err(needs("key.copy needs a key of a Redis connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("key.copy/read-only", read_only_message(place)));
    }
    if !has_copy(context, place) {
        return Ok(refuse("key.copy/unsupported", text::copy::NO_COPY));
    }
    let Some(to) = destination_of(place, answers) else {
        return Ok(copy_form(place, key.as_slice(), answers));
    };
    if to.name.as_slice().is_empty()
        || (to.database == place.database && is_same_name(to.name.as_slice(), key.as_slice()))
    {
        return Ok(refuse("key.copy/invalid", text::copy::DIFFERENT));
    }
    let Some(exists) = answers.get("exists").and_then(Json::as_bool) else {
        return Ok(need_read("exists", EXISTS_READ_ID, key_args(place, to.name.as_slice(), Some(to.database))));
    };
    copy_plan(context, place, key.as_slice(), &to, exists)
}

/// key.copy.
pub const COPY: OperationFeature = OperationFeature { id: "key.copy", plan };

/// Whether a server's message says `unknown command`, in any case (`/unknown command/iu`).
fn says_unknown_command(message: &str) -> bool {
    regress::Regex::with_flags("unknown command", "iu").is_ok_and(|said| said.find(message).is_some())
}

/// What the reply of `COPY` means: 0 refuses with `/not-copied`; `ERR unknown command` is a server without `COPY`
/// (`/unsupported`).
#[must_use]
#[allow(clippy::float_cmp)]
pub fn after_reply(reply: &RedisReply, name: &[u8], to: &[u8]) -> ReplyOutcome {
    if error_of(Some(reply)).is_some_and(says_unknown_command) {
        return refused_reply("key.copy/unsupported", text::copy::NO_COPY.to_owned());
    }
    if reply.number() == Some(0.0) {
        refused_reply("key.copy/not-copied", text::copy::not_copied(&name_text(name), &name_text(to)))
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

/// `key.copy:read`: `EXISTS <name>` on the destination's database.
pub const READ: ReadFeature = ReadFeature { id: EXISTS_READ_ID, request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::testing::{
        answers, cache, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_key, on_key_of,
        plan_of, recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use datardo_shared::engine_request::ErrorTag;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.copy", on_key(name("orders:42")))
    }

    mod key_copy {
        use super::*;

        #[test]
        fn reads_exists_orders_42_old_then_sends_copy_orders_42_orders_42_old() {
            assert_match(
                &plan(&context(), &Answers::new()).unwrap(),
                &json!({
                    "kind": "ask",
                    "question": {
                        "title": "Copy orders:42",
                        "fields": [{ "key": "to", "default": "orders:42" }, { "key": "database", "default": "0" }],
                    },
                }),
            );
            assert_json(
                &plan(&context(), &answers(json!({ "to": "orders:42-old", "database": "0" }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "exists",
                        "read": "key.copy:read",
                        "args": { "connection": cache().saved.id, "database": 0, "key": hex_of(b"orders:42-old") },
                    },
                }),
            );
            let copied =
                plan(&context(), &answers(json!({ "to": "orders:42-old", "database": "0", "exists": false }))).unwrap();
            assert_eq!(commands_of(&copied), ["COPY orders:42 orders:42-old"]);
            assert_match(&plan_of(&copied).after[0], &json!({ "text": "Copied orders:42 to orders:42-old." }));
        }

        #[test]
        fn sends_copy_orders_42_orders_42_db_1_to_db1_after_exists_in_db1() {
            assert_match(
                &plan(&context(), &answers(json!({ "to": "orders:42", "database": "1" }))).unwrap(),
                &json!({ "need": { "args": { "database": 1 } } }),
            );
            let copied =
                plan(&context(), &answers(json!({ "to": "orders:42", "database": "1", "exists": false }))).unwrap();
            assert_eq!(commands_of(&copied), ["COPY orders:42 orders:42 DB 1"]);
            assert_eq!(plan_of(&copied).title, "Copy orders:42 to db1");
            assert_match(&plan_of(&copied).after[0], &json!({ "text": "Copied orders:42 to orders:42 in db1." }));
        }

        #[test]
        fn keeps_the_expiry_copy_copies_the_time_left_and_nothing_sets_another() {
            let steps = commands_of(
                &plan(&context(), &answers(json!({ "to": "orders:42-old", "database": "0", "exists": false })))
                    .unwrap(),
            );
            assert!(!steps.iter().any(|step| step.contains("EXPIRE") || step.contains("PERSIST")));
        }

        #[test]
        fn asks_before_replacing_and_sends_copy_orders_42_orders_42_db_1_replace_on_replace() {
            let replacing = plan_of(
                &plan(&context(), &answers(json!({ "to": "orders:42", "database": "1", "exists": true }))).unwrap(),
            );
            assert_json(
                &replacing.danger,
                &json!({
                    "kind": "confirm",
                    "text": ([
                        "A key named orders:42 already exists in db1. Replace it?",
                        "Its value and its expiry are lost. It can be undone from the Undo history.",
                    ].join("\n")),
                    "button": "Replace",
                }),
            );
            assert_eq!(
                replacing.steps.iter().map(Step::text).collect::<Vec<_>>(),
                ["COPY orders:42 orders:42 DB 1 REPLACE"]
            );
        }

        #[test]
        fn refuses_the_same_name_in_the_same_database() {
            assert_json(
                &plan(&context(), &answers(json!({ "to": "orders:42", "database": "0" }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.copy/invalid",
                    "message": "Enter a different name or choose another database.",
                }),
            );
        }

        #[test]
        fn keeps_the_copy_in_db1_for_the_undo_and_nothing_of_db0() {
            let copied = plan_of(
                &plan(&context(), &answers(json!({ "to": "orders:42", "database": "1", "exists": false }))).unwrap(),
            );
            assert_json(
                &copied.undo,
                &json!({ "keeps": { "kind": "keys", "database": 1, "keys": undo_names(&[hex_of(b"orders:42")]) } }),
            );
        }

        #[test]
        fn says_this_server_has_no_copy_command_on_err_unknown_command_and_on_a_server_older_than_6_2() {
            let unknown = RedisReply::Error {
                kind: ErrorTag::Error,
                message: "ERR unknown command 'COPY', with args beginning with: ".to_owned(),
            };
            assert_json(
                &after_reply(&unknown, b"orders:42", b"orders:42-old"),
                &json!({ "kind": "refuse", "code": "key.copy/unsupported", "message": "This server has no COPY command." }),
            );
            let old = key_context_in("key.copy", on_key(name("orders:42")), connected(&cache(), "6.0.9", vec![]));
            assert_match(&plan(&old, &Answers::new()).unwrap(), &json!({ "code": "key.copy/unsupported" }));
        }

        #[test]
        fn says_not_copied_when_copy_answers_0() {
            let not_copied = recorded_replies("copy-taken").into_iter().next().unwrap_or(RedisReply::Null);
            assert_json(
                &after_reply(&not_copied, b"orders:42", b"orders:42-old"),
                &json!({
                    "kind": "refuse",
                    "code": "key.copy/not-copied",
                    "message": "Not copied: orders:42 no longer exists, or a key named orders:42-old was created meanwhile.",
                }),
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.copy",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(&plan(&context, &Answers::new()).unwrap(), &json!({ "code": "key.copy/read-only" }));
        }
    }
}
