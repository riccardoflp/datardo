//! Ported from `src/features/key/new.ts`
//! Feature: key.new
//!
//! Creates a key of a chosen type with its first value: a hash, a list, a set, a sorted set or a stream cannot exist
//! empty. A string is `SET … NX`, with its expiry in the same command; another type with an expiry runs as `MULTI`,
//! the command, `EXPIRE` or `PEXPIREAT`, `EXEC`, so that the key is never left without its expiry. The values are
//! typed as text (`value.typed-bytes`, M14, adds JSON and hexadecimal).

use super::parse_duration::{Duration, seconds};
use super::set_expiry::date_of_text;
use super::text;
use super::types::{
    KeyName, KeysPlace, KnownType, ReplyOutcome, database_name, key_args, keys_undo, known_label, known_word,
    name_of_text, name_text, needs, notify_success, one_key_request, parse_exists, place_of, read_only_message,
    refresh_after, refused_reply, words, write_step,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{
    Answers, Context, Decided, EngineStep, NO_DANGER, NotificationAction, Outcome, Plan, ReadFeature, ReadStart, Reply,
    Step, ask, need_read, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::{js_number_text, js_trim};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::target::Target;
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};

/// The identifier of the read that says whether the name is taken.
pub const EXISTS_READ_ID: &str = "key.new:read";

/// When the key expires: never, after a number of seconds, or at a date in milliseconds.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NewExpiry {
    /// Never.
    None,
    /// After a number of seconds.
    In {
        /// The seconds.
        #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
        seconds: f64,
    },
    /// At a date.
    On {
        /// The date, in milliseconds since 1970.
        #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
        at: f64,
    },
}

fn text_field(key: &str, label: &str, value: &str) -> TextField {
    TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(value.to_owned()),
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    }
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The form **New key in db0**: name, type, the first value of every type, and the expiry.
fn new_form(place: &KeysPlace) -> Outcome {
    let mut name = text_field("name", text::new::NAME, place.namespace.as_deref().unwrap_or(""));
    name.rules = Some(vec![TextRule::NotEmpty { message: text::new::EMPTY_NAME.to_owned() }]);
    ask(Question {
        title: text::new::form(&database_name(place.database)),
        text: None,
        button: text::new::BUTTON.to_owned(),
        fields: vec![
            Field::Text(name),
            Field::PickOne(PickOne {
                key: "type".to_owned(),
                label: text::new::TYPE.to_owned(),
                choices: KnownType::ALL.iter().map(|type_| choice(type_.as_str(), known_label(*type_))).collect(),
                default: Some("string".to_owned()),
            }),
            Field::Text(text_field("field", text::new::FIELD, "")),
            Field::Text(text_field("value", text::new::VALUE, "")),
            Field::Text(text_field("score", text::new::SCORE, "0")),
            Field::Text(text_field("id", text::new::ID, "*")),
            Field::PickOne(PickOne {
                key: "expiry".to_owned(),
                label: text::new::EXPIRY.to_owned(),
                choices: vec![
                    choice("none", text::new::EXPIRY_NONE),
                    choice("in", text::new::EXPIRY_IN),
                    choice("on", text::new::EXPIRY_ON),
                ],
                default: Some("none".to_owned()),
            }),
            Field::Text(text_field("duration", text::new::DURATION, "")),
            Field::Text(text_field("date", text::new::DATE, "")),
        ],
        element: None,
        about: None,
        key: None,
    })
}

fn answer<'a>(answers: &'a Answers, key: &str, otherwise: &'a str) -> &'a str {
    answers.get(key).and_then(Json::as_str).unwrap_or(otherwise)
}

/// What was typed that cannot be read, with the message shown under its field (`/invalid`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Invalid {
    /// What cannot be read.
    Invalid {
        /// The message shown under its field.
        message: String,
    },
}

impl Invalid {
    /// The message shown under its field.
    #[must_use]
    pub fn message(&self) -> &str {
        let Self::Invalid { message } = self;
        message
    }
}

fn invalid(message: impl Into<String>) -> Invalid {
    Invalid::Invalid { message: message.into() }
}

/// The expiry asked, or why what was typed cannot be read. A date is read in the local time zone `zone`.
///
/// # Errors
/// What was typed cannot be read.
pub fn expiry_of(answers: &Answers, now: f64, zone: &LocalZone) -> Result<NewExpiry, Invalid> {
    match answers.get("expiry").and_then(Json::as_str) {
        Some("in") => match seconds(answer(answers, "duration", "")) {
            Duration::Error { message } => Err(invalid(message)),
            Duration::Seconds { seconds } => Ok(NewExpiry::In { seconds }),
        },
        Some("on") => {
            let at = date_of_text(answer(answers, "date", ""), zone).ok_or_else(|| invalid(text::new::BAD_DATE))?;
            if at <= now { Err(invalid(text::new::PAST_DATE)) } else { Ok(NewExpiry::On { at }) }
        }
        _ => Ok(NewExpiry::None),
    }
}

/// The digits of `\d+` from `at`: where they end, or none when there is none.
fn digits_end(bytes: &[u8], at: usize) -> Option<usize> {
    let end = at + bytes.get(at..)?.iter().take_while(|byte| byte.is_ascii_digit()).count();
    (end > at).then_some(end)
}

/// Whether a score is what `ZADD` reads: `/^[+-]?inf$/iu` or `/^[+-]?(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?$/u`.
#[must_use]
pub fn is_score(score: &str) -> bool {
    let unsigned = score.strip_prefix(['+', '-']).unwrap_or(score);
    if unsigned.eq_ignore_ascii_case("inf") {
        return true;
    }
    let bytes = unsigned.as_bytes();
    let after_mantissa = match digits_end(bytes, 0) {
        Some(end) if bytes.get(end) == Some(&b'.') => {
            end + 1 + bytes.get(end + 1..).unwrap_or_default().iter().take_while(|byte| byte.is_ascii_digit()).count()
        }
        Some(end) => end,
        None if bytes.first() == Some(&b'.') => match digits_end(bytes, 1) {
            Some(end) => end,
            None => return false,
        },
        None => return false,
    };
    let rest = bytes.get(after_mantissa..).unwrap_or_default();
    match rest.split_first() {
        None => true,
        Some((b'e' | b'E', exponent)) => {
            let exponent = exponent.strip_prefix(b"+").or_else(|| exponent.strip_prefix(b"-")).unwrap_or(exponent);
            !exponent.is_empty() && exponent.iter().all(u8::is_ascii_digit)
        }
        Some(_) => false,
    }
}

/// Whether an ID is what `XADD` takes here: `/^(\*|\d+(-(\d+|\*))?)$/u`.
fn is_stream_id(id: &str) -> bool {
    if id == "*" {
        return true;
    }
    let (milliseconds, sequence) = id.split_once('-').map_or((id, None), |(first, rest)| (first, Some(rest)));
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    all_digits(milliseconds) && sequence.is_none_or(|sequence| sequence == "*" || all_digits(sequence))
}

/// The words of a command.
pub type Words = Vec<Bytes>;

/// The command that creates the key with its first value, or why a value cannot be read.
///
/// # Errors
/// A score or an ID that cannot be read.
pub fn create_command(type_: KnownType, name: &KeyName, answers: &Answers) -> Result<Words, Invalid> {
    let value = name_of_text(answer(answers, "value", ""));
    let field = name_of_text(answer(answers, "field", ""));
    let command = |head: &str, rest: Vec<Bytes>| {
        let mut command = words(&[head]);
        command.push(name.clone());
        command.extend(rest);
        command
    };
    Ok(match type_ {
        KnownType::String => command("SET", vec![value, Bytes::from("NX")]),
        KnownType::Hash => command("HSET", vec![field, value]),
        KnownType::List => command("RPUSH", vec![value]),
        KnownType::Set => command("SADD", vec![value]),
        KnownType::Zset => {
            let score = js_trim(answer(answers, "score", "0"));
            if !is_score(score) {
                return Err(invalid(text::new::BAD_SCORE));
            }
            command("ZADD", vec![Bytes::from_text(score), value])
        }
        KnownType::Stream => {
            let id = js_trim(answer(answers, "id", "*"));
            if !is_stream_id(id) {
                return Err(invalid(text::new::BAD_ID));
            }
            command("XADD", vec![Bytes::from_text(id), field, value])
        }
    })
}

/// The steps: `SET … NX` with its expiry, or the command alone, or `MULTI`, the command, the expiry, `EXEC`.
#[must_use]
pub fn create_steps(place: &KeysPlace, name: &KeyName, command: &Words, expiry: NewExpiry) -> Vec<EngineStep> {
    let (expire, set_option) = match expiry {
        NewExpiry::None => return vec![write_step(place, command.clone(), None)],
        NewExpiry::In { seconds } => (("EXPIRE", js_number_text(seconds)), ("EX", js_number_text(seconds))),
        NewExpiry::On { at } => (("PEXPIREAT", js_number_text(at)), ("PXAT", js_number_text(at))),
    };
    if command.first().map(Bytes::as_slice) == Some(b"SET".as_slice()) {
        let mut set = command.clone();
        set.extend([Bytes::from(set_option.0), Bytes::from_text(&set_option.1)]);
        return vec![write_step(place, set, None)];
    }
    let expire_command = vec![Bytes::from(expire.0), name.clone(), Bytes::from_text(&expire.1)];
    vec![
        write_step(place, words(&["MULTI"]), None),
        write_step(place, command.clone(), None),
        write_step(place, expire_command, None),
        write_step(place, words(&["EXEC"]), None),
    ]
}

fn type_of(answers: &Answers) -> KnownType {
    answers.get("type").and_then(Json::as_str).and_then(KnownType::of).unwrap_or(KnownType::String)
}

/// Feature: key.new — the form, `EXISTS <name>`, then the command of the type with its first value and its expiry;
/// recorded as `New hash user:7`, the key kept as missing so that the undo deletes it.
///
/// # Errors
/// When it was not started on a database of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers).ok_or_else(|| needs("key.new needs a database of a Redis connection."))?;
    if place.connection.saved.read_only {
        return Ok(refuse("key.new/read-only", read_only_message(&place)));
    }
    let Some(typed) = answers.get("name").and_then(Json::as_str) else {
        return Ok(new_form(&place));
    };
    if typed.is_empty() {
        return Ok(refuse("key.new/invalid", text::new::EMPTY_NAME));
    }
    let name = name_of_text(typed);
    let type_ = type_of(answers);
    let command = create_command(type_, &name, answers);
    let expiry = expiry_of(answers, context.now, &context.zone);
    let command = match command {
        Ok(command) => command,
        Err(invalid) => return Ok(refuse("key.new/invalid", invalid.message())),
    };
    let expiry = match expiry {
        Ok(expiry) => expiry,
        Err(invalid) => return Ok(refuse("key.new/invalid", invalid.message())),
    };
    let Some(exists) = answers.get("exists").and_then(Json::as_bool) else {
        return Ok(need_read("exists", EXISTS_READ_ID, key_args(&place, name.as_slice(), None)));
    };
    let shown = name_text(name.as_slice());
    if exists {
        return Ok(refuse("key.new/exists", text::new::exists(&shown)));
    }
    let word = known_word(type_);
    let open = NotificationAction {
        label: text::new::OPEN.to_owned(),
        element: None,
        feature: FeatureId::from("key.open"),
        target: Target::Key { connection: place.connection_id().clone(), database: place.database, key: name.clone() },
        args: None,
    };
    Ok(run(Plan {
        title: text::new::title(word, &shown),
        steps: create_steps(&place, &name, &command, expiry).into_iter().map(Step::Engine).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: keys_undo(context, &place, std::slice::from_ref(&name), None)?,
        publishes: false,
        after: vec![
            notify_success(text::new::done(word, &shown, &database_name(place.database)), vec![open]),
            refresh_after(&place),
        ],
    }))
}

/// What the reply of `SET … NX` means: nil is a key created meanwhile (`/exists`).
#[must_use]
pub fn after_reply(reply: &RedisReply, name: &[u8]) -> ReplyOutcome {
    if *reply == RedisReply::Null {
        refused_reply("key.new/exists", text::new::created_meanwhile(&name_text(name)))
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

/// `key.new:read`: `EXISTS <name>`.
pub const READ: ReadFeature = ReadFeature { id: EXISTS_READ_ID, request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, merged};
    use crate::key::testing::{
        answers, cache_read_only, commands_of, connected, key_context, key_context_in, name, on_database,
        on_database_of, plan_of, recorded_replies, undo_names,
    };
    use crate::key::types::hex_of;
    use serde_json::json;

    fn context() -> Context {
        key_context("key.new", on_database(0))
    }

    fn string() -> Json {
        json!({ "name": "orders:42", "type": "string", "value": "hello", "expiry": "none", "exists": false })
    }

    fn string_with(more: &Json) -> Answers {
        answers(merged(string(), more))
    }

    mod key_new {
        use super::*;

        #[test]
        fn opens_the_form_with_the_name_orders_and_the_type_string_in_the_tab_of_the_namespace_orders() {
            let outcome = plan(&context(), &answers(json!({ "args": { "namespace": "orders:" } }))).unwrap();
            assert_match(&outcome, &json!({ "kind": "ask", "question": { "title": "New key in db0" } }));
            let Outcome::Ask { question } = outcome else { panic!("not asked") };
            assert_match(
                &question.fields[..2],
                &json!([{ "key": "name", "default": "orders:" }, { "key": "type", "default": "string" }]),
            );
        }

        #[test]
        fn reads_exists_orders_42_then_sends_set_orders_42_hello_nx() {
            let mut typed = answers(string());
            typed.remove("exists");
            assert_json(
                &plan(&context(), &typed).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "exists",
                        "read": "key.new:read",
                        "args": { "connection": "c-cache", "database": 0, "key": hex_of(b"orders:42") },
                    },
                }),
            );
            assert_eq!(commands_of(&plan(&context(), &answers(string())).unwrap()), ["SET orders:42 hello NX"]);
        }

        #[test]
        fn sends_set_orders_42_hello_nx_ex_3600_with_the_expiry_in_1h() {
            let set = plan(&context(), &string_with(&json!({ "expiry": "in", "duration": "1h" }))).unwrap();
            assert_eq!(commands_of(&set), ["SET orders:42 hello NX EX 3600"]);
        }

        #[test]
        fn sends_multi_hset_user_7_name_ada_expire_user_7_3600_exec_for_a_hash_with_the_expiry_in_1h() {
            let hash = json!({
                "name": "user:7", "type": "hash", "field": "name", "value": "Ada", "expiry": "in", "duration": "1h",
                "exists": false,
            });
            assert_eq!(
                commands_of(&plan(&context(), &answers(hash)).unwrap()),
                ["MULTI", "HSET user:7 name Ada", "EXPIRE user:7 3600", "EXEC"]
            );
        }

        #[test]
        fn sends_zadd_board_0_ada_for_a_sorted_set_with_the_default_score() {
            let zset = json!({ "name": "board", "type": "zset", "value": "ada", "score": "0", "exists": false });
            assert_eq!(commands_of(&plan(&context(), &answers(zset)).unwrap()), ["ZADD board 0 ada"]);
        }

        #[test]
        fn sends_xadd_events_type_signup_for_a_stream_with_the_default_id() {
            let stream = json!({
                "name": "events", "type": "stream", "id": "*", "field": "type", "value": "signup", "exists": false,
            });
            assert_eq!(commands_of(&plan(&context(), &answers(stream)).unwrap()), ["XADD events * type signup"]);
        }

        #[test]
        fn creates_a_string_with_an_empty_value_with_set_orders_42_nx() {
            let created = plan_of(&plan(&context(), &string_with(&json!({ "value": "" }))).unwrap());
            assert_eq!(created.steps[0].text(), "SET orders:42 \"\" NX");
        }

        #[test]
        fn says_a_key_named_user_7_already_exists_and_writes_nothing() {
            assert_eq!(recorded_replies("exists-taken"), [RedisReply::Number(1.0)]);
            assert_json(
                &plan(&context(), &string_with(&json!({ "name": "user:7", "exists": true }))).unwrap(),
                &json!({ "kind": "refuse", "code": "key.new/exists", "message": "A key named user:7 already exists." }),
            );
        }

        #[test]
        fn is_recorded_as_new_hash_user_7_keeping_the_key_as_missing_with_open_in_the_notification() {
            let hash = json!({ "name": "user:7", "type": "hash", "field": "name", "value": "Ada", "exists": false });
            let created = plan_of(&plan(&context(), &answers(hash)).unwrap());
            assert_eq!(created.title, "New hash user:7");
            assert_json(
                &created.undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&[hex_of(b"user:7")]) } }),
            );
            assert_match(
                &created.after[0],
                &json!({
                    "kind": "notify",
                    "text": "Created the hash user:7 in db0.",
                    "actions": [{ "label": "Open", "feature": "key.open" }],
                }),
            );
        }

        #[test]
        fn says_on_a_read_only_connection_that_cache_local_is_read_only() {
            let read_only = cache_read_only();
            let context =
                key_context_in("key.new", on_database_of(0, &read_only), connected(&read_only, "7.4.1", vec![]));
            assert_json(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.new/read-only",
                    "message": "The connection Cache local is read-only.",
                }),
            );
        }

        #[test]
        fn refuses_an_empty_name_a_score_that_is_not_a_number_a_duration_it_cannot_read_and_a_date_in_the_past() {
            assert_match(
                &plan(&context(), &string_with(&json!({ "name": "" }))).unwrap(),
                &json!({ "code": "key.new/invalid", "message": "Enter the name of the key." }),
            );
            let high = json!({ "name": "board", "type": "zset", "value": "ada", "score": "high" });
            assert_match(&plan(&context(), &answers(high)).unwrap(), &json!({ "code": "key.new/invalid" }));
            let infinite = json!({ "name": "board", "type": "zset", "value": "ada", "score": "-inf", "exists": false });
            assert!(matches!(plan(&context(), &answers(infinite)).unwrap(), Outcome::Run { .. }));
            assert_match(
                &plan(&context(), &string_with(&json!({ "expiry": "in", "duration": "soon" }))).unwrap(),
                &json!({ "code": "key.new/invalid", "message": "Enter a duration, for example 90, 15m, 2h or 7d." }),
            );
            assert_match(
                &plan(&context(), &string_with(&json!({ "expiry": "on", "date": "2020-01-01 00:00Z" }))).unwrap(),
                &json!({
                    "code": "key.new/invalid",
                    "message": "The date is in the past: the key would be deleted at once.",
                }),
            );
        }

        #[test]
        fn says_not_created_when_set_nx_answers_nil() {
            assert_eq!(recorded_replies("set-nx-taken"), [RedisReply::Null]);
            assert_json(
                &after_reply(&RedisReply::Null, b"orders:42"),
                &json!({
                    "kind": "refuse",
                    "code": "key.new/exists",
                    "message": "Not created: a key named orders:42 was created meanwhile.",
                }),
            );
            assert_eq!(after_reply(&RedisReply::Bytes(name("OK")), b"orders:42"), ReplyOutcome::Done);
        }
    }

    #[test]
    fn reads_scores_and_ids_as_zadd_and_xadd_take_them() {
        for score in ["0", "-1.5", "+.5", "1e10", "2E-3", "INF", "-inf", "3."] {
            assert!(is_score(score), "{score}");
        }
        for score in ["", ".", "e5", "1e", "1.5.2", "infinity", "0x10", " 1"] {
            assert!(!is_score(score), "{score}");
        }
        for id in ["*", "1700000000000", "1700000000000-0", "1-*"] {
            assert!(is_stream_id(id), "{id}");
        }
        for id in ["", "-", "1-", "a-1", "*-1", "1-2-3"] {
            assert!(!is_stream_id(id), "{id}");
        }
    }
}
