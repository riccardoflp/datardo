//! Ported from `src/features/pubsub/subscriptions.ts`
//! Feature: pubsub.subscriptions
//!
//! The list **Subscriptions** at the left of the Pub/Sub page: the channels and the patterns the page is subscribed
//! to, in the order they were made, each with a mark for its kind, the number of messages received through it since
//! it was made, and `✕`. A subscription whose command the server has not answered yet is dimmed, *Subscribing…*

use super::types::{Delivered, Subscription, is_through, named};
use datardo_shared::json::Json;
use serde::Serialize;

/// An entry of a context menu, with the feature it starts, or the text it copies.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct MenuEntry {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// Its identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// The arguments of the feature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Json>,
    /// The text **Copy name** puts in the clipboard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copies: Option<String>,
    /// Why it is disabled, as its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<String>,
}

impl MenuEntry {}

/// The subscriptions once messages arrived: each counts those that came through it.
#[must_use]
pub fn subscriptions_after<T: Delivered>(subscriptions: &[Subscription], arrived: &[T]) -> Vec<Subscription> {
    subscriptions
        .iter()
        .map(|each| {
            let through = named(each);
            let more = arrived.iter().filter(|message| is_through(*message, &through)).count() as u64;
            Subscription { received: each.received + more, ..each.clone() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pubsub::clear::cleared_page;
    use crate::pubsub::testing::{NOW, arrival, bytes, page_of};
    use crate::pubsub::types::SubscriptionKind;

    fn subscribed(kind: SubscriptionKind, name: &str) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received: 0 }
    }

    fn orders() -> Subscription {
        subscribed(SubscriptionKind::Channel, "orders")
    }

    fn news() -> Subscription {
        subscribed(SubscriptionKind::Pattern, "news:*")
    }

    mod pubsub_subscriptions {
        use super::*;

        #[test]
        fn counts_3_for_three_messages_of_orders_and_0_again_after_pubsub_clear() {
            let messages: Vec<_> =
                ["a", "b", "c"].iter().map(|each| arrival("orders", each.as_bytes(), NOW, None)).collect();
            let after = subscriptions_after(&[orders(), news()], &messages);
            assert_eq!(after.iter().map(|each| each.received).collect::<Vec<_>>(), vec![3, 0]);
            let mut page = page_of();
            page.fields.subscriptions = after;
            let cleared = cleared_page(&page);
            assert_eq!(cleared.fields.subscriptions.iter().map(|each| each.received).collect::<Vec<_>>(), vec![0, 0]);
        }
    }
}
