//! What the unit tests of the Pub/Sub area build their inputs from (`test/unit/pubsub/context.ts`): the Redis
//! connections Cache local (allows writes) and Cache production (read-only), the MongoDB connection Local linked to
//! Cache local with the channel prefix `app:` and the namespace `tenant1`, Pub/Sub pages, messages, and the replies and
//! messages recorded from Redis 7.4.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::keep::{empty_kept, messages_after};
use super::types::{Arrival, Arrived, Kept, OplogLink, PubSubPage, opened_page};
use crate::console::testing::{
    mongo_connection, recorded_reply as recorded_console_reply, redis_connection, state_with,
};
use datardo_shared::connection::{ConnectionStateName, ConnectionView, ServerInfo};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, Outcome, Plan, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::LiveConnection;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

const REPLIES: &str = include_str!("../../tests/fixtures/pubsub/redis-7.4-pubsub-replies.json");
const MESSAGES: &str = include_str!("../../tests/fixtures/pubsub/redis-7.4-pubsub-messages.json");

/// Cache local, which allows writes.
pub(crate) fn cache_local() -> ConnectionView {
    redis_connection(json!({}))
}

/// Cache production, which is read-only.
pub(crate) fn cache_production() -> ConnectionView {
    redis_connection(json!({ "id": "c-production", "name": "Cache production", "readOnly": true }))
}

/// Local, a MongoDB connection linked to Cache local with the channel prefix `app:` and the namespace `tenant1`.
pub(crate) fn local() -> ConnectionView {
    mongo_connection(json!({ "publishesTo": "c-cache", "oplog": { "prefix": "app:", "namespaces": ["tenant1"] } }))
}

/// A connection changed by `overrides`, fields of the JSON of a `ConnectionView` (`null` removes one).
pub(crate) fn changed(connection: &ConnectionView, overrides: Json) -> ConnectionView {
    let mut view = serde_json::to_value(connection).expect("a connection view");
    if let (Some(view), Some(overrides)) = (view.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            if value.is_null() {
                view.remove(key);
            } else {
                view.insert(key.clone(), value.clone());
            }
        }
    }
    serde_json::from_value(view).expect("a connection view")
}

/// The link of Local.
pub(crate) fn app_link() -> OplogLink {
    OplogLink { prefix: "app:".into(), namespaces: vec!["tenant1".into()] }
}

/// The test's time: 2025-11-17 17:20:00 UTC.
pub(crate) const NOW: f64 = 1_763_400_000_000.0;

/// The time zone of the tests: one hour east of UTC, so that `NOW` is 18:20:00 on the computer's clock.
pub(crate) const OFFSET: i64 = 60;

/// Text as bytes.
pub(crate) fn bytes(text: &str) -> Bytes {
    Bytes::from_text(text)
}

/// A page of Cache local just opened.
pub(crate) fn page_of() -> PubSubPage {
    page_on(&cache_local())
}

/// A page of a connection just opened.
pub(crate) fn page_on(connection: &ConnectionView) -> PubSubPage {
    opened_page(connection.saved.id.clone(), OFFSET)
}

/// A page of Cache local, open, listening to the channel `orders` (`listening` of `operations.test.ts`).
pub(crate) fn listening_to_orders() -> PubSubPage {
    let mut page = page_of();
    page.fields.page_connection = super::types::PageConnection::Open;
    page.fields.subscriptions = vec![super::types::Subscription {
        kind: super::types::SubscriptionKind::Channel,
        name: bytes("orders"),
        answered: true,
        received: 0,
    }];
    page
}

/// The page `subscribed` of `restore.test.ts`: `orders` and `news:*`, the kind Pattern, the filter `paid` on
/// `orders`, **Events of** Local, the last channel `orders`, and two messages.
pub(crate) fn subscribed_page() -> PubSubPage {
    use super::types::{MessageFilter, NameKind, NamedSubscription, Subscription, SubscriptionKind};
    let mut page = page_of();
    page.fields.subscriptions = vec![
        Subscription { kind: SubscriptionKind::Channel, name: bytes("orders"), answered: true, received: 3 },
        Subscription { kind: SubscriptionKind::Pattern, name: bytes("news:*"), answered: true, received: 0 },
    ];
    page.fields.name_kind = NameKind::Pattern;
    page.fields.filter = MessageFilter {
        text: "paid".into(),
        subscription: Some(NamedSubscription { kind: SubscriptionKind::Channel, name: bytes("orders") }),
    };
    page.fields.events_of = Some(local().saved.id);
    page.fields.last_channel = Some("orders".into());
    page.kept = kept_with(&[arrived("orders", "a"), arrived("orders", "b")]);
    page
}

/// The page once `count` messages arrived on `orders`, from `at`, 1 ms apart.
pub(crate) fn with_arrived(page: &PubSubPage, count: usize, at: f64) -> PubSubPage {
    let messages: Vec<Arrived> = (0..count)
        .map(|index| Arrived::Message(arrival("orders", format!("m{index}").as_bytes(), at + index as f64, None)))
        .collect();
    PubSubPage { kept: messages_after(&page.kept, &messages), fields: page.fields.clone() }
}

/// The app's state with Cache local, Cache production and Local connected, and these pages.
pub(crate) fn pubsub_state(pages: Vec<PubSubPage>) -> AppState {
    pubsub_state_with(pages, vec![cache_local(), cache_production(), local()], &[])
}

/// The app's state with the connections connected but those `not_connected`, and these pages.
pub(crate) fn pubsub_state_with(
    pages: Vec<PubSubPage>,
    saved: Vec<ConnectionView>,
    not_connected: &[&str],
) -> AppState {
    let server: ServerInfo = serde_json::from_value(
        json!({ "engine": "redis", "product": "Redis", "version": "7.4.1", "redisVersion": "7.4.1" }),
    )
    .expect("a server");
    let live = saved
        .iter()
        .filter(|each| !not_connected.contains(&each.saved.id.as_str()))
        .map(|each| {
            let redis = each.saved.engine == datardo_shared::engine_request::EngineName::Redis;
            (
                each.saved.id.as_str().to_owned(),
                LiveConnection {
                    state: ConnectionStateName::Connected,
                    reason: None,
                    server: redis.then(|| server.clone()),
                    latency_ms: None,
                },
            )
        })
        .collect();
    let mut state = state_with(saved, &[]);
    state.connections.live = live;
    state.pubsub_pages = pages.into_iter().map(|each| (each.fields.connection.as_str().to_owned(), each)).collect();
    state
}

/// A context of a feature of the area started on a connection.
pub(crate) fn pubsub_context(feature: &str, state: AppState, connection: &ConnectionView) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: NOW,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target: Target::Connection { connection: connection.saved.id.clone() },
        state: Arc::new(state),
    }
}

/// The plan of an outcome, or the test fails.
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}

/// The texts of the steps of an outcome's plan, as the Log writes them.
pub(crate) fn step_texts(outcome: Decided<Outcome>) -> Vec<String> {
    plan_of(outcome).steps.iter().map(|step| step.text().to_owned()).collect()
}

/// The code of a refusal, or the test fails.
pub(crate) fn refusal_code(outcome: Decided<Outcome>) -> String {
    match outcome {
        Ok(Outcome::Refuse { code, .. }) => code.as_str().to_owned(),
        other => panic!("Expected a refusal, got {other:?}"),
    }
}

/// A message that arrived on `channel`, at `received_at`, maybe through a pattern.
pub(crate) fn arrival(channel: &str, message: &[u8], received_at: f64, pattern: Option<&str>) -> Arrival {
    Arrival { received_at, channel: bytes(channel), pattern: pattern.map(bytes), message: Bytes(message.to_vec()) }
}

/// A message of text that arrived on `channel` at `NOW`.
pub(crate) fn arrived(channel: &str, message: &str) -> Arrived {
    Arrived::Message(arrival(channel, message.as_bytes(), NOW, None))
}

/// A message that arrived on `channel`, at `received_at`, maybe through a pattern.
pub(crate) fn arrived_at(channel: &str, message: &[u8], received_at: f64, pattern: Option<&str>) -> Arrived {
    Arrived::Message(arrival(channel, message, received_at, pattern))
}

/// The list after these messages arrived, from an empty one.
pub(crate) fn kept_with(messages: &[Arrived]) -> Kept {
    messages_after(&empty_kept(), messages)
}

/// The messages a subscriber of `datardo-record:*` received from Redis 7.4 (`test/integration/pubsub`).
pub(crate) fn recorded_messages(received_at: f64) -> Vec<Arrival> {
    let records: Vec<Json> = serde_json::from_str(MESSAGES).expect("recorded messages");
    records
        .iter()
        .enumerate()
        .map(|(index, each)| {
            let message = match &each["message"] {
                Json::String(text) => text.as_bytes().to_vec(),
                other => {
                    let hex = other["$hex"].as_str().expect("hex");
                    super::types::bytes_of_hex(hex).expect("hex").0
                }
            };
            arrival(
                each["channel"].as_str().expect("a channel"),
                &message,
                received_at + index as f64,
                each["pattern"].as_str(),
            )
        })
        .collect()
}

/// A reply recorded from Redis 7.4 (`redis-7.4-pubsub-replies`), its part named `part`.
pub(crate) fn recorded_reply(part: &str) -> RedisReply {
    recorded_console_reply(REPLIES, Some(part))
}
