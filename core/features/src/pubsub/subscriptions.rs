//! Ported from `src/features/pubsub/subscriptions.ts`
//! Feature: pubsub.subscriptions
//!
//! The list **Subscriptions** at the left of the Pub/Sub page: the channels and the patterns the page is subscribed
//! to, in the order they were made, each with a mark for its kind, the number of messages received through it since
//! it was made, and `✕`. A subscription whose command the server has not answered yet is dimmed, *Subscribing…*

use super::text;
use super::types::{Delivered, Subscription, SubscriptionKind, is_through, name_text, named, subscription_args};
use datardo_shared::json::Json;
use serde::Serialize;
use serde_json::json;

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

impl MenuEntry {
    /// An entry that starts a feature.
    #[must_use]
    pub fn starts(label: &str, feature: &str, element: Option<&str>, args: Option<Json>) -> Self {
        Self {
            label: label.to_owned(),
            feature: Some(feature.to_owned()),
            element: element.map(str::to_owned),
            args,
            copies: None,
            disabled: None,
        }
    }
}

/// One item of the list.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SubscriptionItem {
    /// Its kind.
    pub kind: SubscriptionKind,
    /// **channel** or **pattern**, also said by its tooltip.
    pub mark: String,
    /// Its name.
    pub name: String,
    /// The messages received through it.
    pub received: u64,
    /// *Subscribing…*, while the server has not answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribing: Option<String>,
    /// `✕`.
    pub remove: MenuEntry,
    /// Its context menu.
    pub menu: Vec<MenuEntry>,
}

/// What the list shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsView {
    /// **Subscriptions**.
    pub header: String,
    /// How many.
    pub count: usize,
    /// **Unsubscribe from all**, with two or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsubscribe_all: Option<MenuEntry>,
    /// The items.
    pub items: Vec<SubscriptionItem>,
    /// *No subscriptions.*
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// What the list is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct SubscriptionsInput<'a> {
    /// The subscriptions.
    pub subscriptions: &'a [Subscription],
    /// The tooltip of **Publish to this channel…** on a read-only connection.
    pub read_only: Option<String>,
}

fn menu_of(subscription: &Subscription, read_only: Option<&String>) -> Vec<MenuEntry> {
    let args = subscription_args(&named(subscription));
    let name = name_text(subscription.name.as_slice());
    let publish = MenuEntry {
        disabled: read_only.cloned(),
        ..MenuEntry::starts(
            text::subscriptions::PUBLISH_TO,
            "pubsub.publish",
            Some("pubsub.publish@item-menu"),
            Some(json!({ "channel": name })),
        )
    };
    let mut menu = vec![MenuEntry::starts(
        text::subscriptions::SHOW_ONLY,
        "pubsub.filter",
        None,
        Some(json!({ "subscription": args })),
    )];
    if subscription.kind == SubscriptionKind::Channel {
        menu.push(publish);
    }
    menu.push(MenuEntry {
        label: text::subscriptions::COPY_NAME.to_owned(),
        copies: Some(name),
        ..MenuEntry::default()
    });
    menu.push(MenuEntry::starts(
        text::subscriptions::UNSUBSCRIBE,
        "pubsub.unsubscribe",
        Some("pubsub.unsubscribe@item-menu"),
        Some(args),
    ));
    menu
}

fn item_of(subscription: &Subscription, read_only: Option<&String>) -> SubscriptionItem {
    SubscriptionItem {
        kind: subscription.kind,
        mark: match subscription.kind {
            SubscriptionKind::Channel => text::subscriptions::kinds::CHANNEL,
            SubscriptionKind::Pattern => text::subscriptions::kinds::PATTERN,
        }
        .to_owned(),
        name: name_text(subscription.name.as_slice()),
        received: subscription.received,
        subscribing: (!subscription.answered).then(|| text::subscriptions::SUBSCRIBING.to_owned()),
        remove: MenuEntry::starts(
            text::subscriptions::UNSUBSCRIBE,
            "pubsub.unsubscribe",
            Some("pubsub.unsubscribe@list"),
            Some(subscription_args(&named(subscription))),
        ),
        menu: menu_of(subscription, read_only),
    }
}

/// Feature: pubsub.subscriptions — what the list **Subscriptions** shows.
#[must_use]
pub fn view(input: &SubscriptionsInput<'_>) -> SubscriptionsView {
    let count = input.subscriptions.len();
    SubscriptionsView {
        header: text::subscriptions::HEADER.to_owned(),
        count,
        unsubscribe_all: (count >= 2).then(|| {
            MenuEntry::starts(
                text::subscriptions::UNSUBSCRIBE_ALL,
                "pubsub.unsubscribe",
                Some("pubsub.unsubscribe@list"),
                Some(json!("all")),
            )
        }),
        items: input.subscriptions.iter().map(|each| item_of(each, input.read_only.as_ref())).collect(),
        empty: (count == 0).then(|| text::subscriptions::NONE.to_owned()),
    }
}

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
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::clear::cleared_page;
    use crate::pubsub::testing::{NOW, arrival, bytes, page_of};

    fn subscribed(kind: SubscriptionKind, name: &str) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received: 0 }
    }

    fn orders() -> Subscription {
        subscribed(SubscriptionKind::Channel, "orders")
    }

    fn news() -> Subscription {
        subscribed(SubscriptionKind::Pattern, "news:*")
    }

    fn of(subscriptions: &[Subscription]) -> SubscriptionsView {
        view(&SubscriptionsInput { subscriptions, read_only: None })
    }

    mod pubsub_subscriptions {
        use super::*;

        #[test]
        fn lists_orders_then_news_marked_channel_then_pattern() {
            let shown = of(&[orders(), news()]);
            assert_eq!(
                shown.items.iter().map(|each| (each.name.as_str(), each.mark.as_str())).collect::<Vec<_>>(),
                vec![("orders", "channel"), ("news:*", "pattern")]
            );
            assert_eq!(shown.unsubscribe_all.and_then(|all| all.args), Some(json!("all")));
        }

        #[test]
        fn counts_3_for_three_messages_of_orders_and_0_again_after_pubsub_clear() {
            let messages: Vec<_> =
                ["a", "b", "c"].iter().map(|each| arrival("orders", each.as_bytes(), NOW, None)).collect();
            let after = subscriptions_after(&[orders(), news()], &messages);
            assert_eq!(of(&after).items.iter().map(|each| each.received).collect::<Vec<_>>(), vec![3, 0]);
            let mut page = page_of();
            page.fields.subscriptions = after;
            let cleared = cleared_page(&page);
            assert_eq!(cleared.fields.subscriptions.iter().map(|each| each.received).collect::<Vec<_>>(), vec![0, 0]);
        }

        #[test]
        fn shows_a_subscription_not_answered_yet_as_subscribing() {
            let shown = of(&[Subscription { answered: false, ..orders() }]);
            assert_eq!(shown.items[0].subscribing.as_deref(), Some("Subscribing…"));
        }

        #[test]
        fn has_no_publish_to_this_channel_in_the_menu_of_a_pattern() {
            let shown = of(&[orders(), news()]);
            let labels =
                |index: usize| shown.items[index].menu.iter().map(|each| each.label.clone()).collect::<Vec<_>>();
            assert!(labels(0).contains(&"Publish to this channel…".to_owned()));
            assert!(!labels(1).contains(&"Publish to this channel…".to_owned()));
        }

        #[test]
        fn shows_no_subscriptions_with_no_subscription() {
            assert_eq!(of(&[]).empty.as_deref(), Some("No subscriptions."));
        }
    }
}
