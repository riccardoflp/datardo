//! Ported from `src/features/pubsub/follow-oplog.ts`
//! Feature: pubsub.follow-oplog
//!
//! Opens the Pub/Sub page of the Redis connection a MongoDB connection is linked to, subscribed to the channels of its
//! redis-oplog events (the channel prefix followed by `*`), and shows each event with its operation, its collection and
//! its document: the writes made in Datardo and those of the Meteor apps, as they reach Redis. Allowed on read-only
//! connections: nothing is written. Started on the Redis page with `'off'`, it turns **Events of** off and keeps the
//! subscription and the messages.

use super::subscribe::{is_subscribed, new_subscription_steps};
use super::text;
use super::types::{
    NamedSubscription, OplogLink, PubSubPage, SubscriptionKind, bytes_of, opened_page, page_connection_of,
    pubsub_page_of, start_args,
};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, args_of, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::target::Target;
use serde_json::json;

/// The pattern of the events of a channel prefix: the prefix with `\` before each `*`, `?`, `[` and `\`, then `*`.
#[must_use]
pub fn events_pattern(prefix: &str) -> String {
    let mut pattern = String::with_capacity(prefix.len() + 1);
    for character in prefix.chars() {
        if matches!(character, '*' | '?' | '[' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('*');
    pattern
}

/// The link a MongoDB connection publishes with (`connection.link-redis`): its channel prefix and its namespaces, from
/// the redis-oplog options saved with it (`prefix`, `namespaces`, as Mongoster keeps them); none with no linked
/// connection.
#[must_use]
pub fn oplog_link_of(connection: &ConnectionView) -> Option<OplogLink> {
    if connection.saved.engine != EngineName::Mongodb || connection.saved.publishes_to.is_none() {
        return None;
    }
    let fields = connection.saved.oplog.as_ref().and_then(Json::as_object);
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    Some(OplogLink {
        prefix: field("prefix").and_then(Json::as_str).unwrap_or("").to_owned(),
        namespaces: field("namespaces")
            .and_then(Json::as_array)
            .map(|items| items.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default(),
    })
}

fn app_step(step_text: String, action: &str, args: Json) -> Step {
    Step::App(AppStep { text: step_text, on_failure: None, group: None, action: action.to_owned(), args })
}

fn follow_plan(title: String, steps: Vec<Step>, after: Vec<After>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::follow::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

/// **Events of › Off**: every message its own row again, on the Pub/Sub page of the Redis connection.
fn off_plan(context: &Context) -> Outcome {
    let id = page_connection_of(context);
    let redis = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let steps = redis
        .map(|redis| {
            vec![app_step(
                text::follow::off_step(&redis.saved.name),
                "pubsub.events-of",
                json!({ "connection": redis.saved.id, "eventsOf": null }),
            )]
        })
        .unwrap_or_default();
    follow_plan(text::follow::OFF_TITLE.to_owned(), steps, vec![])
}

/// Connects the linked connection, then follows again; a second failure is refused (`/not-connected`).
fn connect_first(mongo: &ConnectionView, redis: &ConnectionView) -> Outcome {
    let after = vec![
        After::Start {
            feature: FeatureId::from("connection.connect"),
            target: Target::Connection { connection: redis.saved.id.clone() },
            args: None,
        },
        After::Start {
            feature: FeatureId::from("pubsub.follow-oplog"),
            target: Target::Connection { connection: mongo.saved.id.clone() },
            args: Some(json!({ "connecting": "tried" })),
        },
    ];
    follow_plan(text::follow::title(&mongo.saved.name), vec![], after)
}

fn follow_steps(mongo: &ConnectionView, redis: &ConnectionView, page: &PubSubPage, link: &OplogLink) -> Vec<Step> {
    let pattern = NamedSubscription { kind: SubscriptionKind::Pattern, name: bytes_of(&events_pattern(&link.prefix)) };
    let mut steps = vec![
        app_step(
            text::follow::open_page(&redis.saved.name),
            "pubsub.open-page",
            json!({ "connection": redis.saved.id }),
        ),
        app_step(
            text::follow::show_events(&mongo.saved.name),
            "pubsub.events-of",
            json!({ "connection": redis.saved.id, "eventsOf": mongo.saved.id }),
        ),
    ];
    if !is_subscribed(page, &pattern) {
        steps.extend(new_subscription_steps(redis, page, &[pattern]));
    }
    steps
}

/// Feature: pubsub.follow-oplog — started on the MongoDB connection: the page opened, its events shown, `PSUBSCRIBE`.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if args_of(answers) == &Json::from("off") {
        return Ok(off_plan(context));
    }
    let id = page_connection_of(context);
    let mongo = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let link = mongo.and_then(oplog_link_of);
    let redis = mongo
        .and_then(|mongo| mongo.saved.publishes_to.as_ref())
        .and_then(|redis| saved_connection(&context.state.connections, redis));
    let (Some(mongo), Some(link), Some(redis)) = (mongo, link, redis) else {
        let name = mongo.map_or("", |mongo| mongo.saved.name.as_str());
        return Ok(refuse("pubsub.follow-oplog/no-link", text::follow::no_link(name)));
    };
    if connection_state(&context.state.connections, &redis.saved.id) != ConnectionStateName::Connected {
        return Ok(if start_args(answers).get("connecting").and_then(Json::as_str) == Some("tried") {
            refuse("pubsub.follow-oplog/not-connected", text::follow::not_connected(&redis.saved.name))
        } else {
            connect_first(mongo, redis)
        });
    }
    let page = pubsub_page_of(&context.state, &redis.saved.id)
        .cloned()
        .unwrap_or_else(|| opened_page(redis.saved.id.clone(), 0));
    Ok(follow_plan(text::follow::title(&mongo.saved.name), follow_steps(mongo, redis, &page, &link), vec![]))
}

/// The sentence over the list when the prefix is empty: the pattern `*` receives every message of the connection.
#[must_use]
pub fn no_prefix_notice(mongo: &ConnectionView, redis: &ConnectionView) -> Option<String> {
    oplog_link_of(mongo)
        .filter(|link| link.prefix.is_empty())
        .map(|_| text::show::no_prefix(&mongo.saved.name, &redis.saved.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pubsub::keep::{kept_with_link, messages_after};
    use crate::pubsub::testing::{
        NOW, app_link, arrived, arrived_at, bytes, cache_local, cache_production, changed, kept_with, local, page_of,
        plan_of, pubsub_context, pubsub_state, pubsub_state_with, refusal_code, step_texts,
    };
    use crate::pubsub::types::{Kept, PageConnection, Row, Subscription};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    fn follow_on(mongo: &ConnectionView, pages: Vec<PubSubPage>, answers: &Answers) -> Decided<Outcome> {
        let state = pubsub_state_with(pages, vec![cache_local(), cache_production(), mongo.clone()], &[]);
        plan(&pubsub_context("pubsub.follow-oplog", state, mongo), answers)
    }

    fn follow(mongo: &ConnectionView) -> Decided<Outcome> {
        follow_on(mongo, vec![], &Answers::new())
    }

    /// The rows of the events kept: their operation, collection, document and fields.
    fn rows_of(kept: Kept) -> Vec<Vec<String>> {
        kept.listed
            .iter()
            .filter_map(|row| match row {
                Row::Event(row) => Some(vec![
                    to_json(&row.event.operation).as_str().unwrap_or_default().to_owned(),
                    row.event.collection.clone(),
                    row.event.document.clone(),
                    row.event.fields.as_deref().unwrap_or_default().join(", "),
                ]),
                _ => None,
            })
            .collect()
    }

    mod pubsub_follow_oplog {
        use super::*;

        #[test]
        fn opens_the_pub_sub_tab_of_cache_local_sends_psubscribe_app_and_sets_events_of_to_local() {
            assert_eq!(
                step_texts(follow(&local())),
                vec![
                    "open the Pub/Sub page of Cache local",
                    "show the events of Local",
                    "open a connection to cache:6379 for Pub/Sub",
                    "HELLO 3 SETNAME datardo-pubsub",
                    "add app:* to the subscriptions of the Pub/Sub page of Cache local",
                    "PSUBSCRIBE app:*",
                ]
            );
            let step = to_json(&plan_of(follow(&local())).steps[1]);
            assert_eq!(step["action"], json!("pubsub.events-of"));
            assert_eq!(step["args"], json!({ "connection": "c-cache", "eventsOf": "c-local" }));
        }

        #[test]
        fn adds_one_row_update_orders_abc_qty_for_an_edit_of_qty_of_abc_of_shop_orders() {
            let update = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
            let kept = messages_after(
                &kept_with_link(&kept_with(&[]), Some(&app_link())),
                &[
                    arrived_at("app:orders", update.as_bytes(), NOW, None),
                    arrived_at("app:orders::abc", update.as_bytes(), NOW + 1.0, None),
                ],
            );
            assert_eq!(rows_of(kept), vec![vec!["update", "orders", "\"abc\"", "qty"]]);
        }

        #[test]
        fn adds_a_row_insert_its_collection_and_its_id_for_an_insert_made_by_a_meteor_app() {
            let insert = r#"{"e":"i","d":{"_id":"Xq7Lm","name":"Ada"}}"#;
            let kept =
                messages_after(&kept_with_link(&kept_with(&[]), Some(&app_link())), &[arrived("app:users", insert)]);
            assert_eq!(rows_of(kept)[0][0..3], ["insert".to_owned(), "users".to_owned(), "\"Xq7Lm\"".to_owned()]);
        }

        #[test]
        fn sends_psubscribe_app_once_when_following_twice() {
            let mut page = page_of();
            page.fields.page_connection = PageConnection::Open;
            page.fields.subscriptions = vec![Subscription {
                kind: SubscriptionKind::Pattern,
                name: bytes("app:*"),
                answered: true,
                received: 0,
            }];
            assert_eq!(
                step_texts(follow_on(&local(), vec![page], &Answers::new())),
                vec!["open the Pub/Sub page of Cache local", "show the events of Local"]
            );
        }

        #[test]
        fn escapes_the_prefix_shop_1_as_psubscribe_shop_1_which_shopx1_orders_does_not_match() {
            assert_eq!(events_pattern("shop*1:"), "shop\\*1:*");
            assert_eq!(events_pattern("a?[b\\"), "a\\?\\[b\\\\*");
            let shop = changed(&local(), json!({ "oplog": { "prefix": "shop*1:", "namespaces": [] } }));
            assert!(step_texts(follow(&shop)).contains(&"PSUBSCRIBE \"shop\\\\*1:*\"".to_owned()));
        }

        #[test]
        fn sends_psubscribe_with_an_empty_prefix_and_the_page_shows_the_sentence_about_the_prefix() {
            let bare = changed(&local(), json!({ "oplog": { "prefix": "", "namespaces": [] } }));
            assert!(step_texts(follow(&bare)).contains(&"PSUBSCRIBE *".to_owned()));
            assert_eq!(
                no_prefix_notice(&bare, &cache_local()).as_deref(),
                Some(
                    "Local has no channel prefix: the pattern * receives every message of Cache local, not only the events of redis-oplog."
                )
            );
            assert_eq!(no_prefix_notice(&local(), &cache_local()), None);
        }

        #[test]
        fn refuses_with_pubsub_follow_oplog_no_link_on_a_mongodb_connection_with_no_linked_connection() {
            let unlinked = changed(&local(), json!({ "publishesTo": null, "id": "c-alone", "name": "Alone" }));
            assert_eq!(oplog_link_of(&unlinked), None);
            assert_eq!(refusal_code(follow(&unlinked)), "pubsub.follow-oplog/no-link");
        }

        #[test]
        fn turns_events_of_off_with_off_keeping_the_subscription_and_the_messages() {
            let context = pubsub_context("pubsub.follow-oplog", pubsub_state(vec![page_of()]), &cache_local());
            assert_eq!(
                to_json(&plan_of(plan(&context, &first_answers(json!("off")))).steps),
                json!([{
                    "kind": "app",
                    "text": "show every message as its own row on the Pub/Sub page of Cache local",
                    "action": "pubsub.events-of",
                    "args": { "connection": "c-cache", "eventsOf": null },
                }])
            );
        }

        #[test]
        fn opens_the_page_and_lists_the_events_with_both_connections_read_only() {
            let read_only_local = changed(&local(), json!({ "readOnly": true, "publishesTo": "c-production" }));
            let planned = plan_of(follow(&read_only_local));
            assert!(!planned.steps.iter().any(|step| matches!(step, Step::Engine(step) if step.writes)));
            assert!(step_texts(follow(&read_only_local)).contains(&"PSUBSCRIBE app:*".to_owned()));
        }

        #[test]
        fn connects_cache_local_first_then_refuses_with_pubsub_follow_oplog_not_connected_when_it_still_is_not() {
            let state = || pubsub_state_with(vec![], vec![cache_local(), local()], &["c-cache"]);
            let first = plan_of(plan(&pubsub_context("pubsub.follow-oplog", state(), &local()), &Answers::new()));
            assert_eq!(
                first
                    .after
                    .iter()
                    .map(|after| match after {
                        After::Start { feature, .. } => feature.as_str().to_owned(),
                        other => panic!("{other:?}"),
                    })
                    .collect::<Vec<_>>(),
                vec!["connection.connect", "pubsub.follow-oplog"]
            );
            assert_eq!(
                refusal_code(plan(
                    &pubsub_context("pubsub.follow-oplog", state(), &local()),
                    &first_answers(json!({ "connecting": "tried" }))
                )),
                "pubsub.follow-oplog/not-connected"
            );
        }
    }
}
