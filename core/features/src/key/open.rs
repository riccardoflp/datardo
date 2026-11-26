//! Ported from `src/features/key/open.ts`
//! Feature: key.open
//!
//! Opens one key in a tab of its own, where its value has all the room of the main island. `TYPE <key>` says which
//! view the tab has and that the key exists; a key that already has its tab makes that tab active.

use super::text;
use super::types::{
    KeyName, KeysPlace, database_name, hex_of, is_connected, key_args, name_of_text, name_text, needs, one_key_request,
    parse_type, place_of, quoted, separator_of, text_of_name,
};
use crate::nav::types::app_plan;
use crate::tab::open::same_tab;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, OperationFeature, Outcome, ReadFeature, ReadStart, Reply, Step, ask, need_read,
    refuse, run,
};
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::state::tabs::TabShows;
use serde_json::json;

/// The identifier of the read of the key's type.
pub const TYPE_READ_ID: &str = "key.open:read";

/// What the key tab of a key shows: its name as text, and the bytes in hexadecimal when the name is not text.
///
/// # Errors
/// When the setting of the separator is not declared.
pub fn key_tab_shows(context: &Context, place: &KeysPlace, name: &[u8]) -> Decided<TabShows> {
    let as_text = text_of_name(name);
    Ok(TabShows::Key {
        connection: place.connection_id().clone(),
        database: place.database,
        key_hex: as_text.is_none().then(|| hex_of(name)),
        key: as_text.unwrap_or_else(|| quoted(name)),
        separator: separator_of(context)?,
    })
}

/// The step that opens the key tab, or makes the open one active.
///
/// # Errors
/// When the setting of the separator is not declared.
pub fn open_key_step(context: &Context, place: &KeysPlace, name: &[u8]) -> Decided<AppStep> {
    let shows = key_tab_shows(context, place, name)?;
    let open = same_tab(&context.state, &shows);
    let (key, database, connection) = (name_text(name), database_name(place.database), &place.connection.saved.name);
    Ok(match open {
        None => AppStep {
            text: text::open::step(&key, &database, connection),
            on_failure: None,
            group: None,
            action: "tab.open".to_owned(),
            args: json!({ "shows": to_json(&shows), "background": false }),
        },
        Some(open) => AppStep {
            text: text::open::activate(&key, &database, connection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": open.id }),
        },
    })
}

/// The name asked by **Open key…**, when there is no key in what the feature was started on; `None` asks it.
fn asked_name(place: &KeysPlace, answers: &Answers) -> Option<KeyName> {
    if let Some(key) = &place.key {
        return Some(key.clone());
    }
    answers.get("name").and_then(Json::as_str).filter(|typed| !typed.is_empty()).map(name_of_text)
}

/// The dialog **Open key**, with the name of the key.
fn name_question() -> Outcome {
    ask(Question {
        title: text::open::TITLE.to_owned(),
        text: None,
        button: text::open::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text::open::NAME.to_owned(),
            default: None,
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::NotEmpty { message: text::open::NAME.to_owned() }]),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: key.open — reads `TYPE <key>`, then the app step `open the key tab orders:42 of db0 on Cache local`.
/// Refused for a key that does not exist (`/gone`, or `/not-found` from **Open key…**) and when not connected.
///
/// # Errors
/// When it was not started on a key or a database of a Redis connection, or the setting of the separator is not
/// declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(needs("key.open needs a key of a Redis connection."));
    };
    if !is_connected(context, &place) {
        return Ok(refuse("key.open/not-connected", text::not_connected(&place.connection.saved.name)));
    }
    let Some(name) = asked_name(&place, answers) else {
        return Ok(name_question());
    };
    let Some(type_) = answers.get("type").and_then(Json::as_str) else {
        return Ok(need_read("type", TYPE_READ_ID, key_args(&place, name.as_slice(), None)));
    };
    if type_ == "none" {
        return Ok(if place.key.is_none() {
            refuse(
                "key.open/not-found",
                text::open::not_found(&name_text(name.as_slice()), &database_name(place.database)),
            )
        } else {
            refuse("key.open/gone", text::gone(&name_text(name.as_slice())))
        });
    }
    let step = open_key_step(context, &place, name.as_slice())?;
    Ok(run(app_plan(text::open::TITLE, vec![Step::App(step)], Vec::new())))
}

/// key.open.
pub const OPEN: OperationFeature = OperationFeature { id: "key.open", plan };

fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(one_key_request("TYPE", args)))
}

fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::String(parse_type(replies)))
}

/// `key.open:read`: `TYPE <key>`, whose answer is the type, or `none`.
pub const READ: ReadFeature = ReadFeature { id: TYPE_READ_ID, request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, state_with};
    use crate::key::testing::{
        answers, cache, cache_read_only, connected, key_context, key_context_in, name, on_database, on_key, on_key_of,
        plan_of, recorded_replies, sent,
    };
    use datardo_shared::feature::Undo;
    use datardo_shared::json::Bytes;

    fn key_tab() -> TabShows {
        TabShows::Key {
            connection: cache().saved.id,
            database: 0,
            key: "orders:42".to_owned(),
            key_hex: None,
            separator: ":".to_owned(),
        }
    }

    fn replies(exchange: &str) -> Vec<Reply> {
        recorded_replies(exchange).into_iter().map(Reply::Redis).collect()
    }

    mod key_open {
        use super::*;

        #[test]
        fn reads_type_orders_42_then_opens_a_tab_of_the_key_orders_42_of_db0() {
            let context = key_context("key.open", on_key(name("orders:42")));
            let args = json!({ "connection": cache().saved.id, "database": 0, "key": hex_of(b"orders:42") });
            assert_json(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({ "kind": "read", "need": { "key": "type", "read": "key.open:read", "args": args } }),
            );
            assert_eq!(sent(&request(&context, &args).unwrap()), ["TYPE orders:42"]);
            assert_eq!(parse(&replies("type-hash"), &Json::Null).unwrap(), json!("hash"));
            let opened = plan_of(&plan(&context, &answers(json!({ "type": "hash" }))).unwrap());
            assert_json(
                &opened.steps,
                &json!([{
                    "kind": "app",
                    "action": "tab.open",
                    "args": { "shows": to_json(&key_tab()), "background": false },
                    "text": "open the key tab orders:42 of db0 on Cache local",
                }]),
            );
            assert!(matches!(opened.undo, Undo::Cannot { .. }));
        }

        #[test]
        fn makes_the_tab_of_orders_42_active_when_it_is_open_and_opens_no_other() {
            let context =
                key_context_in("key.open", on_key(name("orders:42")), connected(&cache(), "7.4.1", vec![key_tab()]));
            let steps = plan_of(&plan(&context, &answers(json!({ "type": "hash" }))).unwrap()).steps;
            assert_eq!(steps.len(), 1);
            assert_match(&steps, &json!([{ "action": "tab.activate", "args": { "tab": "t1" } }]));
        }

        #[test]
        fn opens_nothing_for_a_row_marked_gone_and_says_the_key_no_longer_exists() {
            let context = key_context("key.open", on_key(name("orders:42")));
            assert_eq!(parse(&replies("type-none"), &Json::Null).unwrap(), json!("none"));
            assert_json(
                &plan(&context, &answers(json!({ "type": "none" }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.open/gone",
                    "message": "The key orders:42 no longer exists: it was deleted or it expired.",
                }),
            );
        }

        #[test]
        fn asks_the_name_from_open_key_and_says_there_is_no_key_nothing_here_in_db0() {
            let context = key_context("key.open", on_database(0));
            assert_match(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({ "kind": "ask", "question": { "fields": [{ "key": "name" }] } }),
            );
            assert_json(
                &plan(&context, &answers(json!({ "name": "nothing:here", "type": "none" }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.open/not-found",
                    "message": "There is no key named nothing:here in db0.",
                }),
            );
        }

        #[test]
        fn opens_the_key_on_a_read_only_connection() {
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.open",
                on_key_of(name("orders:42"), &read_only, 0),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert!(matches!(plan(&context, &answers(json!({ "type": "hash" }))).unwrap(), Outcome::Run { .. }));
        }

        #[test]
        fn opens_a_key_of_the_type_rejson_rl() {
            let outcome = plan(&key_context("key.open", on_key(name("doc"))), &answers(json!({ "type": "ReJSON-RL" })));
            assert!(matches!(outcome.unwrap(), Outcome::Run { .. }));
        }

        #[test]
        fn refuses_when_cache_local_is_not_connected() {
            let context = key_context_in("key.open", on_key(name("orders:42")), state_with(&[cache()], &[], true));
            assert_json(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({ "kind": "refuse", "code": "key.open/not-connected", "message": "Cache local is not connected." }),
            );
        }

        #[test]
        fn opens_a_name_that_is_not_text_with_its_bytes_in_hexadecimal() {
            let bytes = Bytes(vec![0x75, 0x73, 0x65, 0x72, 0x3a, 0xff]);
            let opened =
                plan_of(&plan(&key_context("key.open", on_key(bytes)), &answers(json!({ "type": "string" }))).unwrap());
            assert_match(
                &opened.steps[0],
                &json!({ "args": { "shows": { "key": "\"user:\\xff\"", "keyHex": "757365723aff" } } }),
            );
        }
    }
}
