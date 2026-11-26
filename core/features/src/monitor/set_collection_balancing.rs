//! Ported from `src/features/monitor/set-collection-balancing.ts`
//! Feature: monitor.set-collection-balancing
//!
//! Tells the balancer to leave the chunks of one sharded collection where they are, or to move them again:
//! `db.adminCommand({ configureCollectionBalancing: "shop.orders", enableBalancing: false })`, after a confirmation;
//! on a server that answers it with the code 40415 (an unknown field) or 59 (an unknown command), instead
//! `db.getSiblingDB("config").collections.updateOne({ _id: "shop.orders" }, { $set: { noBalance: true } })`. Started
//! with `{ connection, namespace, balancing }`, `balancing` being `disable` or `enable`. Ported from Mongoster's
//! `src/monitor.ts › setCollectionBalancing`; `src/sharding.ts › setCollectionBalancing`.

use super::parts::ejson::{number_of, record_of};
use super::parts::requests::{CollectionCall, WRITE_TIME_LIMIT_MS, admin_command, collection_call, mongo_step};
use super::text;
use super::text::sharding::set_collection_balancing as words;
use super::types::{MonitorConnection, required_connection, start_args, text_arg};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OnFailure, OperationFeature, Outcome, Plan, Step, Undo,
    refuse, run,
};
use datardo_shared::ids::{FeatureId, RefusalCode};
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The codes of a server that does not know `enableBalancing`: an unknown field, an unknown command.
pub const OLDER_SERVER_CODES: [i64; 2] = [40415, 59];

/// What follows the step, from its reply: the notification and the read, or the refusal when nothing matched.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BalancingOutcome {
    /// What follows.
    After {
        /// The notification and the read.
        after: Vec<After>,
    },
    /// A refusal.
    Refuse {
        /// Its code.
        code: RefusalCode,
        /// What the user is shown.
        message: String,
    },
}

/// What the feature is asked: the connection, the namespace, and whether to enable balancing.
struct Asked {
    connection: MonitorConnection,
    namespace: String,
    enable: bool,
}

fn asked(context: &Context, answers: &Answers) -> Decided<Asked> {
    let args = Json::Object(start_args(answers));
    let Some(namespace) = text_arg(&args, "namespace") else {
        return Err(Failure::new(format!("{} is started on a sharded collection.", context.feature)));
    };
    Ok(Asked {
        connection: required_connection(context, &args)?,
        namespace: namespace.to_owned(),
        enable: text_arg(&args, "balancing") == Some("enable"),
    })
}

/// Feature: monitor.set-collection-balancing — refused on a read-only connection and not through a mongos.
///
/// # Errors
/// When it is started on no connection or no sharded collection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Asked { connection, namespace, enable } = asked(context, answers)?;
    if connection.read_only {
        return Ok(refuse("monitor.set-collection-balancing/read-only", text::read_only(&connection.name)));
    }
    if !connection.mongos {
        return Ok(refuse("monitor.set-collection-balancing/unsupported", words::UNSUPPORTED));
    }
    let command = json!({ "configureCollectionBalancing": namespace, "enableBalancing": enable });
    let fallback = mongo_step(
        &connection.id,
        collection_call(CollectionCall {
            database: "config".to_owned(),
            collection: "collections".to_owned(),
            method: "updateOne".to_owned(),
            arguments: vec![json!({ "_id": namespace }), json!({ "$set": { "noBalance": !enable } })],
            limit: None,
            time_limit_ms: Some(WRITE_TIME_LIMIT_MS),
        }),
        true,
    );
    let mut first = mongo_step(&connection.id, admin_command(command, Some(WRITE_TIME_LIMIT_MS)), true);
    let question = if enable { words::enable_question(&namespace) } else { words::disable_question(&namespace) };
    let warning = if enable { words::ENABLE_WARNING } else { words::DISABLE_WARNING };
    let text = format!("{question}\n{warning}\n{}", words::which_way(&first.text, &fallback.text));
    first.on_failure = Some(OnFailure::Instead {
        steps: vec![Step::Engine(fallback)],
        codes: Some(OLDER_SERVER_CODES.iter().map(|code| Json::from(*code)).collect()),
    });
    Ok(run(Plan {
        title: if enable { words::enable_title(&namespace) } else { words::disable_title(&namespace) },
        steps: vec![Step::Engine(first)],
        danger: Danger::Confirm {
            text,
            button: if enable { words::ENABLE_BUTTON } else { words::DISABLE_BUTTON }.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: words::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_of(&connection, &namespace, enable, words::BY_COMMAND),
    }))
}

fn after_of(connection: &MonitorConnection, namespace: &str, enable: bool, way: &str) -> Vec<After> {
    vec![
        After::Notify {
            level: Level::Success,
            text: if enable { words::enabled(namespace, way) } else { words::disabled(namespace, way) },
            actions: None,
            details: None,
            element: None,
        },
        After::Start {
            feature: FeatureId::from("monitor.read-sharding"),
            target: Target::Connection { connection: connection.id.clone() },
            args: Some(json!({ "connection": connection.id, "step": "cluster", "full": true })),
        },
    ]
}

/// What follows, from the reply of the step that ran: the reply of `updateOne` (it has `matchedCount`) says the other
/// way was taken, and refuses when it matched no document; any other reply is that of `configureCollectionBalancing`.
///
/// # Errors
/// When it is started on no connection or no sharded collection.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<BalancingOutcome> {
    let Asked { connection, namespace, enable } = asked(context, answers)?;
    let matched = record_of(replies.last()).and_then(|reply| number_of(reply.get("matchedCount")));
    if matched == Some(0.0) {
        return Ok(BalancingOutcome::Refuse {
            code: RefusalCode::from("monitor.set-collection-balancing/not-sharded"),
            message: words::not_sharded(&namespace),
        });
    }
    let way = if matched.is_none() { words::BY_COMMAND } else { words::BY_DOCUMENT };
    Ok(BalancingOutcome::After { after: after_of(&connection, &namespace, enable, way) })
}

/// Feature: monitor.set-collection-balancing.
pub const SET_COLLECTION_BALANCING: OperationFeature =
    OperationFeature { id: "monitor.set-collection-balancing", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_set_collection_balancing {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::monitor::testing::{
            cluster, context_on, int, local, monitor_state, plan_of, production, started_with,
        };
        use datardo_shared::feature::EngineStep;
        use datardo_shared::json::to_json;

        fn context() -> Context {
            context_on("monitor.set-collection-balancing", &cluster(), monitor_state())
        }

        fn disable() -> Answers {
            started_with(json!({ "connection": "c-cluster", "namespace": "shop.orders", "balancing": "disable" }))
        }

        fn enable() -> Answers {
            started_with(json!({ "connection": "c-cluster", "namespace": "shop.orders", "balancing": "enable" }))
        }

        fn engine(step: &Step) -> &EngineStep {
            match step {
                Step::Engine(step) => step,
                _ => panic!("Expected an engine step."),
            }
        }

        fn instead(step: &EngineStep) -> (&[Step], Vec<Json>) {
            match &step.on_failure {
                Some(OnFailure::Instead { steps, codes }) => (steps, codes.clone().unwrap_or_default()),
                _ => (&[], Vec::new()),
            }
        }

        fn danger_text(plan: &Plan) -> &str {
            match &plan.danger {
                Danger::Confirm { text, .. } => text,
                _ => "",
            }
        }

        #[test]
        fn disables_balancing_with_configure_collection_balancing_after_a_confirmation_that_shows_both_ways() {
            let shown = plan_of(plan(&context(), &disable()));
            assert_eq!(shown.title, "Disable balancing for shop.orders");
            let step = engine(&shown.steps[0]);
            assert_eq!(
                step.text,
                "db.adminCommand({ configureCollectionBalancing: \"shop.orders\", enableBalancing: false })"
            );
            assert_match(&step.on_failure, &json!({ "kind": "instead", "codes": [40415, 59] }));
            let (steps, _) = instead(step);
            assert_match(
                &steps[0],
                &json!({ "kind": "engine", "writes": true, "request": { "database": "config",
                    "collection": "collections", "method": "updateOne",
                    "arguments": [{ "_id": "shop.orders" }, { "$set": { "noBalance": true } }] } }),
            );
            assert!(matches!(shown.danger, Danger::Confirm { .. }));
            let text = danger_text(&shown);
            assert_eq!(
                text.split('\n').take(2).collect::<Vec<_>>(),
                [
                    "Disable balancing for shop.orders?",
                    "The balancer no longer moves the chunks of this collection (a migration in progress is completed): its data can become uneven across the shards.",
                ]
            );
            assert!(text.contains("configureCollectionBalancing"));
            assert!(text.contains("noBalance"));
            assert_match(&shown.danger, &json!({ "button": "Disable balancing" }));
        }

        #[test]
        fn says_balancing_is_disabled_by_configure_collection_balancing_and_reads_the_cluster_again() {
            let after = after_replies(&context(), &disable(), &[json!({ "ok": int(1) })]).unwrap();
            assert_eq!(
                to_json(&after),
                json!({ "kind": "after", "after": [
                    { "kind": "notify", "level": "success",
                        "text": "Balancing disabled for shop.orders (configureCollectionBalancing)." },
                    { "kind": "start", "feature": "monitor.read-sharding",
                        "target": { "kind": "connection", "connection": "c-cluster" },
                        "args": { "connection": "c-cluster", "step": "cluster", "full": true } },
                ] })
            );
        }

        #[test]
        fn says_the_other_way_when_the_server_answered_40415_and_config_collections_was_updated() {
            let after = after_replies(
                &context(),
                &disable(),
                &[json!({ "acknowledged": true, "matchedCount": int(1), "modifiedCount": int(1) })],
            )
            .unwrap();
            let BalancingOutcome::After { after } = after else {
                panic!("Expected what follows.");
            };
            assert_match(
                &after[0],
                &json!({ "text": "Balancing disabled for shop.orders (config.collections (noBalance))." }),
            );
        }

        #[test]
        fn refuses_when_the_second_step_matches_no_document_not_a_sharded_collection() {
            let after =
                after_replies(&context(), &disable(), &[json!({ "matchedCount": int(0), "modifiedCount": int(0) })]);
            assert_eq!(
                to_json(&after.unwrap()),
                json!({ "kind": "refuse", "code": "monitor.set-collection-balancing/not-sharded",
                    "message": "shop.orders is not a sharded collection." })
            );
        }

        #[test]
        fn sends_enable_balancing_true_or_sets_no_balance_false_to_enable() {
            let shown = plan_of(plan(&context(), &enable()));
            let step = engine(&shown.steps[0]);
            assert_eq!(
                step.text,
                "db.adminCommand({ configureCollectionBalancing: \"shop.orders\", enableBalancing: true })"
            );
            let (steps, _) = instead(step);
            assert_match(
                &steps[0],
                &json!({ "request": { "arguments": [{ "_id": "shop.orders" }, { "$set": { "noBalance": false } }] } }),
            );
            assert_match(&shown.danger, &json!({ "button": "Enable balancing" }));
        }

        #[test]
        fn runs_the_other_way_only_for_the_codes_40415_and_59_another_error_stops_the_plan() {
            let shown = plan_of(plan(&context(), &disable()));
            let (_, codes) = instead(engine(&shown.steps[0]));
            assert!(!codes.contains(&json!(13)));
        }

        #[test]
        fn refuses_on_a_read_only_connection_monitor_set_collection_balancing_read_only() {
            let outcome = plan(
                &context_on("monitor.set-collection-balancing", &production(), monitor_state()),
                &started_with(json!({ "connection": "c-production", "namespace": "shop.orders",
                    "balancing": "disable" })),
            );
            assert_eq!(
                to_json(&outcome.unwrap()),
                json!({ "kind": "refuse", "code": "monitor.set-collection-balancing/read-only",
                    "message": "The connection Production is read-only." })
            );
        }

        #[test]
        fn refuses_not_through_a_mongos_monitor_set_collection_balancing_unsupported() {
            let outcome = plan(
                &context_on("monitor.set-collection-balancing", &local(), monitor_state()),
                &started_with(json!({ "connection": "c-local", "namespace": "shop.orders", "balancing": "disable" })),
            );
            assert_match(
                &outcome.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.set-collection-balancing/unsupported" }),
            );
        }
    }
}
