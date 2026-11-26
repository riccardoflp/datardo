//! Ported from `src/features/pubsub/unsubscribe.ts`
//! Feature: pubsub.unsubscribe
//!
//! Stops receiving the messages of one channel or pattern, or of all of them. The subscription leaves the list at once
//! (the app step `pubsub.remove`) and its messages stay in the list of messages; `UNSUBSCRIBE` or `PUNSUBSCRIBE` is
//! sent only while the page's connection is open, so that a subscription removed while disconnected is not subscribed
//! again when the connection comes back. With none left, the page's connection is closed.

use super::subscribe::names_text;
use super::text;
use super::types::{
    NamedSubscription, PageConnection, PubSubPage, SubscriptionKind, named, named_subscription, page_connection_of,
    pubsub_client, pubsub_page_of, start_args, subscription_args,
};
use crate::runner::step_text::command_line;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, RedisRequest};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, EngineStep, NO_DANGER, Outcome, Plan, Step, Undo, args_of, run,
};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

fn is_one(kind: SubscriptionKind, name: &Bytes, of: &[NamedSubscription]) -> bool {
    of.iter().any(|one| one.kind == kind && &one.name == name)
}

fn command_step(connection: &ConnectionView, name: &str, names: &[&NamedSubscription]) -> Step {
    let mut command = vec![Bytes::from_text(name)];
    command.extend(names.iter().map(|each| each.name.clone()));
    Step::Engine(EngineStep {
        text: command_line(&command),
        on_failure: None,
        group: None,
        connection: pubsub_client(&connection.saved.id),
        request: EngineRequest::Redis(RedisRequest { database: 0, command, time_limit_ms: None }),
        writes: false,
    })
}

/// `UNSUBSCRIBE` with the channels, then `PUNSUBSCRIBE` with the patterns, each left out when it has none.
fn unsubscribe_steps(connection: &ConnectionView, names: &[NamedSubscription]) -> Vec<Step> {
    let channels: Vec<&NamedSubscription> =
        names.iter().filter(|each| each.kind == SubscriptionKind::Channel).collect();
    let patterns: Vec<&NamedSubscription> =
        names.iter().filter(|each| each.kind == SubscriptionKind::Pattern).collect();
    let mut steps = Vec::new();
    if !channels.is_empty() {
        steps.push(command_step(connection, "UNSUBSCRIBE", &channels));
    }
    if !patterns.is_empty() {
        steps.push(command_step(connection, "PUNSUBSCRIBE", &patterns));
    }
    steps
}

fn remove_step(connection: &ConnectionView, names: &[NamedSubscription]) -> AppStep {
    AppStep {
        text: text::unsubscribe::remove(&names_text(names.iter().map(|each| &each.name)), &connection.saved.name),
        on_failure: None,
        group: None,
        action: "pubsub.remove".to_owned(),
        args: json!({
            "connection": connection.saved.id,
            "subscriptions": names.iter().map(subscription_args).collect::<Vec<_>>(),
        }),
    }
}

/// The app step that closes the page's connection.
#[must_use]
pub fn close_step(connection: &ConnectionView) -> AppStep {
    AppStep {
        text: text::unsubscribe::close(&connection.saved.name),
        on_failure: None,
        group: None,
        action: "pubsub.close".to_owned(),
        args: json!({ "connection": connection.saved.id }),
    }
}

/// The steps that remove the subscriptions named from the page.
#[must_use]
pub fn unsubscribe_steps_of(connection: &ConnectionView, page: &PubSubPage, names: &[NamedSubscription]) -> Vec<Step> {
    if names.is_empty() {
        return vec![];
    }
    let sending = matches!(page.fields.page_connection, PageConnection::Open | PageConnection::Connecting);
    let left = page.fields.subscriptions.iter().filter(|each| !is_one(each.kind, &each.name, names)).count();
    let mut steps = vec![Step::App(remove_step(connection, names))];
    if sending {
        steps.extend(unsubscribe_steps(connection, names));
    }
    if left == 0 && page.fields.page_connection != PageConnection::Closed {
        steps.push(Step::App(close_step(connection)));
    }
    steps
}

/// The subscriptions an intent names: `'all'` (the command `pubsub.unsubscribe:all`), or `{ kind, hex }`.
fn named_of(page: &PubSubPage, answers: &Answers) -> Vec<NamedSubscription> {
    if args_of(answers) == &Json::from("all") {
        return page.fields.subscriptions.iter().map(named).collect();
    }
    let Some(chosen) = named_subscription(Some(&Json::Object(start_args(answers)))) else {
        return vec![];
    };
    page.fields
        .subscriptions
        .iter()
        .filter(|each| is_one(each.kind, &each.name, std::slice::from_ref(&chosen)))
        .map(named)
        .collect()
}

/// Feature: pubsub.unsubscribe — `{ kind, hex }`, or `'all'`: the steps that end those subscriptions.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let page = id.as_ref().and_then(|id| pubsub_page_of(&context.state, id));
    let (names, steps) = match (connection, page) {
        (Some(connection), Some(page)) => {
            let names = named_of(page, answers);
            let steps = unsubscribe_steps_of(connection, page, &names);
            (names, steps)
        }
        _ => (vec![], vec![]),
    };
    let title = if args_of(answers) == &Json::from("all") {
        text::unsubscribe::ALL.to_owned()
    } else {
        text::unsubscribe::title(&names_text(names.iter().map(|each| &each.name)))
    };
    Ok(run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::unsubscribe::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// The page once `pubsub.remove` ran: the subscriptions gone; the messages they brought stay, held ones too.
#[must_use]
pub fn page_without(page: &PubSubPage, names: &[NamedSubscription]) -> PubSubPage {
    let mut after = page.clone();
    after.fields.subscriptions.retain(|each| !is_one(each.kind, &each.name, names));
    after
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::keep::messages_after;
    use crate::pubsub::reconnect;
    use crate::pubsub::testing::{
        arrived, bytes, cache_local, kept_with, page_of, pubsub_context, pubsub_state, step_texts,
    };
    use crate::pubsub::types::{Kept, Subscription, hex_of};
    use datardo_shared::feature::first_answers;

    fn subscribed(kind: SubscriptionKind, name: &str) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received: 0 }
    }

    fn orders() -> Subscription {
        subscribed(SubscriptionKind::Channel, "orders")
    }

    fn orders_pattern() -> Subscription {
        subscribed(SubscriptionKind::Pattern, "orders:*")
    }

    fn page(connection: PageConnection, subscriptions: Vec<Subscription>) -> PubSubPage {
        let mut page = page_of();
        page.fields.page_connection = connection;
        page.fields.subscriptions = subscriptions;
        page
    }

    fn unsubscribe(page: PubSubPage, answers: &Answers) -> Vec<String> {
        step_texts(plan(&pubsub_context("pubsub.unsubscribe", pubsub_state(vec![page]), &cache_local()), answers))
    }

    fn remove(subscription: &Subscription) -> Answers {
        first_answers(json!({ "kind": subscription.kind, "hex": hex_of(subscription.name.as_slice()) }))
    }

    mod pubsub_unsubscribe {
        use super::*;

        #[test]
        fn sends_unsubscribe_orders_for_on_the_channel_orders_and_keeps_the_messages_of_orders_already_listed() {
            let mut listed = page(PageConnection::Open, vec![orders(), orders_pattern()]);
            listed.kept = kept_with(&[arrived("orders", "hello")]);
            assert_eq!(
                unsubscribe(listed.clone(), &remove(&orders())),
                vec!["remove orders from the subscriptions of the Pub/Sub page of Cache local", "UNSUBSCRIBE orders"]
            );
            let after = page_without(&listed, &[named(&orders())]);
            assert_eq!(after.fields.subscriptions, vec![orders_pattern()]);
            assert_eq!(after.kept.listed.len(), 1);
        }

        #[test]
        fn sends_punsubscribe_orders_for_on_the_pattern_orders() {
            let both = page(PageConnection::Open, vec![orders(), orders_pattern()]);
            assert!(unsubscribe(both, &remove(&orders_pattern())).contains(&"PUNSUBSCRIBE orders:*".to_owned()));
        }

        #[test]
        fn sends_unsubscribe_a_b_and_punsubscribe_c_for_unsubscribe_from_all_then_closes_the_page_s_connection() {
            let three = page(
                PageConnection::Open,
                vec![
                    subscribed(SubscriptionKind::Channel, "a"),
                    subscribed(SubscriptionKind::Channel, "b"),
                    subscribed(SubscriptionKind::Pattern, "c:*"),
                ],
            );
            assert_eq!(
                unsubscribe(three, &first_answers(json!("all"))),
                vec![
                    "remove a, b and c:* from the subscriptions of the Pub/Sub page of Cache local",
                    "UNSUBSCRIBE a b",
                    "PUNSUBSCRIBE c:*",
                    "close the Pub/Sub connection to Cache local",
                ]
            );
        }

        #[test]
        fn removes_a_subscription_while_disconnected_and_sends_nothing_it_is_not_subscribed_again_when_the_connection_comes_back()
         {
            let disconnected = page(PageConnection::Disconnected, vec![orders(), orders_pattern()]);
            assert_eq!(
                unsubscribe(disconnected.clone(), &remove(&orders())),
                vec!["remove orders from the subscriptions of the Pub/Sub page of Cache local"]
            );
            let after = page_without(&disconnected, &[named(&orders())]);
            let steps = step_texts(reconnect::plan(
                &pubsub_context("pubsub.reconnect", pubsub_state(vec![after]), &cache_local()),
                &Answers::new(),
            ));
            assert!(steps.contains(&"PSUBSCRIBE orders:*".to_owned()));
            assert!(!steps.iter().any(|each| each.starts_with("SUBSCRIBE")));
        }

        #[test]
        fn keeps_the_messages_held_for_a_subscription_removed_while_paused() {
            let mut paused = page(PageConnection::Open, vec![orders()]);
            paused.kept = Kept { paused: true, ..kept_with(&[]) };
            paused.kept = messages_after(&paused.kept, &[arrived("orders", "held")]);
            assert_eq!(page_without(&paused, &[named(&orders())]).kept.held.len(), 1);
        }

        #[test]
        fn plans_nothing_when_the_page_has_no_such_subscription() {
            assert_eq!(unsubscribe(page(PageConnection::Open, vec![]), &remove(&orders())), Vec::<String>::new());
        }
    }
}
