//! The tests of `transfer.paste`, one or more for each acceptance line its core decides.

#![allow(clippy::unwrap_used, clippy::panic, reason = "what a test does not expect fails it")]

use super::summary::paste_summary;
use super::*;
use crate::transfer::testing::{adding, context_on, default_state, mongo_of, next, plan_of};
use datardo_shared::feature::{Answers, Step};
use datardo_shared::feed::{FailedGroup, FedEnd, FedIndexes, FedStepTotals, FedTotals};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::to_json;
use datardo_shared::state::AppState;
use datardo_shared::target::Target;

/// The state with Local, Production (read-only) and Staging connected, and the tree clipboard holding `held`.
pub(crate) fn state_holding(held: Json) -> AppState {
    let mut state = default_state();
    state.runner.remembered = state.runner.remembered.with("tree.copy", held);
    state
}

pub(crate) fn collections(connection: &str, names: &[(&str, bool)]) -> Json {
    let collections: Vec<Json> = names.iter().map(|(name, view)| json!({ "name": name, "view": view })).collect();
    json!({ "connection": connection, "kind": "collections", "database": "shop", "collections": collections })
}

pub(crate) fn on_database(connection: &str, database: &str) -> Target {
    Target::Database { connection: ConnectionId::from(connection), database: database.to_owned() }
}

pub(crate) fn listed(sources: &[(&str, &str)], existing: &[(&str, &str)]) -> Json {
    let entry = |(name, kind): &(&str, &str)| {
        let options = if *kind == "view" {
            json!({ "viewOn": "orders", "pipeline": [{ "$match": { "paid": true } }] })
        } else {
            json!({ "validator": { "total": { "$gte": 0 } } })
        };
        json!({ "name": name, "type": kind, "options": options })
    };
    json!({
        "sources": sources.iter().map(entry).collect::<Vec<_>>(),
        "existing": existing.iter().map(entry).collect::<Vec<_>>(),
    })
}

pub(crate) fn details(names: &[(&str, f64)]) -> Json {
    let indexes = json!([
        { "v": 2, "key": { "_id": 1 }, "name": "_id_" },
        { "v": 2, "key": { "day": 1 }, "name": "day_1" },
        { "v": 2, "key": { "total": -1 }, "name": "total_-1" },
    ]);
    let all: serde_json::Map<String, Json> =
        names.iter().map(|(name, count)| ((*name).to_owned(), json!({ "indexes": indexes, "count": count }))).collect();
    Json::Object(all)
}

fn answered(more: &[(&str, Json)]) -> Answers {
    adding(&Answers::new(), more)
}

fn pasting_on(target: Target, state: AppState, answers: &Answers) -> Outcome {
    plan(&context_on(target, "transfer.paste", state), answers).unwrap()
}

fn engine_requests(plan: &Plan) -> Vec<(String, String, Option<String>)> {
    plan.steps
        .iter()
        .map(|step| {
            let request = mongo_of(Some(step));
            (request.method, request.collection.unwrap_or_default(), step.group().map(str::to_owned))
        })
        .collect()
}

fn text_of(plan: &Plan) -> String {
    to_json(&plan.danger)["text"].as_str().unwrap_or_default().to_owned()
}

fn totals(steps: Vec<FedStepTotals>, failed_groups: Vec<FailedGroup>, ended: FedEnd) -> FedTotals {
    FedTotals {
        milliseconds: 1250.0,
        steps,
        indexes: FedIndexes::default(),
        ended,
        error: None,
        recorded: 0,
        not_recorded: None,
        failed_groups,
    }
}

fn counts(collection: &str, inserted: u64) -> FedStepTotals {
    FedStepTotals {
        database: "crm".to_owned(),
        collection: collection.to_owned(),
        read: inserted,
        inserted,
        duplicates: 0,
        failed: 0,
        first_error: None,
        first_other_error: None,
    }
}

mod transfer_paste {
    use super::*;

    #[test]
    fn a_database_pasted_on_its_own_connection_proposes_shop_copy_and_copies_collections_indexes_and_views() {
        let held = json!({ "connection": "c-local", "kind": "databases", "databases": ["shop"] });
        let target = Target::Connection { connection: ConnectionId::from("c-local") };
        let databases = json!([{ "name": "shop" }, { "name": "crm" }]);
        let asked = pasting_on(
            target.clone(),
            state_holding(held.clone()),
            &answered(&[("destination-databases", databases.clone())]),
        );
        let question = to_json(&asked);
        assert_eq!(question["question"]["title"], "Paste the database shop on Local");
        assert_eq!(question["question"]["fields"][0]["default"], "shop_copy");
        assert_eq!(question["question"]["fields"][0]["label"], text::DATABASE_NAME_LABEL);
        let answers = answered(&[
            ("destination-databases", databases),
            ("name", json!("shop_copy")),
            ("listed", listed(&[("orders", "collection"), ("paid", "view")], &[])),
            ("details", details(&[("orders", 120.0)])),
        ]);
        let pasted = plan_of(plan(&context_on(target, "transfer.paste", state_holding(held)), &answers));
        let requests = engine_requests(&pasted);
        let group = Some("orders".to_owned());
        assert_eq!(requests[0], ("createCollection".to_owned(), String::new(), group.clone()));
        assert_eq!(requests[1], ("insertMany".to_owned(), "orders".to_owned(), group.clone()));
        assert_eq!(requests[2].0, "createIndexes");
        assert_eq!(requests[4], ("createCollection".to_owned(), String::new(), Some("paid".to_owned())));
        let view = mongo_of(pasted.steps.get(4));
        assert_eq!(view.database, "shop_copy");
        assert_eq!(view.arguments[1], json!({ "viewOn": "orders", "pipeline": [{ "$match": { "paid": true } }] }));
        let options = mongo_of(pasted.steps.first());
        assert_eq!(options.arguments[1], json!({ "validator": { "total": { "$gte": 0 } } }));
    }

    #[test]
    fn orders_pasted_on_its_own_database_becomes_orders_copy_with_its_two_indexes_asking_nothing_else() {
        let held = collections("c-local", &[("orders", false)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection")], &[("orders", "collection")])),
            ("details", details(&[("orders", 120.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-local", "shop"), state_holding(held), &answers)));
        let requests = engine_requests(&pasted);
        assert_eq!(requests[1].1, "orders_copy");
        assert_eq!(requests.iter().filter(|each| each.0 == "createIndexes").count(), 2);
        assert!(text_of(&pasted).starts_with("Paste shop.orders from Local into Local › shop?\norders → orders_copy"));
    }

    #[test]
    fn a_collection_and_a_view_pasted_on_crm_say_pasted_1_collection_and_1_view() {
        let held = collections("c-local", &[("orders", false), ("paid", true)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection"), ("paid", "view")], &[])),
            ("details", details(&[("orders", 2500.0)])),
        ]);
        let context = context_on(on_database("c-local", "crm"), "transfer.paste", state_holding(held));
        let pasted = plan_of(plan(&context, &answers));
        let said =
            paste_summary(&context, &pasted, &totals(vec![counts("orders", 2500)], vec![], FedEnd::Done), "Pasted");
        assert_eq!(
            to_json(&said)[0]["text"],
            "Pasted 1 collection (2,500 documents) and 1 view into Local › crm in 1.3 s."
        );
    }

    #[test]
    fn orders_of_local_pasted_on_staging_asks_paste_shop_orders_from_local_into_staging_crm() {
        let held = collections("c-local", &[("orders", false)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection")], &[])),
            ("details", details(&[("orders", 10.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        assert!(text_of(&pasted).starts_with("Paste shop.orders from Local into Staging › crm?"));
        let fed = mongo_of(pasted.steps.get(1));
        assert_eq!(fed.database, "crm");
        let Some(Step::Engine(step)) = pasted.steps.get(1) else { panic!("an engine step") };
        assert_eq!(step.connection.as_str(), "c-staging");
        assert_eq!(to_json(&step.fed.as_ref().unwrap().feed)["connection"], "c-local");
    }

    #[test]
    fn the_heading_databases_of_staging_asks_the_database_shop_first_without_admin_local_config_then_new() {
        let held = collections("c-local", &[("orders", false)]);
        let databases = json!([{ "name": "admin" }, { "name": "crm" }, { "name": "local" }, { "name": "shop" }, { "name": "config" }]);
        let target = Target::Connection { connection: ConnectionId::from("c-staging") };
        let asked =
            to_json(&pasting_on(target, state_holding(held), &answered(&[("destination-databases", databases)])));
        assert_eq!(asked["question"]["title"], "Paste on Staging: database");
        let labels: Vec<&str> = asked["question"]["fields"][0]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|each| each["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["shop", "crm", "New database…"]);
    }

    #[test]
    fn append_adds_to_orders_and_people_leaves_the_view_paid_and_says_one_existing_one_skipped() {
        let held = collections("c-local", &[("orders", false), ("paid", true), ("people", false)]);
        let existing = [("orders", "collection"), ("paid", "view"), ("people", "collection")];
        let listed = listed(&[("orders", "collection"), ("paid", "view"), ("people", "collection")], &existing);
        let state = || state_holding(held.clone());
        let asked =
            to_json(&pasting_on(on_database("c-staging", "crm"), state(), &answered(&[("listed", listed.clone())])));
        assert_eq!(asked["question"]["title"], "3 of the 3 collections exist in Staging › crm");
        let answers = answered(&[
            ("listed", listed),
            ("mode", json!("append")),
            ("details", details(&[("orders", 5.0), ("people", 2.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state(), &answers)));
        let requests = engine_requests(&pasted);
        assert!(requests.iter().all(|each| each.0 != "createCollection" && each.0 != "drop"));
        assert_eq!(requests.iter().filter(|each| each.0 == "insertMany").count(), 2);
        assert!(text_of(&pasted).contains("\n1 existing one skipped.\n"));
    }

    #[test]
    fn drop_and_recreate_says_dropped_first_and_asks_to_type_the_destination_database() {
        let held = collections("c-local", &[("orders", false), ("paid", true)]);
        let answers = answered(&[
            (
                "listed",
                listed(&[("orders", "collection"), ("paid", "view")], &[("orders", "collection"), ("paid", "view")]),
            ),
            ("mode", json!("drop")),
            ("details", details(&[("orders", 5.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        assert!(text_of(&pasted).contains("Dropped first: orders, paid. That can't be undone."));
        assert_eq!(to_json(&pasted.danger)["name"], "crm");
        assert_eq!(engine_requests(&pasted)[0].0, "drop");
    }

    #[test]
    fn the_documents_are_read_with_their_bson_types_from_a_feed_of_the_source() {
        let held = collections("c-local", &[("orders", false)]);
        let answers =
            answered(&[("listed", listed(&[("orders", "collection")], &[])), ("details", details(&[("orders", 3.0)]))]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        let Some(Step::Engine(step)) = pasted.steps.get(1) else { panic!("an engine step") };
        assert_eq!(to_json(&step.fed.as_ref().unwrap().feed)["kind"], "query");
    }

    #[test]
    fn a_collection_that_fails_is_named_with_its_error_and_each_collection_is_a_group_of_its_own() {
        let held = collections("c-local", &[("orders", false), ("people", false)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection"), ("people", "collection")], &[])),
            ("details", details(&[("orders", 5.0), ("people", 2.0)])),
        ]);
        let context = context_on(on_database("c-staging", "crm"), "transfer.paste", state_holding(held));
        let pasted = plan_of(plan(&context, &answers));
        let groups: Vec<Option<String>> = engine_requests(&pasted).into_iter().map(|each| each.2).collect();
        assert!(groups.iter().all(Option::is_some));
        let failed = vec![FailedGroup { group: "orders".to_owned(), error: "not authorized".to_owned() }];
        let said = paste_summary(&context, &pasted, &totals(vec![counts("people", 2)], failed, FedEnd::Done), "Pasted");
        assert_eq!(
            to_json(&said)[0]["text"],
            "Pasted 1 collection (2 documents) into Staging › crm in 1.3 s. orders failed: not authorized."
        );
        assert_eq!(to_json(&said)[0]["level"], "warning");
    }

    #[test]
    fn the_views_come_after_the_collections_and_cancel_says_what_stays() {
        let held = collections("c-local", &[("paid", true), ("orders", false)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection"), ("paid", "view")], &[])),
            ("details", details(&[("orders", 5.0)])),
        ]);
        let context = context_on(on_database("c-staging", "crm"), "transfer.paste", state_holding(held));
        let pasted = plan_of(plan(&context, &answers));
        assert_eq!(engine_requests(&pasted).last().unwrap().2.as_deref(), Some("paid"));
        let said =
            paste_summary(&context, &pasted, &totals(vec![counts("orders", 3)], vec![], FedEnd::Cancelled), "Pasted");
        assert_eq!(to_json(&said)[1]["text"], "Paste cancelled after 3 documents; those stay in Staging › crm.");
    }

    #[test]
    fn says_production_is_read_only_and_pastes_nothing() {
        let held = collections("c-local", &[("orders", false)]);
        let refused = to_json(&pasting_on(on_database("c-prod", "shop"), state_holding(held), &Answers::new()));
        assert_eq!(refused["code"], "transfer.paste/read-only");
        assert_eq!(refused["message"], "The connection Production is read-only: nothing can be pasted on it.");
    }

    #[test]
    fn is_published_for_redis_oplog() {
        let held = collections("c-local", &[("orders", false)]);
        let answers =
            answered(&[("listed", listed(&[("orders", "collection")], &[])), ("details", details(&[("orders", 3.0)]))]);
        assert!(plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers))).publishes);
    }

    #[test]
    fn a_bucket_pasted_in_its_own_database_is_the_bucket_photos_copy() {
        let held = json!({ "connection": "c-local", "kind": "collections", "database": "shop", "collections": [
            { "name": "photos.files", "bucket": "photos" }, { "name": "photos.chunks", "bucket": "photos" },
        ] });
        let existing = [("photos.files", "collection"), ("photos.chunks", "collection")];
        let answers = answered(&[
            ("listed", listed(&existing, &existing)),
            ("details", details(&[("photos.files", 2.0), ("photos.chunks", 4.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-local", "shop"), state_holding(held), &answers)));
        let fed: Vec<String> =
            engine_requests(&pasted).into_iter().filter(|each| each.0 == "insertMany").map(|each| each.1).collect();
        assert_eq!(fed, ["photos_copy.files", "photos_copy.chunks"]);
    }

    #[test]
    fn records_one_operation_per_new_collection_which_its_undo_empties() {
        let held = collections("c-local", &[("orders", false)]);
        let answers =
            answered(&[("listed", listed(&[("orders", "collection")], &[])), ("details", details(&[("orders", 3.0)]))]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        assert_eq!(
            to_json(&pasted.undo),
            json!({ "keeps": { "kind": "per-collection", "operations": [{
                "kind": "inserted", "connection": "c-staging", "database": "crm", "collection": "orders",
                "title": "Paste Local › shop.orders",
            }] } })
        );
    }

    #[test]
    fn a_collection_written_with_replace_matching_is_recorded_with_the_documents_it_replaces() {
        let held = collections("c-local", &[("orders", false), ("people", false)]);
        let answers = answered(&[
            ("listed", listed(&[("orders", "collection"), ("people", "collection")], &[("orders", "collection")])),
            ("mode", json!("replace")),
            ("details", details(&[("orders", 3.0), ("people", 2.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        let operations = to_json(&pasted.undo)["keeps"]["operations"].clone();
        assert_eq!(operations[0]["kind"], "replaced");
        assert_eq!(operations[0]["collection"], "orders");
        assert_eq!(operations[1]["kind"], "inserted");
        assert_eq!(operations[1]["collection"], "people");
        assert!(!text_of(&pasted).contains("can't be undone"));
    }

    #[test]
    fn nodes_dragged_are_pasted_as_copy_takes_them_and_the_tree_clipboard_is_left_alone() {
        let held = collections("c-local", &[("people", false)]);
        let dragged = json!({ "dragged": { "connection": "c-local", "nodes": [{ "database": "shop", "collection": "orders" }] } });
        let answers = answered(&[
            ("args", dragged),
            ("listed", listed(&[("orders", "collection")], &[])),
            ("details", details(&[("orders", 3.0)])),
        ]);
        let pasted = plan_of(Ok(pasting_on(on_database("c-staging", "crm"), state_holding(held), &answers)));
        assert!(text_of(&pasted).starts_with("Paste shop.orders from Local into Staging › crm?"));
    }

    #[test]
    fn a_database_and_a_collection_dragged_together_or_collections_of_two_databases_are_refused() {
        let mixed = json!({ "dragged": { "connection": "c-local", "nodes": [
            { "database": "crm" }, { "database": "shop", "collection": "orders" },
        ] } });
        let refused = pasting_on(on_database("c-local", "shop"), default_state(), &answered(&[("args", mixed)]));
        assert_eq!(next(&refused), "refuse:transfer.paste/drag-mixed");
        assert_eq!(to_json(&refused)["message"], "Drag only databases or only collections at a time.");
        let several = json!({ "dragged": { "connection": "c-local", "nodes": [
            { "database": "crm", "collection": "contacts" }, { "database": "shop", "collection": "orders" },
        ] } });
        let refused = pasting_on(on_database("c-local", "store"), default_state(), &answered(&[("args", several)]));
        assert_eq!(next(&refused), "refuse:transfer.paste/drag-several-databases");
    }

    #[test]
    fn says_the_connection_of_what_was_copied_has_been_removed_and_nothing_on_the_clipboard() {
        let held = collections("c-gone", &[("orders", false)]);
        let refused = to_json(&pasting_on(on_database("c-staging", "crm"), state_holding(held), &Answers::new()));
        assert_eq!(refused["message"], "The connection of what was copied has been removed.");
        let empty = pasting_on(on_database("c-staging", "crm"), default_state(), &Answers::new());
        assert_eq!(next(&empty), "refuse:transfer.paste/empty");
    }

    #[test]
    fn the_next_copied_database_is_asked_for_after_the_first() {
        let held = json!({ "connection": "c-local", "kind": "databases", "databases": ["shop", "crm"] });
        let answers = answered(&[
            ("destination-databases", json!([{ "name": "shop" }])),
            ("name", json!("store")),
            ("listed", listed(&[("orders", "collection")], &[])),
            ("details", details(&[("orders", 3.0)])),
        ]);
        let target = Target::Connection { connection: ConnectionId::from("c-staging") };
        let pasted = plan_of(Ok(pasting_on(target, state_holding(held), &answers)));
        let after = to_json(&pasted.after);
        assert_eq!(after[1]["kind"], "start");
        assert_eq!(after[1]["args"]["dragged"]["databases"], json!(["crm"]));
    }
}
