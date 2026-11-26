//! Ported from `src/features/index/hide.ts`
//! Feature: index.hide
//!
//! Hides an index from the query planner without dropping it, to find out whether it is still needed, or lets queries
//! use it again. Started with `{ connection, database, collection, index, hidden }`; `advice` (the reason of an advice
//! of the Index advisor) when started from one, which adds a notification.

use crate::index::text;
use crate::index::types::{IndexSubject, RequestOn, subject_request, subject_with_text, write_step};
use datardo_shared::feature::{
    After, Answers, Context, Decided, EngineStep, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step,
    Undo, refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The name of the `_id` index, which has no actions.
pub const ID_INDEX: &str = "_id_";

/// `db.runCommand({ collMod: "orders", index: { name: "status_1", hidden: true } })`.
#[must_use]
pub fn hide_step(subject: &IndexSubject, name: &str, hidden: bool) -> EngineStep {
    let command = json!({ "collMod": subject.collection, "index": { "name": name, "hidden": hidden } });
    write_step(subject, subject_request(subject, "runCommand", vec![command], RequestOn::Database), None)
}

fn advice_notice(subject: &IndexSubject, name: &str, hidden: bool) -> After {
    let namespace = format!("{}.{}", subject.database, subject.collection);
    After::Notify {
        level: Level::Success,
        text: if hidden {
            text::hide::hidden_from_advice(name, &namespace)
        } else {
            text::hide::used_again(name, &namespace)
        },
        actions: None,
        details: None,
        element: None,
    }
}

/// Feature: index.hide — `collMod` with `hidden: true` or `false`, with no confirmation.
///
/// # Errors
///
/// When it is not started on an index of a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some((subject, name)) = subject_with_text(context, answers, "index") else {
        return Err(Failure::new("index.hide needs { connection, database, collection, index }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.hide/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.hide/view", text::VIEW_READ_ONLY));
    }
    if name == ID_INDEX {
        return Ok(refuse("index.hide/id-index", text::ID_INDEX));
    }
    let hidden = subject.args.get("hidden") != Some(&Json::Bool(false));
    let advice = subject.args.get("advice").is_some_and(Json::is_string);
    let mut after = vec![After::Refresh { connection: Some(subject.connection.saved.id.clone()) }];
    if advice {
        after.push(advice_notice(&subject, &name, hidden));
    }
    Ok(run(Plan {
        title: text::hide::plan(&name, hidden),
        steps: vec![Step::Engine(hide_step(&subject, &name, hidden))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.hide", plan };

#[cfg(test)]
mod tests {
    mod index_hide {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::index::testing::{context_on, mongo_requests, plan_of, refusal_of, started};
        use datardo_shared::json::to_json;

        fn context() -> Context {
            context_on(false, "index.hide")
        }

        #[test]
        fn sends_coll_mod_with_hidden_true_and_no_confirmation() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1" }), "orders")));
            assert_json(&shown.danger, &json!({ "kind": "none" }));
            assert_match(
                &mongo_requests(&shown)[0],
                &json!({
                    "database": "shop",
                    "method": "runCommand",
                    "arguments": [{ "collMod": "orders", "index": { "name": "status_1", "hidden": true } }],
                }),
            );
            let after = to_json(&shown.after);
            assert!(after.as_array().unwrap().contains(&json!({ "kind": "refresh", "connection": "c-local" })));
        }

        #[test]
        fn sends_hidden_false_to_unhide() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1", "hidden": false }), "orders")));
            assert_json(
                &mongo_requests(&shown)[0].arguments,
                &json!([{ "collMod": "orders", "index": { "name": "status_1", "hidden": false } }]),
            );
            assert_eq!(shown.title, "Unhide index status_1");
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.hide"), &started(json!({ "index": "status_1" }), "orders"))),
                ("index.hide/read-only".to_owned(), "The connection Production is read-only.".to_owned())
            );
        }

        #[test]
        fn lets_the_server_refuse_it_on_mongo_db_4_2_the_plan_stops_at_its_error() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1" }), "orders")));
            let Step::Engine(step) = &shown.steps[0] else { panic!("not an engine step") };
            assert!(step.on_failure.is_none());
            assert!(step.writes);
        }
    }
}
