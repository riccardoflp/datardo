//! Ported from `src/features/pubsub/reconnect.ts`
//! Feature: pubsub.reconnect
//!
//! Opens the page's connection again and subscribes again to every channel and pattern of its list, and marks in the
//! list where messages may be missing: Redis keeps nothing of Pub/Sub, so a message published while the page was
//! disconnected is never received. It starts by itself when the page's connection closes while the page has
//! subscriptions, after 1, 2, 4, 8 and 16 seconds, then every 30 seconds, for as long as the saved connection is
//! connected and the tab is open; **Reconnect now** in the banner tries at once.

use super::keep::{messages_after, resumed_kept};
use super::subscribe::{connect_steps, subscribe_steps};
use super::text;
use super::types::{Arrived, Gap, PageConnection, PubSubPage, clock_text, named, page_connection_of, pubsub_page_of};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, Outcome, Plan, Undo, run};
use datardo_shared::state::connections::{connection_state, saved_connection};

/// The waits before the first tries, in seconds; then [`RETRY_EVERY_SECONDS`] (all Datardo's choice).
pub const RETRY_DELAYS_SECONDS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];

/// The wait between tries once the first ones failed, in seconds (Datardo's choice).
pub const RETRY_EVERY_SECONDS: f64 = 30.0;

/// The wait before the try that follows `failed` failed tries, in milliseconds.
#[must_use]
pub fn retry_delay_ms(failed: u64) -> f64 {
    let index = usize::try_from(failed).unwrap_or(usize::MAX);
    RETRY_DELAYS_SECONDS.get(index).copied().unwrap_or(RETRY_EVERY_SECONDS) * 1000.0
}

/// Feature: pubsub.reconnect — the steps that open the page's connection again and subscribe again: `open a
/// connection…`, `HELLO 3 …`, `SUBSCRIBE` with every channel of the list, `PSUBSCRIBE` with every pattern. Nothing is
/// planned when the saved connection is not connected (the user disconnected it) or the page has no subscription.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let page = id.as_ref().and_then(|id| pubsub_page_of(&context.state, id));
    let steps = match (connection, page) {
        (Some(connection), Some(page))
            if connection_state(&context.state.connections, &connection.saved.id) == ConnectionStateName::Connected
                && !page.fields.subscriptions.is_empty() =>
        {
            let names: Vec<_> = page.fields.subscriptions.iter().map(named).collect();
            let mut steps = connect_steps(connection);
            steps.extend(subscribe_steps(connection, &names));
            steps
        }
        _ => vec![],
    };
    Ok(run(Plan {
        title: text::reconnect::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::reconnect::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// The page once its connection closed by itself: disconnected since `at`, the first try in one second, the
/// subscriptions dimmed, and a pause ended with the messages it held in the list.
#[must_use]
pub fn disconnected_page(page: &PubSubPage, at: f64) -> PubSubPage {
    let mut after = page.clone();
    after.fields.retry_error = None;
    after.fields.page_connection = PageConnection::Disconnected;
    after.fields.disconnected_at = Some(page.fields.disconnected_at.unwrap_or(at));
    after.fields.tries = 0;
    after.fields.retry_at = Some(at + retry_delay_ms(0));
    for each in &mut after.fields.subscriptions {
        each.answered = false;
    }
    after.kept = resumed_kept(&page.kept);
    after
}

/// The page once a try failed at `now`: the next try later, and the error shown in the banner.
#[must_use]
pub fn retry_failed_page(page: &PubSubPage, now: f64, error: &str) -> PubSubPage {
    let tries = page.fields.tries + 1;
    let mut after = page.clone();
    after.fields.tries = tries;
    after.fields.retry_at = Some(now + retry_delay_ms(tries));
    after.fields.retry_error = Some(error.to_owned());
    after
}

/// The page once the user disconnected the saved connection: no retry, **■ Not connected** with **Connect**.
#[must_use]
pub fn not_connected_page(page: &PubSubPage, at: f64) -> PubSubPage {
    let mut after = page.clone();
    after.fields.retry_at = None;
    after.fields.retry_error = None;
    after.fields.page_connection = PageConnection::NotConnected;
    after.fields.disconnected_at = Some(page.fields.disconnected_at.unwrap_or(at));
    for each in &mut after.fields.subscriptions {
        each.answered = false;
    }
    after.kept = resumed_kept(&page.kept);
    after
}

/// The page once a try succeeded at `now`: open, the banner gone, and a row that is not a message for the time it was
/// disconnected, kept, copied and exported with the others and counted by the limit.
#[must_use]
pub fn reconnected_page(page: &PubSubPage, now: f64) -> PubSubPage {
    let gap: Vec<Arrived> =
        page.fields.disconnected_at.map(|from| Arrived::Gap { from, to: now }).into_iter().collect();
    let mut after = page.clone();
    after.fields.retry_at = None;
    after.fields.retry_error = None;
    after.fields.disconnected_at = None;
    after.fields.page_connection = PageConnection::Open;
    after.fields.tries = 0;
    after.kept = messages_after(&page.kept, &gap);
    after
}

/// The banner over the list while disconnected, with the error of the last try under its first line.
#[must_use]
pub fn banner_of(page: &PubSubPage) -> Option<Vec<String>> {
    let at = page.fields.disconnected_at.filter(|_| page.fields.page_connection != PageConnection::Open)?;
    let first = text::reconnect::banner(&clock_text(at, page.fields.offset_minutes));
    Some(match &page.fields.retry_error {
        None => vec![first],
        Some(error) => vec![first, error.clone()],
    })
}

/// The row of a gap in words: *Disconnected from 14:05:09 to 14:05:12: messages published in between…*
#[must_use]
pub fn gap_text(gap: &Gap, offset_minutes: i64) -> String {
    text::reconnect::gap(&clock_text(gap.from, offset_minutes), &clock_text(gap.to, offset_minutes))
}

/// The seconds until the next try, as the state counts them down: never below 1.
#[must_use]
pub fn seconds_to_retry(page: &PubSubPage, now: f64) -> Option<f64> {
    page.fields.retry_at.map(|at| ((at - now) / 1000.0).ceil().max(1.0))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::pause::paused_page;
    use crate::pubsub::show::state_text;
    use crate::pubsub::testing::{
        NOW, OFFSET, arrived, bytes, cache_local, cache_production, local, page_of, pubsub_context, pubsub_state_with,
        step_texts,
    };
    use crate::pubsub::types::{Row, Subscription, SubscriptionKind};

    fn subscribed(kind: SubscriptionKind, name: &str) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received: 0 }
    }

    fn listening() -> PubSubPage {
        let mut page = page_of();
        page.fields.page_connection = PageConnection::Open;
        page.fields.subscriptions = vec![
            subscribed(SubscriptionKind::Channel, "orders"),
            subscribed(SubscriptionKind::Channel, "invoices"),
            subscribed(SubscriptionKind::Pattern, "news:*"),
        ];
        page
    }

    fn reconnect(page: PubSubPage, not_connected: &[&str]) -> Vec<String> {
        let state = pubsub_state_with(vec![page], vec![cache_local(), cache_production(), local()], not_connected);
        step_texts(plan(&pubsub_context("pubsub.reconnect", state, &cache_local()), &Answers::new()))
    }

    mod pubsub_reconnect {
        use super::*;

        #[test]
        fn shows_the_banner_with_the_time_the_connection_closed_then_listening_again_with_a_row_disconnected_from_to() {
            let closed = disconnected_page(&listening(), NOW);
            assert_eq!(
                banner_of(&closed),
                Some(vec![
                    "The Pub/Sub connection closed at 18:20:00. Messages published since then are not received: Redis does not keep them."
                        .to_owned()
                ])
            );
            let back = reconnected_page(&closed, NOW + 1500.0);
            assert_eq!(state_text(&back, NOW + 1500.0), "● Listening");
            assert_eq!(banner_of(&back), None);
            let Some(Row::Gap(gap)) = back.kept.listed.first() else { panic!("a gap") };
            assert_eq!(
                gap_text(gap, OFFSET),
                "Disconnected from 18:20:00 to 18:20:01: messages published in between were not received."
            );
        }

        #[test]
        fn subscribes_again_to_every_channel_and_pattern_the_page_had() {
            assert_eq!(
                reconnect(disconnected_page(&listening(), NOW), &[]),
                vec![
                    "open a connection to cache:6379 for Pub/Sub",
                    "HELLO 3 SETNAME datardo-pubsub",
                    "SUBSCRIBE orders invoices",
                    "PSUBSCRIBE news:*",
                ]
            );
        }

        #[test]
        fn tries_1_2_4_8_and_16_seconds_apart_then_every_30_seconds() {
            assert_eq!(
                (0..7).map(retry_delay_ms).collect::<Vec<_>>(),
                vec![1000.0, 2000.0, 4000.0, 8000.0, 16_000.0, 30_000.0, 30_000.0]
            );
            let page = disconnected_page(&listening(), NOW);
            assert_eq!(page.fields.retry_at, Some(NOW + 1000.0));
            let page = retry_failed_page(&page, NOW + 1000.0, "connect ECONNREFUSED 127.0.0.1:6379");
            assert_eq!((page.fields.retry_at, seconds_to_retry(&page, NOW + 1000.0)), (Some(NOW + 3000.0), Some(2.0)));
            assert_eq!(banner_of(&page).unwrap()[1], "connect ECONNREFUSED 127.0.0.1:6379");
        }

        #[test]
        fn never_lists_a_message_published_while_disconnected_the_gap_row_stands_for_it() {
            let back = reconnected_page(&disconnected_page(&listening(), NOW), NOW + 5000.0);
            assert_eq!(back.kept.listed.len(), 1);
            assert!(matches!(back.kept.listed[0], Row::Gap(_)));
        }

        #[test]
        fn makes_no_try_after_connection_disconnect_and_subscribes_again_after_connection_connect() {
            let page = not_connected_page(&listening(), NOW);
            assert_eq!(page.fields.retry_at, None);
            assert_eq!(state_text(&page, NOW), "■ Not connected");
            assert_eq!(reconnect(page.clone(), &["c-cache"]), Vec::<String>::new());
            assert!(reconnect(page, &[]).contains(&"SUBSCRIBE orders invoices".to_owned()));
        }

        #[test]
        fn plans_nothing_for_a_page_with_no_subscription() {
            let mut page = page_of();
            page.fields.page_connection = PageConnection::Open;
            assert_eq!(reconnect(disconnected_page(&page, NOW), &[]), Vec::<String>::new());
        }

        #[test]
        fn ends_a_pause_when_the_connection_closes_the_messages_it_held_listed() {
            let mut held = paused_page(&listening());
            held.kept = messages_after(&held.kept, &[arrived("orders", "x")]);
            let closed = disconnected_page(&held, NOW);
            assert_eq!((closed.kept.paused, closed.kept.listed.len()), (false, 1));
        }

        #[test]
        fn dims_every_subscription_until_the_server_answers_again() {
            assert!(disconnected_page(&listening(), NOW).fields.subscriptions.iter().all(|each| !each.answered));
        }
    }
}
