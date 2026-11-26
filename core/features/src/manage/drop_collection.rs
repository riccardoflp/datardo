//! Ported from `src/features/manage/drop-collection.ts`
//! Feature: manage.drop-collection
//!
//! Drops a collection, with its documents and indexes, after the user types its name; or drops a view after a
//! confirmation. Started with `{ connection, database, collection, view? }`; from Go to, for the collection or view of
//! the active tab. When nothing says whether it is a view, `manage.read-options` is read first.

use super::reads::index_names::INDEX_NAMES_READ;
use super::text;
use super::types::{
    KnownPlace, as_document, collection_tabs, database_target, known_place, mongo_request, namespace_of,
    pick_collection, place_of, write_step,
};
use crate::tree::color_of::Dropped;
use crate::tree::parts::forget_step::forget_step;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, need_read,
    refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// Whether the collection is a view: from the start, its tab or the list it was picked from (`place_of`), or from
/// `manage.read-options` read under `options`.
fn is_view(place: &KnownPlace, answers: &Answers) -> Option<bool> {
    if let Some(view) = place.view {
        return Some(view);
    }
    let read = as_document(answers.get("options"))?;
    Some(read.get("kind") == Some(&Json::from("found")) && read.get("type") == Some(&Json::from("view")))
}

/// The number of documents `tree.count` read under `count`; `None` when it could not be read.
#[must_use]
pub fn documents_of(answers: &Answers, collection: &str) -> Option<f64> {
    as_document(answers.get("count"))?.get(collection)?.as_f64()
}

/// The number of indexes `manage.drop-collection:indexes` read under `indexes`; `None` when they could not be read.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn indexes_of(answers: &Answers) -> Option<f64> {
    let indexes = as_document(answers.get("indexes"))?.get("indexes")?.as_array()?;
    Some(indexes.len() as f64)
}

/// Feature: manage.drop-collection — the confirmation of a collection, or of a view.
#[must_use]
pub fn danger_of(place: &KnownPlace, view: bool, answers: &Answers) -> Danger {
    if view {
        return Danger::Confirm {
            text: text::drop_collection::VIEW.to_owned(),
            button: text::drop_collection::BUTTON.to_owned(),
        };
    }
    Danger::Destructive {
        text: text::drop_collection::deletes(documents_of(answers, &place.collection), indexes_of(answers)),
        button: text::drop_collection::BUTTON.to_owned(),
        name: place.collection.clone(),
    }
}

fn counts_need(place: &KnownPlace, answers: &Answers) -> Option<Outcome> {
    let connection = &place.connection.saved.id;
    if !answers.contains_key("count") {
        return Some(need_read(
            "count",
            "tree.count",
            json!({ "connection": connection, "database": place.database, "collections": [place.collection] }),
        ));
    }
    (!answers.contains_key("indexes")).then(|| {
        need_read(
            "indexes",
            INDEX_NAMES_READ,
            json!({ "connection": connection, "database": place.database, "collection": place.collection }),
        )
    })
}

/// What follows a drop: the tree is read again, the tabs of the collection close, and a notification.
#[must_use]
pub fn after_drop(context: &Context, place: &KnownPlace) -> Vec<After> {
    let mut after = vec![After::Refresh { connection: Some(place.connection.saved.id.clone()) }];
    after.extend(collection_tabs(context, place, Some(&place.collection)).into_iter().map(|tab| After::Start {
        feature: FeatureId::from("tab.close"),
        target: Target::App,
        args: Some(json!({ "tab": tab.id })),
    }));
    after.push(After::Notify {
        level: Level::Success,
        text: text::drop_collection::dropped(&namespace_of(&place.database, &place.collection)),
        actions: None,
        details: None,
        element: None,
    });
    after
}

/// Feature: manage.drop-collection — `db.orders.drop()`, after typing `orders`, or after a confirmation for a view;
/// then, only when the connection keeps a color for it, the step that forgets it (`tree.color-of`).
///
/// # Errors
/// When no saved connection is known.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.drop-collection needs a connection."));
    };
    if started.connection.saved.read_only {
        return Ok(refuse("manage.drop-collection/read-only", text::read_only(&started.connection.saved.name)));
    }
    let kinds = ["collection", "view", "timeseries"];
    if let Some(picking) = pick_collection(&started, answers, text::drop_collection::PICK_TITLE, &kinds) {
        return Ok(picking);
    }
    let place = known_place(started)?;
    let Some(view) = is_view(&place, answers) else {
        return Ok(need_read(
            "options",
            "manage.read-options",
            json!({
                "connection": place.connection.saved.id,
                "database": place.database,
                "collection": place.collection,
            }),
        ));
    };
    if !view && let Some(counting) = counts_need(&place, answers) {
        return Ok(counting);
    }
    let namespace = namespace_of(&place.database, &place.collection);
    let request = mongo_request(&place.database, Some(&place.collection), "drop", Vec::new());
    let mut steps = vec![Step::Engine(write_step(&place, request, &database_target(&place, &place.database)))];
    let dropped = Dropped::Collection { database: place.database.clone(), collection: place.collection.clone() };
    steps.extend(
        forget_step(&place.connection, &place.connection.saved.id, &dropped, &context.state.table.formatting.kept)
            .into_iter()
            .map(Step::App),
    );
    Ok(run(Plan {
        title: if view {
            text::drop_collection::view_title(&namespace)
        } else {
            text::drop_collection::title(&namespace)
        },
        steps,
        danger: danger_of(&place, view, answers),
        touches: None,
        undo: Undo::Cannot { cannot: text::drop_collection::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_drop(context, &place),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.drop-collection", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, context_of, mongo_connection, state_of};
    use crate::manage::testing::{
        collection_tab, listed, manage_context, plan_of, read_of, started, state_with_rules, step_texts, tab_of,
    };
    use datardo_shared::state::tabs::Tab;
    use std::sync::Arc;

    fn tabs() -> Vec<Tab> {
        vec![
            collection_tab(1, "orders", false),
            tab_of(
                2,
                json!({ "kind": "document", "connection": "c-local", "database": "shop", "collection": "orders", "id": "7" }),
            ),
            collection_tab(3, "users", false),
        ]
    }

    fn context() -> Context {
        manage_context("manage.drop-collection", tabs(), None)
    }

    fn on_orders(more: Json) -> Answers {
        started(json!({ "database": "shop", "collection": "orders", "view": false }), more)
    }

    fn counted() -> Json {
        json!({ "count": { "orders": 1 }, "indexes": { "indexes": [{ "name": "_id_" }], "totals": {} } })
    }

    /// A context on the connection, which is saved alone (`contextOf(…, stateWith([connection]), …)`).
    fn context_with(state: datardo_shared::state::AppState) -> Context {
        context_of("manage.drop-collection", state, Target::Connection { connection: "c-local".into() })
    }

    /// The plans of `logs` and of `users` dropped, as `forget-*.test.ts` count them.
    fn dropped_logs_and_users(context: &Context) -> (Json, Json) {
        let counted = json!({ "count": { "logs": 0 }, "indexes": { "indexes": [{ "name": "_id_" }], "totals": {} } });
        let logs = plan_of(plan(
            context,
            &started(json!({ "database": "shop", "collection": "logs", "view": false }), counted.clone()),
        ));
        let users = plan_of(plan(
            context,
            &started(json!({ "database": "shop", "collection": "users", "view": false }), counted),
        ));
        (logs, users)
    }

    mod manage_drop_collection {
        use super::*;

        #[test]
        fn asks_to_type_the_exact_name_of_the_collection_with_the_button_drop() {
            let dropped = plan_of(plan(&context(), &on_orders(counted())));
            assert_eq!(dropped["title"], "Drop collection shop.orders");
            assert_eq!(
                dropped["danger"],
                json!({
                    "kind": "destructive",
                    "text": "Deletes 1 document and 1 index. This cannot be undone.",
                    "button": "Drop",
                    "name": "orders",
                })
            );
        }

        #[test]
        fn reads_the_number_of_documents_and_the_indexes_first() {
            assert_eq!(
                read_of(plan(&context(), &on_orders(json!({})))),
                json!({
                    "key": "count",
                    "read": "tree.count",
                    "args": { "connection": "c-local", "database": "shop", "collections": ["orders"] },
                })
            );
            assert_eq!(
                read_of(plan(&context(), &on_orders(json!({ "count": { "orders": 1 } })))),
                json!({
                    "key": "indexes",
                    "read": "manage.drop-collection:indexes",
                    "args": { "connection": "c-local", "database": "shop", "collection": "orders" },
                })
            );
        }

        #[test]
        fn shows_the_numbers_with_separators_and_leaves_out_one_that_could_not_be_read() {
            let many = json!({ "count": { "orders": 1234 }, "indexes": { "indexes": [{}, {}], "totals": {} } });
            assert_match(
                &plan_of(plan(&context(), &on_orders(many)))["danger"],
                &json!({ "text": "Deletes 1,234 documents and 2 indexes. This cannot be undone." }),
            );
            let no_count = json!({ "count": {}, "indexes": { "indexes": [{}, {}], "totals": {} } });
            assert_match(
                &plan_of(plan(&context(), &on_orders(no_count)))["danger"],
                &json!({ "text": "Deletes 2 indexes. This cannot be undone." }),
            );
            let neither = json!({ "count": {}, "indexes": { "kind": "error", "message": "x" } });
            assert_match(
                &plan_of(plan(&context(), &on_orders(neither)))["danger"],
                &json!({ "text": "This cannot be undone." }),
            );
        }

        #[test]
        fn shows_the_step_db_orders_drop_as_the_log_records_it() {
            let dropped = plan_of(plan(&context(), &on_orders(counted())));
            assert_eq!(step_texts(&dropped), ["db.orders.drop()"]);
            assert_match(&dropped["steps"][0], &json!({ "kind": "engine", "writes": true }));
            assert_eq!(dropped["publishes"], json!(false));
            assert!(dropped["undo"].get("cannot").is_some());
        }

        #[test]
        fn closes_the_tab_of_the_collection_only_and_reads_the_tree_again() {
            let dropped = plan_of(plan(&context(), &on_orders(counted())));
            assert_eq!(
                dropped["after"],
                json!([
                    { "kind": "refresh", "connection": "c-local" },
                    { "kind": "start", "feature": "tab.close", "target": { "kind": "app" }, "args": { "tab": "t1" } },
                    { "kind": "notify", "level": "success", "text": "Dropped shop.orders." },
                ])
            );
        }

        #[test]
        fn drops_a_view_with_one_button_without_typing_saying_that_it_cannot_be_undone() {
            let dropped = plan_of(plan(
                &context(),
                &started(json!({ "database": "shop", "collection": "recent", "view": true }), json!({})),
            ));
            assert_eq!(dropped["title"], "Drop view shop.recent?");
            assert_eq!(
                dropped["danger"],
                json!({
                    "kind": "confirm",
                    "text": "The documents of its source collection are not affected.\nThis cannot be undone.",
                    "button": "Drop",
                })
            );
            assert_eq!(dropped["steps"][0]["text"], "db.recent.drop()");
        }

        #[test]
        fn reads_manage_read_options_when_nothing_says_whether_it_is_a_view() {
            let answers = started(json!({ "database": "shop", "collection": "recent" }), json!({}));
            assert_eq!(
                read_of(plan(&context(), &answers)),
                json!({
                    "key": "options",
                    "read": "manage.read-options",
                    "args": { "connection": "c-local", "database": "shop", "collection": "recent" },
                })
            );
            let mut with_options = answers;
            with_options.insert(
                "options".to_owned(),
                json!({ "kind": "found", "type": "view", "options": { "viewOn": "orders", "pipeline": [] } }),
            );
            assert_eq!(plan_of(plan(&context(), &with_options))["danger"]["kind"], "confirm");
        }

        #[test]
        fn takes_the_kind_from_the_list_it_was_picked_from() {
            let mut current = context();
            current.target = Target::App;
            let mut state = (*current.state).clone();
            state.tabs.active = None;
            state.nav.current = Some("c-local".into());
            current.state = Arc::new(state);
            let answers: Answers = match json!({
                "databases": [{ "name": "shop" }],
                "database": "shop",
                "collections": listed(&[("recent", "view")]),
                "collection": "recent",
            }) {
                Json::Object(answers) => answers,
                _ => Answers::new(),
            };
            assert_eq!(plan_of(plan(&current, &answers))["danger"]["kind"], "confirm");
        }

        #[test]
        fn is_refused_on_a_read_only_connection_without_reading_the_counts() {
            let outcome = plan(
                &context(),
                &started(
                    json!({ "database": "shop", "collection": "orders", "view": false, "connection": "c-production" }),
                    json!({}),
                ),
            );
            assert_eq!(
                outcome,
                Ok(refuse("manage.drop-collection/read-only", "The connection Production is read-only."))
            );
        }

        // test/unit/manage/forget-colors.test.ts
        #[test]
        fn ends_with_forget_the_color_of_shop_logs_when_the_collection_has_one_and_has_one_step_when_it_has_none() {
            let colored = mongo_connection(&json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal", "shop.fs.files": "pink", "crm.users": "gray" },
            }));
            let (logs, users) = dropped_logs_and_users(&context_with(state_of(&[colored])));
            assert_eq!(step_texts(&logs), ["db.logs.drop()", "forget the color of shop.logs"]);
            assert_eq!(step_texts(&users), ["db.users.drop()"]);
        }

        fn excluding() -> Json {
            json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal" },
                "exclusions": ["crm", "crm.users", "shop.fs.files", "shop.logs"],
            })
        }

        // test/unit/manage/forget-exclusions.test.ts
        #[test]
        fn ends_with_forget_the_color_and_the_exclusion_from_searches_of_shop_logs_teal_and_excluded() {
            let (logs, _) = dropped_logs_and_users(&context_with(state_of(&[mongo_connection(&excluding())])));
            assert_eq!(
                step_texts(&logs),
                ["db.logs.drop()", "forget the color and the exclusion from searches of shop.logs"]
            );
        }

        // test/unit/manage/forget-exclusions.test.ts
        #[test]
        fn names_only_the_exclusion_of_a_collection_that_has_no_color_and_has_one_step_without_either() {
            let mut excluded = excluding();
            excluded["collectionColors"] = json!({});
            excluded["exclusions"] = json!(["shop.logs"]);
            let (logs, users) = dropped_logs_and_users(&context_with(state_of(&[mongo_connection(&excluded)])));
            assert_eq!(step_texts(&logs), ["db.logs.drop()", "forget the exclusion from searches of shop.logs"]);
            assert_eq!(step_texts(&users), ["db.users.drop()"]);
        }

        // test/unit/manage/forget-formatting.test.ts
        #[test]
        fn ends_with_forget_the_formatting_rules_of_shop_orders() {
            let counted =
                json!({ "count": { "orders": 0 }, "indexes": { "indexes": [{ "name": "_id_" }], "totals": {} } });
            let dropped = plan_of(plan(&context_with(state_with_rules()), &on_orders(counted)));
            assert_eq!(step_texts(&dropped), ["db.orders.drop()", "forget the formatting rules of shop.orders"]);
        }
    }
}
