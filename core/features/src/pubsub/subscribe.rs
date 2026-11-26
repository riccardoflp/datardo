//! Ported from `src/features/pubsub/subscribe.ts`
//! Feature: pubsub.subscribe
//!
//! Starts receiving the messages of one or more channels, or of every channel whose name matches a pattern. The names
//! typed are read as `console.parse-line` reads a line; with the kind **Auto**, a name that holds `*`, `?` or `[` is a
//! pattern. The first subscription opens the page's own connection (`HELLO 3 … SETNAME datardo-pubsub`, as
//! `console.connect` does), and every new channel goes in one `SUBSCRIBE`, every new pattern in one `PSUBSCRIBE`.
//! Allowed on a read-only connection: a subscription writes nothing to a deployment.
//!
//! The main process keeps the page's list of subscriptions with the functions below: the app step `pubsub.add` adds
//! the names, dimmed until the server answers their command; a reply marks them answered, and an error of the server
//! removes them and is shown under the field (`subscribe_error`).

use super::text;
use super::types::{
    NameKind, NamedSubscription, PubSubPage, Subscription, SubscriptionKind, name_text, opened_page,
    page_connection_of, pubsub_client, pubsub_page_of, start_args, subscription_args,
};
use crate::console::connect::{DEFAULT_USER, saved_user};
use crate::console::parse_line::{ReadLine, command_arguments};
use crate::console::secret_arguments::MASKED_ARGUMENT;
use crate::runner::step_text::command_line;
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::{EngineRequest, RedisRequest, redis_command};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, EngineStep, NO_DANGER, OnFailure, Outcome, Plan, Step, Undo, ask, refuse, run,
};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// A Pub/Sub page holds up to this many subscriptions (Datardo's choice).
pub const SUBSCRIPTIONS_MOST: usize = 100;

/// A name typed, with the kind it was read as.
pub type TypedName = NamedSubscription;

/// What the text typed reads as: the names, or why it cannot be read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TypedNames {
    /// The names.
    Names {
        /// Each once, in the order typed.
        names: Vec<TypedName>,
    },
    /// Why it cannot be read.
    Invalid {
        /// What the user is shown.
        message: String,
    },
}

/// Whether **Auto** reads a name as a pattern: it holds `*`, `?` or `[`.
#[must_use]
pub fn is_pattern(name: &[u8]) -> bool {
    name.iter().any(|byte| matches!(byte, 0x2a | 0x3f | 0x5b))
}

/// The names of the text typed, each once, with their kinds.
#[must_use]
pub fn typed_names(typed: &str, name_kind: NameKind) -> TypedNames {
    let arguments = match command_arguments(typed) {
        ReadLine::Invalid { message, .. } => return TypedNames::Invalid { message },
        ReadLine::Arguments { arguments, .. } => arguments,
    };
    let mut names: Vec<TypedName> = Vec::new();
    for name in arguments {
        let kind = match name_kind {
            NameKind::Auto if is_pattern(name.as_slice()) => SubscriptionKind::Pattern,
            NameKind::Auto | NameKind::Channel => SubscriptionKind::Channel,
            NameKind::Pattern => SubscriptionKind::Pattern,
        };
        if !names.iter().any(|each| each.kind == kind && each.name == name) {
            names.push(TypedName { kind, name });
        }
    }
    TypedNames::Names { names }
}

/// Whether the page has a subscription of that kind and name.
#[must_use]
pub fn is_subscribed(page: &PubSubPage, typed: &TypedName) -> bool {
    page.fields.subscriptions.iter().any(|each| each.kind == typed.kind && each.name == typed.name)
}

/// The names as a title or a step says them: `orders, invoices and news:*`.
#[must_use]
pub fn names_text<'a>(names: impl IntoIterator<Item = &'a Bytes>) -> String {
    let texts: Vec<String> = names.into_iter().map(|name| name_text(name.as_slice())).collect();
    match texts.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

fn app_step(step_text: String, action: &str, args: Json) -> AppStep {
    AppStep { text: step_text, on_failure: None, group: None, action: action.to_owned(), args }
}

/// The user `HELLO` and `AUTH` name, or none when the connection has no password.
fn auth_user(connection: &ConnectionView) -> Option<String> {
    if !connection.secrets.password {
        return None;
    }
    let user = saved_user(connection);
    Some(if user.is_empty() { DEFAULT_USER.to_owned() } else { user })
}

/// The steps that open the page's connection: `open a connection to … for Pub/Sub`, then `HELLO 3 … SETNAME`.
#[must_use]
pub fn connect_steps(connection: &ConnectionView) -> Vec<Step> {
    let user = auth_user(connection);
    let mut args = json!({ "connection": connection.saved.id });
    if let (Some(user), Some(fields)) = (&user, args.as_object_mut()) {
        fields.insert("user".to_owned(), Json::from(user.as_str()));
    }
    let set_name = EngineStep {
        text: format!("CLIENT SETNAME {}", super::types::PUBSUB_CLIENT_NAME),
        on_failure: None,
        group: None,
        connection: pubsub_client(&connection.saved.id),
        request: EngineRequest::Redis(redis_command(0, &["CLIENT", "SETNAME", super::types::PUBSUB_CLIENT_NAME])),
        writes: false,
    };
    let mut instead: Vec<Step> = user
        .iter()
        .map(|user| Step::App(app_step(format!("AUTH {user} {MASKED_ARGUMENT}"), "pubsub.auth", args.clone())))
        .collect();
    instead.push(Step::Engine(set_name));
    let auth = user.as_ref().map_or_else(String::new, |user| format!(" AUTH {user} {MASKED_ARGUMENT}"));
    vec![
        Step::App(app_step(
            text::subscribe::open(&connection.saved.hosts),
            "pubsub.open",
            json!({ "connection": connection.saved.id }),
        )),
        Step::App(AppStep {
            on_failure: Some(OnFailure::Instead {
                steps: instead,
                codes: Some(vec![Json::from("NOPROTO"), Json::from("ERR unknown command")]),
            }),
            ..app_step(format!("HELLO 3{auth} SETNAME {}", super::types::PUBSUB_CLIENT_NAME), "pubsub.hello", args)
        }),
    ]
}

fn command_step(connection: &ConnectionView, name: &str, names: &[&TypedName]) -> Step {
    let mut command = vec![Bytes::from_text(name)];
    command.extend(names.iter().map(|each| each.name.clone()));
    Step::Engine(EngineStep {
        text: command_line(&command),
        // An error of the server for one command leaves the other to run: its names are not added (After).
        on_failure: Some(OnFailure::GoOn),
        group: None,
        connection: pubsub_client(&connection.saved.id),
        request: EngineRequest::Redis(RedisRequest { database: 0, command, time_limit_ms: None }),
        writes: false,
    })
}

/// `SUBSCRIBE` with every channel, then `PSUBSCRIBE` with every pattern, each left out when it has no name.
#[must_use]
pub fn subscribe_steps(connection: &ConnectionView, names: &[TypedName]) -> Vec<Step> {
    let channels: Vec<&TypedName> = names.iter().filter(|each| each.kind == SubscriptionKind::Channel).collect();
    let patterns: Vec<&TypedName> = names.iter().filter(|each| each.kind == SubscriptionKind::Pattern).collect();
    let mut steps = Vec::new();
    if !channels.is_empty() {
        steps.push(command_step(connection, "SUBSCRIBE", &channels));
    }
    if !patterns.is_empty() {
        steps.push(command_step(connection, "PSUBSCRIBE", &patterns));
    }
    steps
}

/// The app step that adds the names to the page's list, dimmed until the server answers.
#[must_use]
pub fn add_step(connection: &ConnectionView, names: &[TypedName]) -> AppStep {
    app_step(
        text::subscribe::add(&names_text(names.iter().map(|each| &each.name)), &connection.saved.name),
        "pubsub.add",
        json!({
            "connection": connection.saved.id,
            "subscriptions": names.iter().map(subscription_args).collect::<Vec<_>>(),
        }),
    )
}

/// The steps of new subscriptions: the page's connection opened first when it has none; then the names added, and
/// sent at once while it is open or opening. While it is disconnected the names are only added, and
/// `pubsub.reconnect` subscribes to them with the others.
#[must_use]
pub fn new_subscription_steps(connection: &ConnectionView, page: &PubSubPage, names: &[TypedName]) -> Vec<Step> {
    use super::types::PageConnection;
    let waiting = matches!(page.fields.page_connection, PageConnection::Disconnected | PageConnection::NotConnected);
    let mut steps =
        if page.fields.page_connection == PageConnection::Closed { connect_steps(connection) } else { Vec::new() };
    steps.push(Step::App(add_step(connection, names)));
    if !waiting {
        steps.extend(subscribe_steps(connection, names));
    }
    steps
}

/// The kind chosen beside the field, as its answer holds it: `auto`, `channel`, `pattern`.
#[must_use]
pub fn name_kind_value(kind: NameKind) -> &'static str {
    match kind {
        NameKind::Auto => "auto",
        NameKind::Channel => "channel",
        NameKind::Pattern => "pattern",
    }
}

/// The question of Go to: the names, and their kind.
#[must_use]
pub fn subscribe_question(name_kind: NameKind) -> Question {
    let kinds = [
        (NameKind::Auto, text::show::kinds::AUTO),
        (NameKind::Channel, text::show::kinds::CHANNEL),
        (NameKind::Pattern, text::show::kinds::PATTERN),
    ];
    Question {
        title: text::subscribe::QUESTION.to_owned(),
        text: None,
        button: text::show::SUBSCRIBE.to_owned(),
        fields: vec![
            Field::Text(TextField {
                key: "names".to_owned(),
                label: text::show::NAME_FIELD.to_owned(),
                default: None,
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![TextRule::NotEmpty { message: text::show::NAME_FIELD.to_owned() }]),
            }),
            Field::PickOne(PickOne {
                key: "kind".to_owned(),
                label: text::subscribe::KIND.to_owned(),
                choices: kinds
                    .iter()
                    .map(|(kind, label)| Choice {
                        value: name_kind_value(*kind).to_owned(),
                        label: (*label).to_owned(),
                        description: None,
                        color: None,
                        element: None,
                    })
                    .collect(),
                default: Some(name_kind_value(name_kind).to_owned()),
            }),
        ],
        element: None,
        about: None,
        key: None,
    }
}

fn name_kind_of(value: Option<&Json>, fallback: NameKind) -> NameKind {
    match value.and_then(Json::as_str) {
        Some("auto") => NameKind::Auto,
        Some("channel") => NameKind::Channel,
        Some("pattern") => NameKind::Pattern,
        _ => fallback,
    }
}

/// Why the names cannot be subscribed to: all subscribed already, or too many.
fn refusal_of(page: &PubSubPage, names: &[TypedName], fresh: &[TypedName]) -> Option<Outcome> {
    if fresh.is_empty() {
        return Some(refuse(
            "pubsub.subscribe/already-subscribed",
            text::subscribe::already_subscribed(&names_text(names.iter().map(|each| &each.name))),
        ));
    }
    (page.fields.subscriptions.len() + fresh.len() > SUBSCRIPTIONS_MOST)
        .then(|| refuse("pubsub.subscribe/too-many", text::subscribe::TOO_MANY))
}

/// A value given, as `??` reads it: none when it is absent or `null`.
fn given(value: Option<&Json>) -> Option<&Json> {
    value.filter(|value| !value.is_null())
}

/// Feature: pubsub.subscribe — `{ names, kind }` from the toolbar or an active channel: the steps that subscribe to the
/// names the page is not subscribed to yet. From Go to, it asks for them.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let Some(connection) = connection.filter(|connection| {
        connection_state(&context.state.connections, &connection.saved.id) == ConnectionStateName::Connected
    }) else {
        let name = connection.map_or("", |connection| connection.saved.name.as_str());
        return Ok(refuse("pubsub.subscribe/not-connected", text::subscribe::not_connected(name)));
    };
    let page = pubsub_page_of(&context.state, &connection.saved.id)
        .cloned()
        .unwrap_or_else(|| opened_page(connection.saved.id.clone(), 0));
    let args = start_args(answers);
    let typed = given(args.get("names")).or_else(|| answers.get("names"));
    let Some(typed) = typed.and_then(Json::as_str).filter(|typed| !js_trim(typed).is_empty()) else {
        return Ok(ask(subscribe_question(page.fields.name_kind)));
    };
    let kind = name_kind_of(given(args.get("kind")).or_else(|| answers.get("kind")), page.fields.name_kind);
    let names = match typed_names(typed, kind) {
        TypedNames::Invalid { message } => return Ok(refuse("pubsub.subscribe/invalid-name", message)),
        TypedNames::Names { names } => names,
    };
    let fresh: Vec<TypedName> = names.iter().filter(|each| !is_subscribed(&page, each)).cloned().collect();
    if let Some(refusal) = refusal_of(&page, &names, &fresh) {
        return Ok(refusal);
    }
    Ok(run(Plan {
        title: text::subscribe::title(&names_text(fresh.iter().map(|each| &each.name))),
        steps: new_subscription_steps(connection, &page, &fresh),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::subscribe::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// The page once `pubsub.add` ran: the names at the end of the list, dimmed until the server answers.
#[must_use]
pub fn page_with_added(page: &PubSubPage, names: &[TypedName]) -> PubSubPage {
    let added: Vec<Subscription> = names
        .iter()
        .filter(|each| !is_subscribed(page, each))
        .map(|each| Subscription { kind: each.kind, name: each.name.clone(), answered: false, received: 0 })
        .collect();
    let mut after = page.clone();
    after.fields.subscriptions.extend(added);
    after
}

fn is_named(subscription: &Subscription, names: &[TypedName]) -> bool {
    names.iter().any(|name| name.kind == subscription.kind && name.name == subscription.name)
}

/// The page once the server answered a `SUBSCRIBE` or a `PSUBSCRIBE`: its names are no longer dimmed.
#[must_use]
pub fn page_with_answered(page: &PubSubPage, names: &[TypedName]) -> PubSubPage {
    let mut after = page.clone();
    for each in &mut after.fields.subscriptions {
        if is_named(each, names) {
            each.answered = true;
        }
    }
    after
}

/// The page once the server refused a command: its names leave the list.
#[must_use]
pub fn page_with_refused(page: &PubSubPage, names: &[TypedName]) -> PubSubPage {
    let mut after = page.clone();
    after.fields.subscriptions.retain(|each| !is_named(each, names));
    after
}

/// What is shown under the field when the server refused a command: a user whose ACL does not allow the channels.
#[must_use]
pub fn subscribe_error(names: &[TypedName], message: &str) -> String {
    if message.starts_with("NOPERM") {
        text::subscribe::not_allowed(&names_text(names.iter().map(|each| &each.name)), message)
    } else {
        message.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::keep::messages_after;
    use crate::pubsub::subscriptions::subscriptions_after;
    use crate::pubsub::testing::{
        NOW, arrival, arrived, bytes, cache_local, cache_production, changed, page_of, page_on, plan_of,
        pubsub_context, pubsub_state, pubsub_state_with, recorded_reply, refusal_code, step_texts,
    };
    use crate::pubsub::types::{Message, PageConnection, Row};
    use datardo_shared::feature::first_answers;

    fn open_page() -> PubSubPage {
        let mut page = page_of();
        page.fields.page_connection = PageConnection::Open;
        page
    }

    fn subscribe_on(names: &str, kind: &str, page: PubSubPage, connection: &ConnectionView) -> Decided<Outcome> {
        let state = pubsub_state(vec![page]);
        plan(
            &pubsub_context("pubsub.subscribe", state, connection),
            &first_answers(json!({ "names": names, "kind": kind })),
        )
    }

    fn subscribe(names: &str, kind: &str, page: PubSubPage) -> Decided<Outcome> {
        subscribe_on(names, kind, page, &cache_local())
    }

    fn subscribed(names: &[&str]) -> Vec<Subscription> {
        names
            .iter()
            .map(|name| Subscription {
                kind: if is_pattern(name.as_bytes()) { SubscriptionKind::Pattern } else { SubscriptionKind::Channel },
                name: bytes(name),
                answered: true,
                received: 0,
            })
            .collect()
    }

    fn named(subscriptions: &[Subscription]) -> Vec<TypedName> {
        subscriptions.iter().map(crate::pubsub::types::named).collect()
    }

    fn engine_commands(outcome: Decided<Outcome>) -> Vec<String> {
        plan_of(outcome)
            .steps
            .iter()
            .filter(|step| matches!(step, Step::Engine(_)))
            .map(|step| step.text().to_owned())
            .collect()
    }

    fn with_subscriptions(names: &[&str]) -> PubSubPage {
        let mut page = open_page();
        page.fields.subscriptions = subscribed(names);
        page
    }

    mod pubsub_subscribe {
        use super::*;

        #[test]
        fn sends_subscribe_orders_for_orders_with_auto_and_psubscribe_orders_for_orders() {
            assert_eq!(engine_commands(subscribe("orders", "auto", open_page())), vec!["SUBSCRIBE orders"]);
            assert_eq!(engine_commands(subscribe("orders:*", "auto", open_page())), vec!["PSUBSCRIBE orders:*"]);
        }

        #[test]
        fn sends_subscribe_orders_for_orders_with_the_kind_channel() {
            assert_eq!(engine_commands(subscribe("orders:*", "channel", open_page())), vec!["SUBSCRIBE orders:*"]);
        }

        #[test]
        fn sends_one_subscribe_and_one_psubscribe_for_orders_invoices_my_channel_news_and_adds_four_subscriptions() {
            let typed = r#"orders invoices "my channel" news:*"#;
            assert_eq!(
                engine_commands(subscribe(typed, "auto", open_page())),
                vec![r#"SUBSCRIBE orders invoices "my channel""#, "PSUBSCRIBE news:*"]
            );
            let TypedNames::Names { names } = typed_names(typed, NameKind::Auto) else { panic!("names") };
            let added = page_with_added(&page_of(), &names);
            assert_eq!(
                added
                    .fields
                    .subscriptions
                    .iter()
                    .map(|each| (each.kind, each.name.as_text().unwrap().to_owned()))
                    .collect::<Vec<_>>(),
                vec![
                    (SubscriptionKind::Channel, "orders".to_owned()),
                    (SubscriptionKind::Channel, "invoices".to_owned()),
                    (SubscriptionKind::Channel, "my channel".to_owned()),
                    (SubscriptionKind::Pattern, "news:*".to_owned()),
                ]
            );
        }

        #[test]
        fn reads_the_bytes_the_steps_send_as_console_parse_line_reads_the_line_typed() {
            let planned = plan_of(subscribe(r#""a\xffb""#, "auto", open_page()));
            let sent = planned.steps.iter().find_map(|step| match step {
                Step::Engine(EngineStep { request: EngineRequest::Redis(request), .. }) => {
                    request.command.get(1).cloned()
                }
                _ => None,
            });
            let ReadLine::Arguments { arguments, .. } = command_arguments(r#""a\xffb""#) else { panic!("arguments") };
            assert_eq!(sent, arguments.first().cloned());
        }

        #[test]
        fn lists_one_message_of_orders_after_subscribe_orders_with_the_channel_orders_and_the_message_hello() {
            let names = named(&subscribed(&["orders"]));
            let page = page_with_answered(&page_with_added(&page_of(), &names), &names);
            let kept = messages_after(&page.kept, &[arrived("orders", "hello")]);
            assert_eq!(
                kept.listed,
                vec![Row::Message(Message {
                    number: 1,
                    received_at: NOW,
                    channel: bytes("orders"),
                    pattern: None,
                    message: bytes("hello")
                })]
            );
            let message = arrival("orders", b"hello", NOW, None);
            assert_eq!(subscriptions_after(&page.fields.subscriptions, &[message])[0].received, 1);
        }

        #[test]
        fn opens_the_page_s_connection_named_datardo_pubsub_with_the_first_subscription_only() {
            assert_eq!(
                step_texts(subscribe("orders", "auto", page_of())),
                vec![
                    "open a connection to cache:6379 for Pub/Sub",
                    "HELLO 3 SETNAME datardo-pubsub",
                    "add orders to the subscriptions of the Pub/Sub page of Cache local",
                    "SUBSCRIBE orders",
                ]
            );
            assert_eq!(
                step_texts(subscribe("invoices", "auto", with_subscriptions(&["orders"]))),
                vec!["add invoices to the subscriptions of the Pub/Sub page of Cache local", "SUBSCRIBE invoices"]
            );
        }

        #[test]
        fn says_hello_with_the_user_and_for_the_password_and_falls_back_to_auth_and_client_setname() {
            let mut secured = changed(&cache_local(), json!({ "address": "redis://app@cache" }));
            secured.secrets.password = true;
            let state = pubsub_state_with(vec![page_of()], vec![secured.clone()], &[]);
            let steps = plan_of(plan(
                &pubsub_context("pubsub.subscribe", state, &secured),
                &first_answers(json!({ "names": "orders" })),
            ))
            .steps;
            assert_eq!(steps[1].text(), "HELLO 3 AUTH app *** SETNAME datardo-pubsub");
            let Some(OnFailure::Instead { steps: instead, .. }) = steps[1].on_failure() else { panic!("instead") };
            assert_eq!(
                instead.iter().map(Step::text).collect::<Vec<_>>(),
                vec!["AUTH app ***", "CLIENT SETNAME datardo-pubsub"]
            );
        }

        #[test]
        fn refuses_orders_a_second_time_with_pubsub_subscribe_already_subscribed() {
            let page = with_subscriptions(&["orders"]);
            assert_eq!(refusal_code(subscribe("orders", "auto", page.clone())), "pubsub.subscribe/already-subscribed");
            assert_eq!(engine_commands(subscribe("orders invoices", "auto", page)), vec!["SUBSCRIBE invoices"]);
        }

        #[test]
        fn makes_orders_as_a_channel_and_orders_as_a_pattern_two_subscriptions() {
            let page = with_subscriptions(&["orders"]);
            assert_eq!(engine_commands(subscribe("orders", "pattern", page)), vec!["PSUBSCRIBE orders"]);
        }

        #[test]
        fn refuses_one_more_than_100_subscriptions_with_pubsub_subscribe_too_many_and_sends_nothing() {
            let names: Vec<String> = (0..100).map(|index| format!("c{index}")).collect();
            let page = with_subscriptions(&names.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(refusal_code(subscribe("orders", "auto", page)), "pubsub.subscribe/too-many");
        }

        #[test]
        fn sends_subscribe_orders_on_cache_production_a_read_only_connection() {
            let mut page = page_on(&cache_production());
            page.fields.page_connection = PageConnection::Open;
            assert_eq!(
                engine_commands(subscribe_on("orders", "auto", page.clone(), &cache_production())),
                vec!["SUBSCRIBE orders"]
            );
            let planned = plan_of(subscribe_on("orders", "auto", page, &cache_production()));
            assert!(!planned.steps.iter().any(|step| matches!(step, Step::Engine(step) if step.writes)));
        }

        #[test]
        fn shows_the_user_of_this_connection_may_not_subscribe_to_orders_and_leaves_orders_out_of_subscriptions() {
            let message = recorded_reply("datardo-record-no-channel").text().unwrap().to_owned();
            let names = named(&subscribed(&["orders"]));
            assert_eq!(
                subscribe_error(&names, &message),
                format!("The user of this connection may not subscribe to orders: {message}")
            );
            assert_eq!(page_with_refused(&page_with_added(&page_of(), &names), &names).fields.subscriptions, vec![]);
            let planned = plan_of(subscribe("orders", "auto", open_page()));
            let step = planned.steps.iter().find(|each| matches!(each, Step::Engine(_))).unwrap();
            assert_eq!(step.on_failure(), Some(&OnFailure::GoOn));
        }

        #[test]
        fn shows_a_subscription_dimmed_until_the_server_answers_its_command() {
            let names = named(&subscribed(&["orders"]));
            let added = page_with_added(&page_of(), &names);
            assert!(!added.fields.subscriptions[0].answered);
            assert!(page_with_answered(&added, &names).fields.subscriptions[0].answered);
        }

        #[test]
        fn writes_psubscribe_orders_as_the_log_has_it_pubsub_subscribe_coming_from_the_runner() {
            assert!(step_texts(subscribe("orders:*", "auto", open_page())).contains(&"PSUBSCRIBE orders:*".to_owned()));
        }

        #[test]
        fn refuses_a_text_that_cannot_be_read_with_pubsub_subscribe_invalid_name() {
            assert_eq!(refusal_code(subscribe("\"orders", "auto", open_page())), "pubsub.subscribe/invalid-name");
        }

        #[test]
        fn refuses_on_a_connection_that_is_not_connected_with_pubsub_subscribe_not_connected() {
            let state = pubsub_state_with(vec![page_of()], vec![cache_local()], &["c-cache"]);
            let outcome = plan(
                &pubsub_context("pubsub.subscribe", state, &cache_local()),
                &first_answers(json!({ "names": "orders" })),
            );
            assert_eq!(refusal_code(outcome), "pubsub.subscribe/not-connected");
        }

        #[test]
        fn asks_for_the_channel_or_pattern_and_its_kind_from_go_to_auto_by_default() {
            let context = pubsub_context("pubsub.subscribe", pubsub_state(vec![page_of()]), &cache_local());
            let Ok(Outcome::Ask { question }) = plan(&context, &Answers::new()) else { panic!("a question") };
            let fields: Vec<(String, Option<String>)> = question
                .fields
                .iter()
                .map(|field| match field {
                    Field::Text(field) => (field.key.clone(), field.default.clone()),
                    Field::PickOne(field) => (field.key.clone(), field.default.clone()),
                    Field::PickMany(field) => (field.key.clone(), None),
                })
                .collect();
            assert_eq!(fields, vec![("names".to_owned(), None), ("kind".to_owned(), Some("auto".to_owned()))]);
            let mut answers = Answers::new();
            answers.insert("names".to_owned(), json!("x"));
            answers.insert("kind".to_owned(), json!("pattern"));
            assert_eq!(engine_commands(plan(&context, &answers)), vec!["PSUBSCRIBE x"]);
        }

        #[test]
        fn only_adds_the_names_while_the_page_is_disconnected_pubsub_reconnect_subscribes_to_them_with_the_others() {
            let mut page = page_of();
            page.fields.page_connection = PageConnection::Disconnected;
            assert_eq!(
                step_texts(subscribe("orders", "auto", page)),
                vec!["add orders to the subscriptions of the Pub/Sub page of Cache local"]
            );
        }
    }
}
