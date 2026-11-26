//! Ported from `src/features/manage/drop-database.ts`
//! Feature: manage.drop-database
//!
//! Drops a database with all its collections, after the user types its name; then, only when the connection keeps a
//! color for the database or one of its collections, the step that forgets them (`tree.color-of`). Started with
//! `{ connection, database }`; from Go to, for the database of the active tab, or after picking one.

use super::text;
use super::types::{
    ManagePlace, bucket_tabs, collection_entries, collection_tabs, collections_need, connection_target, mongo_request,
    pick_database, place_of, was_listed, write_step,
};
use crate::tree::color_of::Dropped;
use crate::tree::parts::forget_step::forget_step;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::target::Target;
use serde_json::json;

/// Feature: manage.drop-database — the number of collections and views `tree.list-collections` read under
/// `collections`, without `system.*`; `None` when they could not be listed.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn collection_count(answers: &Answers) -> Option<f64> {
    was_listed(answers, "collections").then(|| collection_entries(answers, "collections").len() as f64)
}

/// What follows a drop: the tree is read again, every collection and GridFS tab of the database closes.
#[must_use]
pub fn after_drop(context: &Context, place: &ManagePlace) -> Vec<After> {
    let mut tabs = collection_tabs(context, place, None);
    tabs.extend(bucket_tabs(context, place));
    let mut after = vec![After::Refresh { connection: Some(place.connection.saved.id.clone()) }];
    after.extend(tabs.into_iter().map(|tab| After::Start {
        feature: FeatureId::from("tab.close"),
        target: Target::App,
        args: Some(json!({ "tab": tab.id })),
    }));
    after.push(After::Notify {
        level: Level::Success,
        text: text::drop_database::dropped(place.database.as_deref().unwrap_or_default()),
        actions: None,
        details: None,
        element: None,
    });
    after
}

/// Feature: manage.drop-database — `db.getSiblingDB("shop").dropDatabase()`, after typing `shop`.
///
/// # Errors
/// When no saved connection is known.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.drop-database needs a connection."));
    };
    if started.connection.saved.read_only {
        return Ok(refuse("manage.drop-database/read-only", text::read_only(&started.connection.saved.name)));
    }
    if let Some(picking) = pick_database(&started, answers, text::drop_database::PICK_TITLE) {
        return Ok(picking);
    }
    let database = started.database.clone().unwrap_or_default();
    let place = ManagePlace { database: Some(database.clone()), ..started };
    if !answers.contains_key("collections") {
        return Ok(collections_need(&place, "collections"));
    }
    let request = mongo_request(&database, None, "dropDatabase", Vec::new());
    let mut steps = vec![Step::Engine(write_step(&place, request, &connection_target(&place)))];
    let dropped = Dropped::Database { database: database.clone() };
    steps.extend(
        forget_step(&place.connection, &place.connection.saved.id, &dropped, &context.state.table.formatting.kept)
            .into_iter()
            .map(Step::App),
    );
    Ok(run(Plan {
        title: text::drop_database::title(&database),
        steps,
        danger: Danger::Destructive {
            text: text::drop_database::deletes(collection_count(answers)),
            button: text::drop_database::BUTTON.to_owned(),
            name: database,
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::drop_database::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_drop(context, &place),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.drop-database", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, context_of, from_json, mongo_connection, state_of};
    use crate::manage::testing::{
        collection_tab, listed, manage_context, plan_of, read_of, started, state_with_rules, step_texts, tab_of,
    };
    use crate::table::format_scopes::{ScopePlace, with_place_rules};
    use datardo_shared::formatting_rules::{FormatRule, no_formatting};
    use datardo_shared::json::Json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::tabs::Tab;

    fn tabs() -> Vec<Tab> {
        vec![
            collection_tab(1, "orders", false),
            collection_tab(2, "recent", true),
            tab_of(
                3,
                json!({ "kind": "page", "connection": "c-local", "page": "gridfs", "title": "fs", "database": "shop", "of": ["fs"] }),
            ),
            tab_of(
                4,
                json!({ "kind": "page", "connection": "c-local", "page": "watch", "title": "Watch", "database": "shop" }),
            ),
            tab_of(
                5,
                json!({ "kind": "document", "connection": "c-local", "database": "shop", "collection": "orders", "id": "7" }),
            ),
            tab_of(
                6,
                json!({ "kind": "collection", "connection": "c-local", "database": "other", "collection": "orders" }),
            ),
        ]
    }

    fn context() -> Context {
        manage_context("manage.drop-database", tabs(), None)
    }

    fn collections() -> Json {
        listed(&[("orders", "collection"), ("users", "collection"), ("recent", "view"), ("system.views", "collection")])
    }

    fn on_shop(more: Json) -> Answers {
        started(json!({ "database": "shop" }), more)
    }

    /// A context on the connection, which is saved alone (`contextOf(…, stateWith([connection]), …)`).
    fn context_with(state: AppState) -> Context {
        context_of("manage.drop-database", state, Target::Connection { connection: "c-local".into() })
    }

    /// The plan of `shop` dropped, with its one collection `orders`, as `forget-*.test.ts` drop it.
    fn dropped_shop(context: &Context) -> Json {
        let collections =
            json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "collection", "system": false }] });
        plan_of(plan(context, &on_shop(json!({ "collections": collections }))))
    }

    mod manage_drop_database {
        use super::*;

        #[test]
        fn asks_to_type_the_exact_name_of_the_database() {
            let dropped = plan_of(plan(&context(), &on_shop(json!({ "collections": collections() }))));
            assert_eq!(dropped["title"], "Drop database shop");
            assert_match(&dropped["danger"], &json!({ "kind": "destructive", "button": "Drop", "name": "shop" }));
            assert_eq!(step_texts(&dropped), ["db.getSiblingDB(\"shop\").dropDatabase()"]);
        }

        #[test]
        fn counts_the_collections_and_views_without_system() {
            assert_eq!(
                read_of(plan(&context(), &on_shop(json!({})))),
                json!({
                    "key": "collections",
                    "read": "tree.list-collections",
                    "args": { "connection": "c-local", "database": "shop" },
                })
            );
            let dropped = plan_of(plan(&context(), &on_shop(json!({ "collections": collections() }))));
            assert_match(
                &dropped["danger"],
                &json!({ "text": "Deletes 3 collections with all their documents. This cannot be undone." }),
            );
        }

        #[test]
        fn says_1_collection_for_a_database_with_one_collection_and_leaves_the_number_out_when_it_could_not_be_read() {
            let one =
                plan_of(plan(&context(), &on_shop(json!({ "collections": listed(&[("orders", "collection")]) }))));
            assert_match(
                &one["danger"],
                &json!({ "text": "Deletes 1 collection with all their documents. This cannot be undone." }),
            );
            let failed =
                plan_of(plan(&context(), &on_shop(json!({ "collections": { "kind": "error", "message": "x" } }))));
            assert_match(&failed["danger"], &json!({ "text": "This cannot be undone." }));
        }

        #[test]
        fn closes_every_collection_tab_and_gridfs_tab_of_the_database_and_nothing_else() {
            let dropped = plan_of(plan(&context(), &on_shop(json!({ "collections": collections() }))));
            let closed: Vec<Json> = dropped["after"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|after| after["kind"] == "start")
                .map(|after| after["args"].clone())
                .collect();
            assert_eq!(closed, [json!({ "tab": "t1" }), json!({ "tab": "t2" }), json!({ "tab": "t3" })]);
            assert_eq!(dropped["after"][0], json!({ "kind": "refresh", "connection": "c-local" }));
            assert_eq!(dropped["publishes"], json!(false));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_eq!(
                plan(&context(), &started(json!({ "connection": "c-production", "database": "shop" }), json!({}))),
                Ok(refuse("manage.drop-database/read-only", "The connection Production is read-only."))
            );
        }

        #[test]
        fn from_go_to_drops_the_database_of_the_active_tab() {
            let go_to = manage_context("manage.drop-database", tabs(), Some(Target::App));
            assert_eq!(
                read_of(plan(&go_to, &Answers::new()))["args"],
                json!({ "connection": "c-local", "database": "shop" })
            );
        }

        // test/unit/manage/forget-colors.test.ts
        #[test]
        fn ends_with_forget_the_colors_of_shop_and_its_collections() {
            let colored = mongo_connection(&json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal", "shop.fs.files": "pink", "crm.users": "gray" },
            }));
            assert_eq!(
                step_texts(&dropped_shop(&context_with(state_of(&[colored])))),
                ["db.getSiblingDB(\"shop\").dropDatabase()", "forget the colors of shop and its collections"]
            );
        }

        // test/unit/manage/forget-exclusions.test.ts
        #[test]
        fn ends_with_forget_the_colors_and_the_exclusions_from_searches_of_shop_and_its_collections() {
            let colored = mongo_connection(&json!({
                "color": "red",
                "databaseColors": { "shop": "teal", "crm": "pink" },
                "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "teal" },
                "exclusions": ["crm", "crm.users", "shop.fs.files", "shop.logs"],
            }));
            assert_eq!(
                step_texts(&dropped_shop(&context_with(state_of(&[colored])))),
                [
                    "db.getSiblingDB(\"shop\").dropDatabase()",
                    "forget the colors and the exclusions from searches of shop and its collections",
                ]
            );
        }

        // test/unit/manage/forget-formatting.test.ts: the plan; what the action `tree.forget-colors` then does is the
        // application's.
        #[test]
        fn dropping_a_database_forgets_the_formatting_rules_of_its_collections() {
            assert_eq!(
                step_texts(&dropped_shop(&context_with(state_with_rules()))),
                ["db.getSiblingDB(\"shop\").dropDatabase()", "forget the formatting rules of shop and its collections"]
            );
        }

        // test/unit/manage/forget-formatting.test.ts: the plan; what the action `tree.forget-colors` then does is the
        // application's.
        #[test]
        fn dropping_a_database_forgets_the_rules_of_its_section_database_shop_the_connection_and_everywhere_stay() {
            let scoped = [
                (json!({ "scope": "database", "connection": "c-local", "database": "shop" }), "d"),
                (json!({ "scope": "connection", "connection": "c-local" }), "c"),
                (json!({ "scope": "global" }), "g"),
            ];
            let with_scopes = scoped.into_iter().fold(no_formatting(), |each, (place, id)| {
                let place: ScopePlace = from_json(place);
                let rule: FormatRule =
                    from_json(json!({ "id": id, "condition": "{ status: \"failed\" }", "color": "red" }));
                with_place_rules(&each, &place, vec![rule])
            });
            let mut state = state_of(&[mongo_connection(&json!({}))]);
            state.table.formatting.kept = with_scopes;
            assert_eq!(
                step_texts(&dropped_shop(&context_with(state))),
                ["db.getSiblingDB(\"shop\").dropDatabase()", "forget the formatting rules of shop and its collections"]
            );
        }
    }
}
