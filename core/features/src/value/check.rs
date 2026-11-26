//! Ported from `src/features/value/check.ts`
//! Feature: value.check — asks the type of the key again before a write and at each refresh, so that nothing is written
//! to a key that is gone or has become something else. Once the type is known to be the one shown, the same Read
//! fetches what the write compares with what the view shows (`GET`, `HGET`, `HEXISTS`, `LINDEX`, `ZSCORE`…): a second
//! call, so that a key of another type never answers a command of the wrong type.

use super::text::check_text;
use super::typed_bytes::{Typed, typed_bytes, typed_text_of};
use super::types::{
    KeyAt, ValueType, Word, bytes_json, bytes_of, connection_of_key, engine_read, fields_of, key_kept, key_of,
    name_text, read_again, redis_replies, reply_of_json, reply_text, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, EngineStep, Failure, Level, NO_DANGER, Outcome, Plan, ReadFeature,
    ReadStart, Reply, Step, Undo, need_read, refuse, run,
};
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::Choice;
use serde_json::json;

/// The commands a check may send: they only read.
pub const READING_COMMANDS: [&str; 15] = [
    "TYPE",
    "XINFO",
    "GET",
    "STRLEN",
    "HGET",
    "HEXISTS",
    "HLEN",
    "HPTTL",
    "LINDEX",
    "LLEN",
    "SISMEMBER",
    "SCARD",
    "ZSCORE",
    "ZCARD",
    "XLEN",
];

/// The words of a command as an argument of the Read: text as it is, bytes as `{ hex }`.
#[must_use]
pub fn command_json(words: &[Word]) -> Json {
    Json::Array(
        words
            .iter()
            .map(|word| match word {
                Word::Text(text) => Json::String(text.clone()),
                Word::Bytes(bytes) => bytes_json(bytes),
            })
            .collect(),
    )
}

fn commands_of(args: &Json) -> Decided<Option<Vec<Vec<Word>>>> {
    let Some(Json::Array(commands)) = fields_of(Some(args)).get("commands") else {
        return Ok(None);
    };
    commands
        .iter()
        .map(|command| {
            let words = command.as_array().map(Vec::as_slice).unwrap_or_default();
            let name = words.first().and_then(Json::as_str).map(str::to_uppercase).unwrap_or_default();
            if !READING_COMMANDS.contains(&name.as_str()) {
                return Err(Failure::new(format!("value.check sends only commands that read, not {name}.")));
            }
            Ok(words
                .iter()
                .map(|word| match word {
                    Json::String(text) => Word::Text(text.clone()),
                    other => Word::Bytes(bytes_of(Some(other)).unwrap_or_default()),
                })
                .collect())
        })
        .collect::<Decided<Vec<_>>>()
        .map(Some)
}

/// Feature: value.check — `TYPE <key>`; with `args.commands`, those commands instead, each of which only reads.
///
/// # Errors
/// When the feature is not started on a key, or a command would write.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    let commands = commands_of(args)?.unwrap_or_else(|| vec![vec![text_word("TYPE"), Word::Bytes(at.key.clone())]]);
    Ok(ReadStart::Request(engine_read(&at, &commands)))
}

/// Feature: value.check — the type of the key, `{ type }`, or the replies of the commands, `{ replies }`.
///
/// # Errors
/// When a command would write.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies = redis_replies(replies);
    if commands_of(args)?.is_some() {
        return Ok(json!({ "replies": to_json(&replies) }));
    }
    Ok(json!({ "type": reply_text(replies.first()).unwrap_or_else(|| "none".to_owned()) }))
}

/// Feature: value.check.
pub const CHECK: ReadFeature = ReadFeature { id: "value.check", request, parse, after: None };

/// The codes of the refusals of one write, written whole where the write calls [`guard`] (R4.2).
#[derive(Clone, Copy, Debug)]
pub struct GuardCodes {
    /// On a read-only connection.
    pub read_only: &'static str,
    /// When the key is of another type.
    pub type_changed: &'static str,
    /// When the key is gone; none for a write that asks what to do with a key that is gone (`value.save-string`).
    pub gone: Option<&'static str>,
}

/// A write that may go on, on its key, with the key's name as the messages write it; or what it returns instead.
#[derive(Clone, PartialEq, Debug)]
pub enum Guarded {
    /// The write may go on.
    Ready {
        /// The key.
        at: KeyAt,
        /// Its name as the messages write it.
        name: String,
        /// Whether the key exists.
        exists: bool,
    },
    /// What it returns instead.
    Stop(Outcome),
}

fn type_of(answer: Option<&Json>) -> Option<String> {
    fields_of(answer).get("type").and_then(Json::as_str).map(str::to_owned)
}

/// The refusal of a write on a read-only connection, before it asks anything; none on a connection that writes.
///
/// # Errors
/// When the feature is not started on a key.
pub fn read_only_refusal(context: &Context, code: &str) -> Decided<Option<Outcome>> {
    let at = key_of(context)?;
    Ok(connection_of_key(context, &at)
        .filter(|connection| connection.saved.read_only)
        .map(|connection| refuse(code, check_text::read_only(&connection.saved.name))))
}

/// What every write of the area does before its first step: refuse on a read-only connection, read `TYPE <key>`, and
/// refuse when the key is gone or is no longer of the type the view shows.
///
/// # Errors
/// When the feature is not started on a key.
pub fn guard(context: &Context, answers: &Answers, shown_type: ValueType, codes: GuardCodes) -> Decided<Guarded> {
    let at = key_of(context)?;
    let name = name_text(&at.key);
    if let Some(connection) = connection_of_key(context, &at)
        && connection.saved.read_only
    {
        return Ok(Guarded::Stop(refuse(codes.read_only, check_text::read_only(&connection.saved.name))));
    }
    let Some(type_) = type_of(answers.get("check")) else {
        return Ok(Guarded::Stop(need_read("check", "value.check", Json::Null)));
    };
    if type_ == "none" {
        return Ok(match codes.gone {
            None => Guarded::Ready { at, name, exists: false },
            Some(gone) => Guarded::Stop(refuse(gone, check_text::gone(&name))),
        });
    }
    if type_ != shown_type.as_str() {
        let message = check_text::type_changed(&name, &type_, shown_type.as_str());
        return Ok(Guarded::Stop(refuse(codes.type_changed, message)));
    }
    Ok(Guarded::Ready { at, name, exists: true })
}

/// The read of what a write compares, once the type is known: its replies come back under `current`.
#[must_use]
pub fn read_current(commands: &[Vec<Word>]) -> Outcome {
    let commands: Vec<Json> = commands.iter().map(|command| command_json(command)).collect();
    need_read("current", "value.check", json!({ "commands": commands }))
}

/// The replies of [`read_current`], once they are there.
#[must_use]
pub fn current_replies(answers: &Answers) -> Option<Vec<RedisReply>> {
    let replies = fields_of(answers.get("current")).get("replies")?.as_array()?;
    Some(replies.iter().map(reply_of_json).collect())
}

/// The confirmation of a write: its question, its detail and its button.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Confirm {
    /// The question.
    pub question: String,
    /// The detail under it; empty when none.
    pub detail: String,
    /// The button.
    pub button: String,
}

/// A write of the area as a plan: its steps, the confirmation when it has one, and what the undo history keeps.
#[derive(Clone, PartialEq, Debug)]
pub struct WriteInput {
    /// The key.
    pub at: KeyAt,
    /// The operation as the undo history names it: `Add field nickname to user:7`.
    pub name: String,
    /// The steps.
    pub steps: Vec<EngineStep>,
    /// What the notification says once the steps have run.
    pub done: String,
    /// The confirmation, when the write asks one.
    pub confirm: Option<Confirm>,
}

/// The plan of a write: recorded in the undo history with the whole key, then the view reads the value again.
#[must_use]
pub fn write_plan(input: WriteInput) -> Outcome {
    let danger = match input.confirm {
        None => NO_DANGER,
        Some(confirm) => Danger::Confirm {
            text: if confirm.detail.is_empty() {
                confirm.question
            } else {
                format!("{}\n{}", confirm.question, confirm.detail)
            },
            button: confirm.button,
        },
    };
    run(Plan {
        title: input.name,
        steps: input.steps.into_iter().map(Step::Engine).collect(),
        danger,
        touches: None,
        undo: key_kept(&input.at),
        publishes: false,
        after: vec![
            After::Notify { level: Level::Success, text: input.done, actions: None, details: None, element: None },
            read_again(&input.at),
        ],
    })
}

/// The plan of a write that changes nothing: what was typed is what is there.
#[must_use]
pub fn nothing_to_write(name: &str) -> Outcome {
    run(Plan {
        title: name.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: check_text::NOTHING_CHANGED.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// The formats a text of a form is typed in, as **Field as**, **Value as**, **Element as** and **Member as** offer
/// them.
#[must_use]
pub fn format_choices() -> Vec<Choice> {
    [("text", "Text"), ("json", "JSON"), ("hex", "Hex")]
        .into_iter()
        .map(|(value, label)| Choice {
            value: value.to_owned(),
            label: label.to_owned(),
            description: None,
            color: None,
            element: None,
        })
        .collect()
}

/// What was typed in a text of a form, with the format chosen beside it; `{ text, format }` as a window sends it.
#[must_use]
pub fn typed_in(answers: &Answers, name: &str, format: &str) -> Option<Json> {
    match answers.get(name) {
        Some(Json::String(given)) => {
            let chosen =
                answers.get(format).filter(|chosen| !chosen.is_null()).cloned().unwrap_or_else(|| json!("text"));
            Some(json!({ "text": given, "format": chosen }))
        }
        given => given.cloned(),
    }
}

/// The bytes typed in an answer (`{ text, format }`), or why they cannot be read.
///
/// # Errors
/// When the answer is not what was typed.
pub fn typed_answer(value: Option<&Json>, original: Option<&[u8]>) -> Decided<Typed> {
    let typed =
        typed_text_of(value).ok_or_else(|| Failure::new("The window sends what was typed as { text, format }."))?;
    Ok(typed_bytes(&typed.text, typed.format, original))
}

#[cfg(test)]
mod tests {
    mod value_check {
        use super::super::*;
        use crate::value::testing::{key_context, read_commands, recorded_read};
        use serde_json::json;

        #[test]
        fn sends_type_key_and_gives_the_type_the_server_answered() {
            let context = key_context("value.check");
            assert_eq!(read_commands(&request(&context, &Json::Null).unwrap()), vec!["TYPE user:7"]);
            assert_eq!(parse(&recorded_read("type-hash").1, &Json::Null).unwrap(), json!({ "type": "hash" }));
            assert_eq!(parse(&recorded_read("type-none").1, &Json::Null).unwrap(), json!({ "type": "none" }));
        }

        #[test]
        fn sends_the_commands_a_write_compares_and_gives_their_replies_as_they_are() {
            let (args, replies) = recorded_read("check-hget");
            let context = key_context("value.check");
            assert_eq!(
                read_commands(&request(&context, &args).unwrap()),
                vec!["HGET user:7 nickname", "HEXISTS user:7 email"]
            );
            let parsed = parse(&replies, &args).unwrap();
            assert_eq!(parsed["replies"][1], json!(0));
        }

        #[test]
        fn sends_no_command_that_writes() {
            let context = key_context("value.check");
            assert!(request(&context, &json!({ "commands": [["DEL", "user:7"]] })).is_err());
        }
    }
}
