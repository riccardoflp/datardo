//! Ported from `src/features/manage/rename-collection.ts`
//! Feature: manage.rename-collection
//!
//! Renames a collection within its database; what Datardo keeps for it (its recent and saved queries *for me*, its
//! column layout, its pin) and its open tab follow the new name. Started with `{ connection, database, collection }`;
//! from Go to, for the collection of the active tab.

use super::name_rules::{NameKind, name_error, name_rules};
use super::text;
use super::types::{
    KnownPlace, collection_entries, collections_need, database_target, known_place, mongo_request, namespace_of,
    pick_collection, place_of, trimmed_answer, write_step,
};
use crate::nav::types::app_plan;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo,
    ask, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use serde_json::json;

/// The key of the new name.
pub const NAME_KEY: &str = "name";

/// Feature: manage.rename-collection — the question **Rename collection shop.orders**, filled with the current name.
#[must_use]
pub fn rename_question(place: &KnownPlace, others: &[String], typed: Option<&str>, problem: Option<String>) -> Outcome {
    let mut rules = name_rules(NameKind::Collection);
    rules.push(TextRule::NotOneOf { values: others.to_vec(), message: text::names::RENAME_EXISTS.to_owned() });
    ask(Question {
        title: text::rename_collection::title(&namespace_of(&place.database, &place.collection)),
        text: problem,
        button: text::rename_collection::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: NAME_KEY.to_owned(),
            label: text::rename_collection::FIELD.to_owned(),
            default: Some(typed.unwrap_or(&place.collection).to_owned()),
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(rules),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// The app step that moves what Datardo keeps for the collection, and its open tab, to the new name.
#[must_use]
pub fn move_step(place: &KnownPlace, to: &str) -> AppStep {
    let mut args = json!({
        "connection": place.connection.saved.id,
        "database": place.database,
        "from": place.collection,
        "to": to,
    });
    if let (Some(tab), Some(fields)) = (&place.tab, args.as_object_mut()) {
        fields.insert("tab".to_owned(), Json::from(tab.id.as_str()));
    }
    AppStep {
        text: text::rename_collection::move_step(
            &namespace_of(&place.database, &place.collection),
            &namespace_of(&place.database, to),
        ),
        on_failure: None,
        group: None,
        action: "manage.rename-collection".to_owned(),
        args,
    }
}

/// Feature: manage.rename-collection — `db.orders.renameCollection("orders_2024")`, then what Datardo keeps moves.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.rename-collection needs a connection."));
    };
    if started.connection.saved.read_only {
        return Ok(refuse("manage.rename-collection/read-only", text::read_only(&started.connection.saved.name)));
    }
    if started.view == Some(true) {
        return Ok(refuse("manage.rename-collection/view", text::rename_collection::VIEW));
    }
    if let Some(picking) = pick_collection(&started, answers, text::rename_collection::PICK_TITLE, &["collection"]) {
        return Ok(picking);
    }
    let place = known_place(started)?;
    if !answers.contains_key("collections") {
        return Ok(collections_need(&place, "collections"));
    }
    let others: Vec<String> = collection_entries(answers, "collections")
        .into_iter()
        .map(|entry| entry.name)
        .filter(|name| name != &place.collection)
        .collect();
    Ok(renamed(&place, &others, trimmed_answer(answers, NAME_KEY)))
}

fn renamed(place: &KnownPlace, others: &[String], to: Option<String>) -> Outcome {
    let Some(to) = to else {
        return rename_question(place, others, None, None);
    };
    let title = text::rename_collection::title(&namespace_of(&place.database, &place.collection));
    if to == place.collection {
        return run(app_plan(&title, vec![], vec![]));
    }
    let problem = name_error(NameKind::Collection, &to)
        .or_else(|| others.contains(&to).then(|| text::names::RENAME_EXISTS.to_owned()));
    if problem.is_some() {
        return rename_question(place, others, Some(&to), problem);
    }
    let request =
        mongo_request(&place.database, Some(&place.collection), "renameCollection", vec![Json::from(to.as_str())]);
    run(Plan {
        title,
        steps: vec![
            Step::Engine(write_step(place, request, &database_target(place, &place.database))),
            Step::App(move_step(place, &to)),
        ],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(place.connection.saved.id.clone()) },
            After::Notify {
                level: Level::Success,
                text: text::rename_collection::renamed(
                    &namespace_of(&place.database, &place.collection),
                    &namespace_of(&place.database, &to),
                ),
                actions: None,
                details: None,
                element: None,
            },
        ],
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.rename-collection", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, decided, plan_of, question_of, steps_of};
    use crate::manage::testing::{collection_tab, listed, manage_context, started};
    use datardo_shared::target::Target;

    fn context() -> Context {
        manage_context("manage.rename-collection", vec![], None)
    }

    fn collections() -> Json {
        listed(&[("orders", "collection"), ("users", "collection"), ("recent", "view")])
    }

    fn on_orders(more: Json) -> Answers {
        started(json!({ "database": "shop", "collection": "orders" }), more)
    }

    fn planned(context: &Context, answers: &Answers) -> Json {
        decided(plan(context, answers))
    }

    mod manage_rename_collection {
        use super::*;

        #[test]
        fn reads_the_collections_then_asks_the_new_name_filled_with_the_current_one() {
            assert_match(
                &planned(&context(), &on_orders(json!({}))),
                &json!({ "need": { "key": "collections", "read": "tree.list-collections" } }),
            );
            let question = question_of(&planned(&context(), &on_orders(json!({ "collections": collections() }))));
            assert_eq!(question["title"], "Rename collection shop.orders");
            assert_eq!(question["button"], "Rename");
            assert_match(&question["fields"][0], &json!({ "key": "name", "label": "New name", "default": "orders" }));
            assert!(question["fields"][0]["rules"].as_array().unwrap().contains(&json!({
                "kind": "not-one-of",
                "values": ["users", "recent"],
                "message": "A collection with this name already exists",
            })));
        }

        #[test]
        fn renames_nothing_and_sends_nothing_for_the_same_name() {
            let same =
                plan_of(&planned(&context(), &on_orders(json!({ "collections": collections(), "name": " orders " }))));
            assert_eq!(same["steps"], json!([]));
            assert_eq!(same["danger"], json!({ "kind": "none" }));
        }

        #[test]
        fn renames_then_moves_what_datardo_keeps_and_the_open_tab_to_the_new_name() {
            let tabbed = manage_context("manage.rename-collection", vec![collection_tab(4, "orders", false)], None);
            let renamed = planned(&tabbed, &on_orders(json!({ "collections": collections(), "name": "orders_2024" })));
            assert_eq!(
                steps_of(&renamed),
                [
                    "db.orders.renameCollection(\"orders_2024\")",
                    "move what Datardo keeps for shop.orders to shop.orders_2024"
                ]
            );
            let renamed = plan_of(&renamed);
            assert_match(
                &renamed["steps"][1],
                &json!({
                    "kind": "app",
                    "action": "manage.rename-collection",
                    "args": { "connection": "c-local", "database": "shop", "from": "orders", "to": "orders_2024", "tab": "t4" },
                }),
            );
            assert!(renamed["steps"][0].get("onFailure").is_none());
            assert_eq!(renamed["after"][0], json!({ "kind": "refresh", "connection": "c-local" }));
        }

        #[test]
        fn does_not_open_a_tab_that_was_not_open() {
            let renamed = plan_of(&planned(
                &context(),
                &on_orders(json!({ "collections": collections(), "name": "orders_2024" })),
            ));
            assert!(renamed["steps"][1]["args"].get("tab").is_none());
        }

        #[test]
        fn asks_again_for_a_name_that_exists_or_that_manage_name_rules_refuses() {
            let exists =
                question_of(&planned(&context(), &on_orders(json!({ "collections": collections(), "name": "users" }))));
            assert_eq!(exists["text"], "A collection with this name already exists");
            let reserved = question_of(&planned(
                &context(),
                &on_orders(json!({ "collections": collections(), "name": "system.x" })),
            ));
            assert_eq!(reserved["text"], "Names starting with \"system.\" are reserved");
            assert_match(&reserved["fields"][0], &json!({ "default": "system.x" }));
        }

        #[test]
        fn refuses_a_view_with_views_cannot_be_renamed() {
            let refusal = json!({ "kind": "refuse", "code": "manage.rename-collection/view", "message": "Views cannot be renamed." });
            assert_eq!(
                planned(
                    &context(),
                    &started(json!({ "database": "shop", "collection": "recent", "view": true }), json!({}))
                ),
                refusal
            );
            assert_eq!(
                planned(
                    &context(),
                    &started(
                        json!({ "database": "shop", "collection": "recent" }),
                        json!({ "collections": collections() })
                    )
                ),
                refusal
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_before_asking_anything() {
            assert_eq!(
                planned(
                    &context(),
                    &started(
                        json!({ "database": "shop", "collection": "orders", "connection": "c-production" }),
                        json!({})
                    )
                ),
                json!({
                    "kind": "refuse",
                    "code": "manage.rename-collection/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }

        #[test]
        fn from_go_to_renames_the_collection_of_the_active_tab() {
            let go_to =
                manage_context("manage.rename-collection", vec![collection_tab(2, "users", false)], Some(Target::App));
            let answers = crate::connection::testing::answers(json!({ "collections": collections() }));
            let question = question_of(&planned(&go_to, &answers));
            assert_eq!(question["title"], "Rename collection shop.users");
        }
    }
}
