//! Ported from `src/features/pubsub/publish.ts`
//! Feature: pubsub.publish
//!
//! Sends one message to a channel, on the connection's ordinary client, for example to try what a subscriber does with
//! it. The form says what is sent; no confirmation follows, since a message deletes and overwrites nothing. It cannot
//! be undone: a message that was delivered cannot be withdrawn. Refused on a read-only connection.

use super::text;
use super::types::{
    PubSubPage, bytes_of, bytes_of_hex, page_connection_of, parses_as_json, pubsub_page_of, start_args,
};
use crate::console::output::size_text;
use crate::runner::step_text::command_line;
use datardo_shared::engine_request::{EngineRequest, RedisRequest};
use datardo_shared::feature::{
    After, Answers, Context, Decided, EngineStep, NO_DANGER, Outcome, Plan, Step, Undo, ask, refuse, run,
};
use datardo_shared::json::{Bytes, Json, JsonObject};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};

/// How the text of **Message** is sent.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SendAs {
    Text,
    Json,
    Hex,
}

/// What the form holds.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishForm {
    /// The channel.
    pub channel: String,
    /// The message, as typed.
    pub message: String,
    /// How it is sent.
    pub send_as: SendAs,
}

/// This form sends a message of up to this many bytes (Datardo's choice).
pub const PUBLISH_MOST_BYTES: usize = 1_048_576;

/// The key of `state.runner.remembered` under which the channel published to last is kept, by connection.
pub const LAST_CHANNEL_KEY: &str = "pubsub.publish";

/// Why the form cannot be sent, with its code: the form shows it under its field and disables **Publish**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PublishProblem {
    /// The code of the refusal.
    pub code: String,
    /// What the user is shown.
    pub message: String,
}

/// The text without its white space, as `replace(/\s+/gu, '')` leaves it.
fn without_space(text: &str) -> String {
    text.chars().filter(|character| !is_js_space(*character)).collect()
}

fn hex_problem(typed: &str) -> Option<PublishProblem> {
    let digits = without_space(typed);
    if let Some(wrong) = digits.chars().find(|character| !character.is_ascii_hexdigit()) {
        return Some(PublishProblem {
            code: "pubsub.publish/invalid-hex".to_owned(),
            message: text::publish::not_hex(&wrong.to_string()),
        });
    }
    (!digits.len().is_multiple_of(2)).then(|| PublishProblem {
        code: "pubsub.publish/invalid-hex".to_owned(),
        message: text::publish::odd_hex(digits.len() as f64),
    })
}

fn json_problem(typed: &str) -> Option<PublishProblem> {
    if parses_as_json(typed) {
        return None;
    }
    // The reason is serde_json's: the words of JavaScript's `SyntaxError` are the engine's own.
    let said = serde_json::from_str::<serde::de::IgnoredAny>(typed)
        .err()
        .map_or_else(|| "Unexpected token".to_owned(), |error| error.to_string());
    Some(PublishProblem { code: "pubsub.publish/invalid-json".to_owned(), message: text::publish::invalid_json(&said) })
}

/// The bytes sent: the text in UTF-8, the JSON as typed, or the bytes the pairs of hexadecimal digits name.
#[must_use]
pub fn message_bytes(form: &PublishForm) -> Bytes {
    if form.send_as == SendAs::Hex {
        return bytes_of_hex(&without_space(&form.message)).unwrap_or_default();
    }
    bytes_of(&form.message.replace("\r\n", "\n").replace('\r', "\n"))
}

/// What keeps the form from being sent, as the user types, or none when it can be sent.
#[must_use]
pub fn publish_problem(form: &PublishForm) -> Option<PublishProblem> {
    if form.channel.is_empty() {
        return Some(PublishProblem {
            code: "pubsub.publish/no-channel".to_owned(),
            message: text::publish::NO_CHANNEL.to_owned(),
        });
    }
    let problem = match form.send_as {
        SendAs::Hex => hex_problem(&form.message),
        SendAs::Json => json_problem(&form.message),
        SendAs::Text => None,
    };
    if problem.is_some() {
        return problem;
    }
    let size = message_bytes(form).0.len();
    (size > PUBLISH_MOST_BYTES).then(|| PublishProblem {
        code: "pubsub.publish/too-large".to_owned(),
        message: text::publish::too_large(&size_text(size as f64)),
    })
}

/// The message in pairs of hexadecimal digits, as **Publish again…** puts in the form a message that is not text.
fn spaced_hex(hex: &str) -> String {
    let characters: Vec<char> = hex.chars().collect();
    characters
        .chunks(2)
        .filter(|pair| pair.len() == 2)
        .map(|pair| pair.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The channel the form proposes: the entry point's, else the one published to last from this page.
fn proposed_channel(context: &Context, page: Option<&PubSubPage>, args: &JsonObject) -> String {
    if let Some(channel) = args.get("channel").and_then(Json::as_str) {
        return channel.to_owned();
    }
    let Some(page) = page else {
        return String::new();
    };
    if let Some(last) = &page.fields.last_channel {
        return last.clone();
    }
    context
        .state
        .runner
        .remembered
        .get(LAST_CHANNEL_KEY)
        .and_then(|remembered| remembered.get(page.fields.connection.as_str()))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_owned()
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The form **Publish a message**. `args` may hold `channel` (the entry point's), and `message` or `messageHex` (the
/// message of **Publish again…**, which chooses **Hexadecimal** for a message that is not text).
#[must_use]
pub fn publish_question(context: &Context, page: Option<&PubSubPage>, args: &JsonObject) -> Question {
    let hex = args.get("messageHex").and_then(Json::as_str);
    let message = match hex {
        Some(hex) => spaced_hex(hex),
        None => args.get("message").and_then(Json::as_str).unwrap_or("").to_owned(),
    };
    Question {
        title: text::publish::QUESTION.to_owned(),
        text: Some(text::publish::TAKEN_BACK.to_owned()),
        button: text::publish::BUTTON.to_owned(),
        fields: vec![
            Field::Text(TextField {
                key: "channel".to_owned(),
                label: text::publish::CHANNEL.to_owned(),
                default: Some(proposed_channel(context, page, args)),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![TextRule::NotEmpty { message: text::publish::NO_CHANNEL.to_owned() }]),
            }),
            Field::Text(TextField {
                key: "message".to_owned(),
                label: text::publish::MESSAGE.to_owned(),
                default: Some(message),
                placeholder: None,
                secret: None,
                selection: None,
                rules: None,
            }),
            Field::PickOne(PickOne {
                key: "sendAs".to_owned(),
                label: text::publish::SEND_AS.to_owned(),
                choices: vec![
                    choice("text", text::publish::formats::TEXT),
                    choice("json", text::publish::formats::JSON),
                    choice("hex", text::publish::formats::HEX),
                ],
                default: Some(if hex.is_none() { "text" } else { "hex" }.to_owned()),
            }),
        ],
        element: None,
        about: None,
        key: None,
    }
}

fn form_of(answers: &Answers) -> PublishForm {
    let text = |key: &str| answers.get(key).and_then(Json::as_str).unwrap_or("").to_owned();
    PublishForm {
        channel: text("channel"),
        message: text("message"),
        send_as: match answers.get("sendAs").and_then(Json::as_str) {
            Some("json") => SendAs::Json,
            Some("hex") => SendAs::Hex,
            _ => SendAs::Text,
        },
    }
}

fn remember_channel(context: &Context, connection: &str, channel: &str) -> After {
    let mut value =
        context.state.runner.remembered.get(LAST_CHANNEL_KEY).and_then(Json::as_object).cloned().unwrap_or_default();
    value.insert(connection.to_owned(), Json::from(channel));
    After::Remember { key: LAST_CHANNEL_KEY.to_owned(), value: Json::Object(value) }
}

/// Feature: pubsub.publish — asks for the channel and the message, then sends `PUBLISH`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    if let Some(connection) = connection.filter(|connection| connection.saved.read_only) {
        return Ok(refuse("pubsub.publish/read-only", text::publish::read_only(&connection.saved.name)));
    }
    let page = id.as_ref().and_then(|id| pubsub_page_of(&context.state, id));
    let (Some(connection), Some(_)) = (connection, answers.get("channel")) else {
        return Ok(ask(publish_question(context, page, &start_args(answers))));
    };
    let form = form_of(answers);
    if let Some(problem) = publish_problem(&form) {
        return Ok(refuse(&problem.code, problem.message));
    }
    let command = vec![bytes_of("PUBLISH"), bytes_of(&form.channel), message_bytes(&form)];
    Ok(run(Plan {
        title: text::publish::title(&form.channel),
        steps: vec![Step::Engine(EngineStep {
            text: command_line(&command),
            on_failure: None,
            group: None,
            connection: connection.saved.id.clone(),
            request: EngineRequest::Redis(RedisRequest { database: 0, command, time_limit_ms: None }),
            writes: true,
        })],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::publish::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![remember_channel(context, connection.saved.id.as_str(), &form.channel)],
    }))
}

/// The notification once the server answered: how many clients received the message.
#[must_use]
pub fn published_text(channel: &str, clients: f64) -> String {
    text::publish::published(channel, clients)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::testing::{
        cache_local, cache_production, page_of, plan_of, pubsub_context, pubsub_state, recorded_reply, refusal_code,
    };
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use serde_json::json;

    fn publish_on(answers: &Answers, connection: &ConnectionView, state: AppState) -> Decided<Outcome> {
        plan(&pubsub_context("pubsub.publish", state, connection), answers)
    }

    fn publish(answers: &Answers) -> Decided<Outcome> {
        publish_on(answers, &cache_local(), pubsub_state(vec![]))
    }

    fn form(message: &str, send_as: &str, channel: &str) -> Answers {
        json!({ "channel": channel, "message": message, "sendAs": send_as }).as_object().cloned().unwrap()
    }

    fn sent_bytes(outcome: Decided<Outcome>) -> Vec<u8> {
        match &plan_of(outcome).steps[0] {
            Step::Engine(EngineStep { request: EngineRequest::Redis(request), .. }) => request.command[2].0.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn of_form(channel: &str, message: &str, send_as: SendAs) -> PublishForm {
        PublishForm { channel: channel.to_owned(), message: message.to_owned(), send_as }
    }

    fn defaults(outcome: Decided<Outcome>) -> Vec<Option<String>> {
        let Ok(Outcome::Ask { question }) = outcome else { panic!("a question") };
        question
            .fields
            .iter()
            .map(|field| match field {
                Field::Text(field) => field.default.clone(),
                Field::PickOne(field) => field.default.clone(),
                Field::PickMany(_) => None,
            })
            .collect()
    }

    mod pubsub_publish {
        use super::*;

        #[test]
        fn sends_publish_orders_status_paid_for_status_paid_as_text_with_no_confirmation() {
            let planned = plan_of(publish(&form(r#"{"status":"paid"}"#, "text", "orders")));
            assert_eq!(planned.title, "Publish to orders");
            assert_eq!(
                planned.steps.iter().map(Step::text).collect::<Vec<_>>(),
                vec![r#"PUBLISH orders "{\"status\":\"paid\"}""#]
            );
            assert_eq!(to_json(&planned.danger), json!({ "kind": "none" }));
            let Step::Engine(step) = &planned.steps[0] else { panic!("an engine step") };
            assert_eq!(step.connection, cache_local().saved.id);
        }

        #[test]
        fn notifies_how_many_clients_received_it_from_the_reply_of_publish() {
            assert_eq!(published_text("orders", 2.0), "Published to orders: 2 clients received it.");
            assert_eq!(published_text("orders", 1.0), "Published to orders: 1 client received it.");
            assert_eq!(recorded_reply("publishNobody").number(), Some(0.0));
            assert_eq!(
                published_text("orders", 0.0),
                "Published to orders: no client is subscribed, so nobody received it."
            );
        }

        #[test]
        fn sends_a_message_of_3_bytes_for_00_ff_41_as_hexadecimal_and_refuses_00_ff_4_with_pubsub_publish_invalid_hex()
        {
            assert_eq!(sent_bytes(publish(&form("00 ff 41", "hex", "orders"))), vec![0x00, 0xff, 0x41]);
            assert_eq!(
                publish_problem(&of_form("orders", "00 ff 4", SendAs::Hex)),
                Some(PublishProblem {
                    code: "pubsub.publish/invalid-hex".into(),
                    message: "Hexadecimal is pairs of the digits 0-9 and a-f: 5 digits is not a whole number of bytes."
                        .into(),
                })
            );
            assert_eq!(refusal_code(publish(&form("00 zz", "hex", "orders"))), "pubsub.publish/invalid-hex");
        }

        #[test]
        fn refuses_status_as_json_and_sends_status_paid_with_its_spaces() {
            assert_eq!(refusal_code(publish(&form(r#"{"status":"#, "json", "orders"))), "pubsub.publish/invalid-json");
            assert_eq!(
                sent_bytes(publish(&form(r#"{ "status": "paid" }"#, "json", "orders"))),
                br#"{ "status": "paid" }"#.to_vec()
            );
        }

        #[test]
        fn sends_an_empty_message_of_0_bytes() {
            assert_eq!(sent_bytes(publish(&form("", "text", "orders"))), Vec::<u8>::new());
        }

        #[test]
        fn sends_line_breaks_as_line_feeds() {
            assert_eq!(message_bytes(&of_form("orders", "a\r\nb", SendAs::Text)), bytes_of("a\nb"));
        }

        #[test]
        fn refuses_an_empty_channel_with_pubsub_publish_no_channel_and_more_than_1_mb_with_pubsub_publish_too_large() {
            assert_eq!(refusal_code(publish(&form("x", "text", ""))), "pubsub.publish/no-channel");
            let large = "x".repeat((2.4_f64 * 1_048_576.0).round() as usize);
            assert_eq!(
                publish_problem(&of_form("orders", &large, SendAs::Text)),
                Some(PublishProblem {
                    code: "pubsub.publish/too-large".into(),
                    message: "The message is 2.4 MB: this form sends up to 1 MB.".into(),
                })
            );
        }

        #[test]
        fn refuses_on_cache_production_with_pubsub_publish_read_only_and_sends_nothing() {
            assert_eq!(
                refusal_code(publish_on(&form("hello", "text", "orders"), &cache_production(), pubsub_state(vec![]))),
                "pubsub.publish/read-only"
            );
        }

        #[test]
        fn marks_the_step_as_a_write_so_that_the_runner_s_guard_refuses_it_on_a_read_only_connection() {
            let Step::Engine(step) = &plan_of(publish(&form("hello", "text", "orders"))).steps[0] else {
                panic!("an engine step")
            };
            assert!(step.writes);
        }

        #[test]
        fn adds_no_operation_to_the_undo_history_and_its_notification_has_no_undo() {
            let planned = plan_of(publish(&form("hello", "text", "orders")));
            assert!(matches!(planned.undo, Undo::Cannot { .. }));
            assert!(!planned.after.iter().any(|after| matches!(after, After::Notify { .. })));
        }

        #[test]
        fn shows_the_channel_published_to_last_when_publish_is_opened_again() {
            let planned = plan_of(publish(&form("hello", "text", "invoices")));
            let remembered = planned.after.iter().find(|after| matches!(after, After::Remember { .. }));
            assert_eq!(
                to_json(&remembered),
                json!({ "kind": "remember", "key": LAST_CHANNEL_KEY, "value": { "c-cache": "invoices" } })
            );
            let mut state = pubsub_state(vec![page_of()]);
            state.runner.remembered.insert(LAST_CHANNEL_KEY, json!({ "c-cache": "invoices" }));
            assert_eq!(defaults(publish_on(&Answers::new(), &cache_local(), state))[0].as_deref(), Some("invoices"));
            let mut page = page_of();
            page.fields.last_channel = Some("news".into());
            assert_eq!(
                defaults(publish_on(&Answers::new(), &cache_local(), pubsub_state(vec![page])))[0].as_deref(),
                Some("news")
            );
        }

        #[test]
        fn asks_with_the_form_publish_a_message_saying_that_a_published_message_cannot_be_taken_back() {
            let answers = first_answers(json!({ "channel": "orders", "messageHex": "00ff41" }));
            let Ok(Outcome::Ask { question }) = publish(&answers) else { panic!("a question") };
            assert_eq!(
                (question.title.as_str(), question.text.as_deref(), question.button.as_str()),
                ("Publish a message", Some("A published message cannot be taken back."), "Publish")
            );
            assert_eq!(
                defaults(publish(&answers)),
                vec![Some("orders".to_owned()), Some("00 ff 41".to_owned()), Some("hex".to_owned())]
            );
        }
    }
}
