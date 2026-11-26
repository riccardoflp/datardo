//! Ported from `src/features/index/drop.ts`
//! Feature: index.drop
//!
//! Drops an index after a confirmation that suggests hiding it first. Started with `{ connection, database, collection,
//! index }`; `advice`, the reason of an advice of the Index advisor, begins the text when started from one.

use crate::index::hide::ID_INDEX;
use crate::index::text;
use crate::index::types::{RequestOn, subject_request, subject_with_text, write_step};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::Json;

/// Feature: index.drop — `db.orders.dropIndex("status_1")`, after typing the index's name.
///
/// # Errors
///
/// When it is not started on an index of a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some((subject, name)) = subject_with_text(context, answers, "index") else {
        return Err(Failure::new("index.drop needs { connection, database, collection, index }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.drop/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.drop/view", text::VIEW_READ_ONLY));
    }
    if name == ID_INDEX {
        return Ok(refuse("index.drop/id-index", text::ID_INDEX));
    }
    let reason = match subject.args.get("advice").and_then(Json::as_str) {
        Some(advice) if !advice.is_empty() => format!("{advice}\n"),
        _ => String::new(),
    };
    let request = subject_request(&subject, "dropIndex", vec![Json::from(name.as_str())], RequestOn::Collection);
    Ok(run(Plan {
        title: text::drop::title(&name, &subject.collection),
        steps: vec![Step::Engine(write_step(&subject, request, None))],
        danger: Danger::Destructive {
            text: format!("{reason}{}", text::drop::TEXT),
            button: text::drop::BUTTON.to_owned(),
            name: name.clone(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(subject.connection.saved.id.clone()) },
            After::Notify {
                level: Level::Success,
                text: text::drop::dropped(&name, &format!("{}.{}", subject.database, subject.collection)),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.drop", plan };

#[cfg(test)]
mod tests {
    mod index_drop {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::index::testing::{context_on, mongo_requests, notices, plan_of, refusal_of, started};
        use serde_json::json;

        fn context() -> Context {
            context_on(false, "index.drop")
        }

        #[test]
        fn asks_drop_index_status_1_on_orders_and_drops_it() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1" }), "orders")));
            assert_eq!(shown.title, "Drop index status_1 on orders?");
            assert_match(
                &mongo_requests(&shown)[0],
                &json!({ "collection": "orders", "method": "dropIndex", "arguments": ["status_1"] }),
            );
            assert_eq!(notices(&shown), ["Dropped the index status_1 of shop.orders."]);
        }

        #[test]
        fn asks_to_type_the_exact_name_status_1() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1" }), "orders")));
            assert_json(
                &shown.danger,
                &json!({
                    "kind": "destructive",
                    "text": "Queries that use it will fall back to other indexes or a collection scan. Hiding the index first lets you check the impact without losing it.",
                    "button": "Drop",
                    "name": "status_1",
                }),
            );
        }

        #[test]
        fn shows_the_step_db_orders_drop_index_status_1_and_says_it_cannot_be_undone() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "status_1" }), "orders")));
            assert_eq!(shown.steps[0].text(), "db.orders.dropIndex(\"status_1\")");
            assert_json(
                &shown.undo,
                &json!({ "cannot": "An index is not a document: this can't be undone from the undo history." }),
            );
            let advised = plan_of(plan(
                &context(),
                &started(json!({ "index": "status_1", "advice": "No query used it since 12 days ago." }), "orders"),
            ));
            let Danger::Destructive { text, .. } = &advised.danger else { panic!("not destructive") };
            assert!(text.starts_with("No query used it since 12 days ago.\n"));
        }

        #[test]
        fn refuses_the_id_index() {
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "index": "_id_" }), "orders"))),
                ("index.drop/id-index".to_owned(), "The _id index can't be changed.".to_owned())
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.drop"), &started(json!({ "index": "status_1" }), "orders"))),
                ("index.drop/read-only".to_owned(), "The connection Production is read-only.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "index": "status_1", "view": true }), "orders"))).1,
                "Views are read-only."
            );
        }
    }
}
