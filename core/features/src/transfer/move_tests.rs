//! The tests of `transfer.move`, one or more for each acceptance line its core decides.

#![allow(clippy::unwrap_used, clippy::panic, reason = "what a test does not expect fails it")]

use super::*;
use crate::transfer::paste::summary::paste_summary;
use crate::transfer::paste::tests::{collections, details, listed, on_database, state_holding};
use crate::transfer::testing::{adding, context_on, mongo_of, plan_of};
use datardo_shared::feed::{FailedGroup, FedEnd, FedIndexes, FedTotals};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};

fn cut(connection: &str, names: &[(&str, bool)]) -> Json {
    let mut held = collections(connection, names);
    held["cut"] = Json::Bool(true);
    held
}

fn moving(target: Target, held: Json, more: &[(&str, Json)]) -> Outcome {
    let context = context_on(target, "transfer.move", state_holding(held));
    plan(&context, &adding(&Answers::new(), more)).unwrap()
}

fn methods(plan: &Plan) -> Vec<String> {
    plan.steps
        .iter()
        .map(|step| match step {
            Step::Engine(_) => mongo_of(Some(step)).method,
            Step::App(step) => step.action.clone(),
            Step::File(_) => String::new(),
        })
        .collect()
}

fn people() -> [(&'static str, Json); 2] {
    [("listed", listed(&[("people", "collection")], &[])), ("details", details(&[("people", 4.0)]))]
}

#[test]
fn people_moved_to_crm_on_the_same_connection_is_renamed_by_the_server_with_no_insert() {
    let moved = plan_of(Ok(moving(on_database("c-local", "crm"), cut("c-local", &[("people", false)]), &people())));
    let Some(Step::Engine(first)) = moved.steps.first() else { panic!("an engine step") };
    assert_eq!(
        first.text,
        r#"db.adminCommand({ renameCollection: "shop.people", to: "crm.people", dropTarget: false })"#
    );
    assert_eq!(methods(&moved), ["runCommand", "transfer.move-kept", "tree.empty-clipboard"]);
}

#[test]
fn moved_to_another_connection_a_collection_is_copied_whole_then_dropped_in_its_group() {
    let moved = plan_of(Ok(moving(on_database("c-staging", "crm"), cut("c-local", &[("people", false)]), &people())));
    let all = methods(&moved);
    assert_eq!(&all[..3], ["createCollection", "insertMany", "createIndexes"]);
    let Some(Step::Engine(fed)) = moved.steps.get(1) else { panic!("an engine step") };
    assert!(fed.fed.as_ref().unwrap().whole);
    let drop = moved.steps.iter().find(|step| matches!(step, Step::Engine(_)) && mongo_of(Some(step)).method == "drop");
    let Some(Step::Engine(drop)) = drop else { panic!("a drop") };
    assert_eq!((drop.connection.as_str(), drop.group.as_deref()), ("c-local", Some("people")));
    let context = context_on(on_database("c-staging", "crm"), "transfer.move", state_holding(Json::Null));
    let error = "1 documents were not written: E121".to_owned();
    let totals = FedTotals {
        milliseconds: 1000.0,
        steps: vec![],
        indexes: FedIndexes::default(),
        ended: FedEnd::Done,
        error: None,
        recorded: 0,
        not_recorded: None,
        failed_groups: vec![FailedGroup { group: "people".to_owned(), error }],
    };
    let said = to_json(&paste_summary(&context, &moved, &totals, text::MOVED));
    let said = said[0]["text"].as_str().unwrap().to_owned();
    assert!(said.ends_with("people stays in Local › shop: 1 documents were not written: E121."), "{said}");
}

#[test]
fn with_skip_a_collection_that_exists_stays_in_both_places() {
    let answers = [
        ("listed", listed(&[("orders", "collection"), ("people", "collection")], &[("orders", "collection")])),
        ("mode", json!("skip")),
        ("details", details(&[("people", 4.0)])),
    ];
    let held = cut("c-local", &[("orders", false), ("people", false)]);
    let moved = plan_of(Ok(moving(on_database("c-local", "crm"), held, &answers)));
    let groups: Vec<String> = moved.steps.iter().filter_map(|step| step.group().map(str::to_owned)).collect();
    assert!(!groups.is_empty() && groups.iter().all(|group| group == "people"));
}

#[test]
fn a_moved_view_is_created_in_the_destination_then_dropped_from_the_source() {
    let answers = [("listed", listed(&[("orders", "collection"), ("paid", "view")], &[])), ("details", details(&[]))];
    let moved = plan_of(Ok(moving(on_database("c-local", "crm"), cut("c-local", &[("paid", true)]), &answers)));
    let create = mongo_of(moved.steps.first());
    assert_eq!((create.database.as_str(), create.arguments[1]["viewOn"].as_str()), ("crm", Some("orders")));
    let drop = mongo_of(moved.steps.get(1));
    assert_eq!((drop.method.as_str(), drop.database.as_str()), ("drop", "shop"));
}

#[test]
fn what_datardo_keeps_follows_the_collection_and_its_tabs_are_closed_by_an_app_step() {
    let moved = plan_of(Ok(moving(on_database("c-local", "crm"), cut("c-local", &[("people", false)]), &people())));
    let Some(Step::App(kept)) = moved.steps.get(1) else { panic!("an app step") };
    assert_eq!(kept.text, "move what Datardo keeps for shop.people to crm.people");
    assert_eq!(kept.args["from"], json!({ "connection": "c-local", "database": "shop", "collection": "people" }));
    assert_eq!(kept.args["to"], json!({ "connection": "c-local", "database": "crm", "collection": "people" }));
    assert!(to_json(&moved.danger)["text"].as_str().unwrap().contains(move_text::TABS_CLOSED));
}

#[test]
fn a_database_moved_whole_is_dropped_from_its_connection_when_left_empty() {
    let held = json!({ "connection": "c-local", "kind": "databases", "databases": ["shop"], "cut": true });
    let target = Target::Connection { connection: ConnectionId::from("c-staging") };
    let answers = [
        ("destination-databases", json!([])),
        ("name", json!("shop")),
        ("listed", listed(&[("people", "collection")], &[])),
        ("details", details(&[("people", 4.0)])),
    ];
    let moved = plan_of(Ok(moving(target, held, &answers)));
    let all = methods(&moved);
    let last: Vec<&str> = all.iter().rev().take(3).rev().map(String::as_str).collect();
    assert_eq!(last, ["transfer.drop-emptied-database", "transfer.move-database-kept", "tree.empty-clipboard"]);
}

#[test]
fn people_pasted_on_its_own_database_is_already_there() {
    let refused = to_json(&moving(on_database("c-local", "shop"), cut("c-local", &[("people", false)]), &[]));
    assert_eq!(refused["code"], "transfer.move/same-place");
    assert_eq!(refused["message"], "people is already in Local › shop.");
}

#[test]
fn a_rename_on_the_same_connection_names_no_collection_to_publish_and_a_copy_is_published() {
    let same = plan_of(Ok(moving(on_database("c-local", "crm"), cut("c-local", &[("people", false)]), &people())));
    assert!(mongo_of(same.steps.first()).collection.is_none());
    let other = plan_of(Ok(moving(on_database("c-staging", "crm"), cut("c-local", &[("people", false)]), &people())));
    assert!(other.publishes);
}

#[test]
fn the_time_series_collection_weather_is_copied_then_dropped_with_its_timeseries_options() {
    let mut listed = listed(&[("weather", "timeseries")], &[]);
    listed["sources"][0]["options"] = json!({ "timeseries": { "timeField": "at" } });
    let answers = [("listed", listed), ("details", details(&[("weather", 3.0)]))];
    let moved = plan_of(Ok(moving(on_database("c-local", "crm"), cut("c-local", &[("weather", false)]), &answers)));
    let create = mongo_of(moved.steps.first());
    assert_eq!(create.arguments[1], json!({ "timeseries": { "timeField": "at" } }));
    assert!(methods(&moved).contains(&"drop".to_owned()));
}

#[test]
fn says_production_is_read_only_both_ways() {
    let to = to_json(&moving(on_database("c-prod", "shop"), cut("c-local", &[("people", false)]), &[]));
    assert_eq!(to["message"], "The connection Production is read-only: nothing can be moved to it.");
    let from = to_json(&moving(on_database("c-local", "crm"), cut("c-prod", &[("people", false)]), &[]));
    assert_eq!(from["message"], "The connection Production is read-only: nothing can be moved from it.");
}
