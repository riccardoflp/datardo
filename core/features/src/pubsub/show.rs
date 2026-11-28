//! Ported from `src/features/pubsub/show.ts`
//! Feature: pubsub.show
//!
//! The Pub/Sub page of a Redis connection, one page tab per connection: the toolbar, the state on one line with the
//! counts, the lists **Subscriptions** and **Active channels** at the left, and the list of messages. `view` says what
//! the toolbar, the state, the banner and the status line show; the lists are the views of their own cards. `plan` is
//! what **Pub/Sub** of the tree island and Go to start: it opens the tab, connecting the connection first.

use super::keep::empty_kept;
use super::subscribe::{SUBSCRIPTIONS_MOST, name_kind_value};
use super::text;
use super::types::{
    MessageFilter, NameKind, OplogLink, PubSubPage, Subscription, named, named_subscription, opened_page,
    page_connection_of, start_args, subscription_args,
};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;

/// The tab of the Pub/Sub page of a connection.
#[must_use]
pub fn pubsub_tab(connection: &ConnectionId) -> TabShows {
    TabShows::Page {
        connection: connection.clone(),
        title: text::show::TITLE.to_owned(),
        page: "pubsub".to_owned(),
        database: None,
        of: None,
    }
}

/// Whether **Pub/Sub** is offered: the connection is a Redis connection.
#[must_use]
pub fn is_offered(context: &Context, connection: &ConnectionId) -> bool {
    saved_connection(&context.state.connections, connection)
        .is_some_and(|saved| saved.saved.engine == EngineName::Redis)
}

/// What the tab keeps of the page (`tab.restore`): the subscriptions, the kind of the field, the filter, **Events of**
/// and the channel published to last, as text by name. The messages and the pause are not kept.
#[must_use]
pub fn page_choices(page: &PubSubPage) -> JsonObject {
    let subscriptions: Vec<Json> =
        page.fields.subscriptions.iter().map(|each| subscription_args(&named(each))).collect();
    let mut choices = JsonObject::new();
    choices.insert("subscriptions".to_owned(), Json::from(Json::Array(subscriptions).to_string()));
    choices.insert("nameKind".to_owned(), Json::from(name_kind_value(page.fields.name_kind)));
    choices.insert("filter".to_owned(), Json::from(page.fields.filter.text.as_str()));
    if let Some(marked) = &page.fields.filter.subscription {
        choices.insert("filterSubscription".to_owned(), Json::from(subscription_args(marked).to_string()));
    }
    if let Some(events_of) = &page.fields.events_of {
        choices.insert("eventsOf".to_owned(), Json::from(events_of.as_str()));
    }
    if let Some(last) = &page.fields.last_channel {
        choices.insert("lastChannel".to_owned(), Json::from(last.as_str()));
    }
    choices
}

/// What the tab kept, read back; none when it cannot be read: the page starts without it.
fn parsed(text: Option<&str>) -> Option<Json> {
    serde_json::from_str(text?).ok()
}

fn name_kind_of(value: Option<&Json>) -> NameKind {
    match value.and_then(Json::as_str) {
        Some("channel") => NameKind::Channel,
        Some("pattern") => NameKind::Pattern,
        _ => NameKind::Auto,
    }
}

/// The kind of the field and the filter, as the tab kept them or the page asks to keep them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoicesAsked {
    /// The kind beside the field.
    pub name_kind: NameKind,
    /// The filter.
    pub filter: MessageFilter,
}

/// The kind of the field and the filter, from what the tab kept or what the page asks to keep.
#[must_use]
pub fn choices_asked(choices: &JsonObject) -> Option<ChoicesAsked> {
    if !choices.contains_key("nameKind") && !choices.contains_key("filter") {
        return None;
    }
    let kept = choices.get("filterSubscription");
    let marked = match kept {
        Some(Json::String(text)) => named_subscription(parsed(Some(text)).as_ref()),
        other => named_subscription(other),
    };
    let text = choices.get("filter").and_then(Json::as_str).unwrap_or("").to_owned();
    Some(ChoicesAsked {
        name_kind: name_kind_of(choices.get("nameKind")),
        filter: MessageFilter { text, subscription: marked },
    })
}

/// The page of a tab opened or restored, from what the tab kept: its subscriptions, not answered yet; no message; not
/// paused. `link` is that of the MongoDB connection of **Events of**, when it is still linked.
#[must_use]
pub fn restored_page(
    connection: ConnectionId,
    choices: &JsonObject,
    offset_minutes: i64,
    link: Option<&OplogLink>,
) -> PubSubPage {
    let listed = parsed(choices.get("subscriptions").and_then(Json::as_str));
    let subscriptions: Vec<Subscription> = listed
        .as_ref()
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|each| named_subscription(Some(each)))
                .map(|named| Subscription { kind: named.kind, name: named.name, answered: false, received: 0 })
                .take(SUBSCRIPTIONS_MOST)
                .collect()
        })
        .unwrap_or_default();
    let mut page = opened_page(connection, offset_minutes);
    page.fields.subscriptions = subscriptions;
    if let Some(asked) = choices_asked(choices) {
        page.fields.name_kind = asked.name_kind;
        page.fields.filter = asked.filter;
    }
    if link.is_some()
        && let Some(events_of) = choices.get("eventsOf").and_then(Json::as_str)
    {
        page.fields.events_of = Some(ConnectionId::from(events_of));
    }
    if let Some(last) = choices.get("lastChannel").and_then(Json::as_str) {
        page.fields.last_channel = Some(last.to_owned());
    }
    page.kept = datardo_shared::state::pubsub::Kept { link: link.cloned(), ..empty_kept() };
    page
}

/// The fields of `choices` as an object spreads them: an array by its indexes.
fn spread(choices: &Json) -> JsonObject {
    match choices {
        Json::Object(fields) => fields.clone(),
        Json::Array(items) => items.iter().enumerate().map(|(index, item)| (index.to_string(), item.clone())).collect(),
        _ => JsonObject::new(),
    }
}

/// `{ choices }` from the page: the app step that keeps the kind of the field and the filter with the tab.
fn choices_plan(context: &Context, choices: &Json) -> Outcome {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let steps = connection
        .map(|connection| {
            let mut args = JsonObject::new();
            args.insert("connection".to_owned(), Json::from(connection.saved.id.as_str()));
            for (key, value) in spread(choices) {
                args.insert(key, value);
            }
            vec![Step::App(AppStep {
                text: text::show::keep_step(&connection.saved.name),
                on_failure: None,
                group: None,
                action: "pubsub.choices".to_owned(),
                args: Json::Object(args),
            })]
        })
        .unwrap_or_default();
    run(Plan {
        title: text::show::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::show::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// Feature: pubsub.show — opens the Pub/Sub tab of the Redis connection, connecting it first when it is not. The page
/// starts it with `{ choices }` when the kind of the field or the filter changes, so that they are kept with the tab.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(choices) =
        start_args(answers).get("choices").filter(|choices| choices.is_object() || choices.is_array())
    {
        return Ok(choices_plan(context, choices));
    }
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let mut after = Vec::new();
    if let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Redis) {
        let target = Target::Connection { connection: connection.saved.id.clone() };
        if connection_state(&context.state.connections, &connection.saved.id) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": pubsub_tab(&connection.saved.id) })),
        });
    }
    Ok(run(Plan {
        title: text::show::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::show::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pubsub::testing::{
        OFFSET, app_link, bytes, cache_local, local, page_of, plan_of, pubsub_context, pubsub_state, pubsub_state_with,
        step_texts, subscribed_page,
    };
    use crate::pubsub::types::{NamedSubscription, PageConnection, SubscriptionKind};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    fn subscribed(kind: SubscriptionKind, name: &str, received: u64) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received }
    }

    fn orders() -> Subscription {
        subscribed(SubscriptionKind::Channel, "orders", 0)
    }

    fn start_features(after: &[After]) -> Vec<String> {
        after
            .iter()
            .map(|after| match after {
                After::Start { feature, .. } => feature.as_str().to_owned(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    mod pubsub_show {
        use super::*;

        #[test]
        fn opens_one_tab_titled_pub_sub_in_cache_local_s_group_which_tab_open_makes_active_when_it_is_open_already() {
            let planned =
                plan_of(plan(&pubsub_context("pubsub.show", pubsub_state(vec![]), &cache_local()), &Answers::new()));
            assert!(planned.steps.is_empty());
            assert_eq!(
                to_json(&planned.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-cache" },
                    "args": { "shows": to_json(&pubsub_tab(&cache_local().saved.id)) },
                }])
            );
            assert_eq!(
                to_json(&pubsub_tab(&cache_local().saved.id)),
                json!({ "kind": "page", "connection": "c-cache", "page": "pubsub", "title": "Pub/Sub" })
            );
        }

        #[test]
        fn connects_cache_local_first_when_it_is_not_connected() {
            let state = pubsub_state_with(vec![], vec![cache_local()], &["c-cache"]);
            let planned = plan_of(plan(&pubsub_context("pubsub.show", state, &cache_local()), &Answers::new()));
            assert_eq!(start_features(&planned.after), vec!["connection.connect", "tab.open"]);
        }

        #[test]
        fn is_not_offered_with_a_mongodb_connection_current_and_opens_nothing_there() {
            let context = pubsub_context("pubsub.show", pubsub_state(vec![]), &local());
            assert!(!is_offered(&context, &local().saved.id));
            assert!(is_offered(&context, &cache_local().saved.id));
            assert!(plan_of(plan(&context, &Answers::new())).after.is_empty());
        }

        #[test]
        fn sends_neither_subscribe_nor_psubscribe_with_no_subscription() {
            let page = page_of();
            let context = pubsub_context("pubsub.show", pubsub_state(vec![page]), &cache_local());
            assert!(plan_of(plan(&context, &Answers::new())).steps.is_empty());
        }

        #[test]
        fn restores_a_page_with_no_messages_not_paused() {
            let mut restored = page_of();
            restored.fields.subscriptions = vec![orders()];
            assert_eq!(
                (restored.kept.listed.len(), restored.kept.paused, restored.fields.page_connection),
                (0, false, PageConnection::Closed)
            );
        }

        #[test]
        fn keeps_the_subscriptions_the_kind_the_filter_events_of_and_the_last_channel_with_the_tab_not_the_messages() {
            let kept = page_choices(&subscribed_page());
            let subscriptions: Json = serde_json::from_str(kept["subscriptions"].as_str().unwrap()).unwrap();
            assert_eq!(
                subscriptions,
                json!([
                    subscription_args(&NamedSubscription { kind: SubscriptionKind::Channel, name: bytes("orders") }),
                    subscription_args(&NamedSubscription { kind: SubscriptionKind::Pattern, name: bytes("news:*") }),
                ])
            );
            assert_eq!(
                [&kept["nameKind"], &kept["filter"], &kept["eventsOf"], &kept["lastChannel"]],
                [&json!("pattern"), &json!("paid"), &json!("c-local"), &json!("orders")]
            );
            assert!(!Json::Object(kept).to_string().contains("\"a\""));
        }

        #[test]
        fn restores_the_same_subscriptions_not_answered_yet_with_no_message_and_not_paused() {
            let restored =
                restored_page(cache_local().saved.id, &page_choices(&subscribed_page()), OFFSET, Some(&app_link()));
            assert_eq!(
                restored
                    .fields
                    .subscriptions
                    .iter()
                    .map(|each| (each.kind, each.name.as_text().unwrap().to_owned()))
                    .collect::<Vec<_>>(),
                vec![
                    (SubscriptionKind::Channel, "orders".to_owned()),
                    (SubscriptionKind::Pattern, "news:*".to_owned())
                ]
            );
            assert!(restored.fields.subscriptions.iter().all(|each| !each.answered && each.received == 0));
            assert!(restored.kept.listed.is_empty());
            assert!(!restored.kept.paused);
            assert_eq!(restored.kept.link, Some(app_link()));
            assert_eq!(restored.fields.filter.text, "paid");
            assert_eq!(
                restored.fields.filter.subscription.as_ref().map(|each| each.kind),
                Some(SubscriptionKind::Channel)
            );
            assert_eq!(
                (restored.fields.name_kind, restored.fields.events_of.clone(), restored.fields.last_channel.as_deref()),
                (NameKind::Pattern, Some(local().saved.id), Some("orders"))
            );
        }

        #[test]
        fn restores_no_events_of_when_the_mongodb_connection_is_no_longer_linked_and_nothing_from_a_broken_memory() {
            assert_eq!(
                restored_page(cache_local().saved.id, &page_choices(&subscribed_page()), OFFSET, None).fields.events_of,
                None
            );
            let broken = json!({ "subscriptions": "[not json" }).as_object().cloned().unwrap();
            assert!(restored_page(cache_local().saved.id, &broken, OFFSET, None).fields.subscriptions.is_empty());
        }

        #[test]
        fn keeps_the_kind_and_the_filter_the_page_asks_to_keep_with_one_app_step_and_reads_them_back() {
            let state = pubsub_state(vec![subscribed_page()]);
            let choices = json!({ "nameKind": "channel", "filter": "refund", "filterSubscription": { "kind": "pattern", "hex": "6e2a" } });
            let outcome = || {
                plan(
                    &pubsub_context("pubsub.show", state.clone(), &cache_local()),
                    &first_answers(json!({ "choices": choices })),
                )
            };
            assert_eq!(
                step_texts(outcome()),
                vec!["keep the kind and the filter of the Pub/Sub page of Cache local with its tab"]
            );
            let step = to_json(&plan_of(outcome()).steps[0]);
            assert_eq!((&step["kind"], &step["action"]), (&json!("app"), &json!("pubsub.choices")));
            assert_eq!(
                choices_asked(choices.as_object().unwrap()),
                Some(ChoicesAsked {
                    name_kind: NameKind::Channel,
                    filter: MessageFilter {
                        text: "refund".into(),
                        subscription: Some(NamedSubscription { kind: SubscriptionKind::Pattern, name: bytes("n*") }),
                    },
                })
            );
            assert_eq!(choices_asked(&JsonObject::new()), None);
        }
    }
}
