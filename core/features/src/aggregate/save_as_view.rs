//! Ported from `src/features/aggregate/save-as-view.ts`
//! Feature: aggregate.save-as-view
//!
//! Creates a view on the collection (or on the view) of the tab whose definition is the pipeline up to the stage
//! shown, without its disabled stages: `db.createView("paid_orders", "orders", [ … ])`. It asks the name in **Save
//! pipeline as view**, checked as a collection name is (`manage.name-rules`) and against the names of the database,
//! read with `palette.find-collections`. A pipeline that writes cannot be a view.

use super::build::built_pipeline;
use super::edit_as_text::stages_of_editor;
use super::text;
use super::types::{PipelinePlace, collection_target, editor_of, editor_plan, makers_of, place_of, up_to_index};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Decided, EngineStep, Level, NO_DANGER, NotificationAction, OperationFeature, Outcome,
    Plan, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// The entries of what `palette.find-collections` read: `names.names`, when it is a list.
fn entries_of(names: Option<&Json>) -> Option<&Vec<Json>> {
    names.and_then(Json::as_object).and_then(|names| names.get("names")).and_then(Json::as_array)
}

/// The names of the collections and views of a database, from what `palette.find-collections` read.
#[must_use]
pub fn taken_names(names: Option<&Json>, database: &str) -> Vec<String> {
    let Some(list) = entries_of(names) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Json::as_object)
        .flat_map(|each| {
            let name = match each.get("name") {
                Some(Json::String(name)) if each.get("database").and_then(Json::as_str) == Some(database) => name,
                _ => return Vec::new(),
            };
            if each.get("kind").and_then(Json::as_str) == Some("bucket") {
                vec![format!("{name}.files"), format!("{name}.chunks")]
            } else {
                vec![name.clone()]
            }
        })
        .collect()
}

/// The question of the name: **Save pipeline as view**, with the rules of a collection name.
#[must_use]
pub fn name_question(place: &PipelinePlace, stages: usize, taken: Vec<String>) -> Question {
    let pattern =
        |pattern: &str, message: &str| TextRule::Pattern { pattern: pattern.to_owned(), message: message.to_owned() };
    Question {
        title: text::save_as_view::TITLE.to_owned(),
        text: None,
        button: text::save_as_view::BUTTON.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "name".to_owned(),
            label: text::save_as_view::field(&place.collection, stages),
            default: None,
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![
                TextRule::NotEmpty { message: text::errors::NAME_EMPTY.to_owned() },
                pattern("^[^$\\u0000]*$", text::errors::NAME_DOLLAR),
                pattern("^(?!\\s*system\\.)", text::errors::NAME_SYSTEM),
                pattern("^\\s*[^.\\s](.*[^.\\s])?\\s*$", text::errors::NAME_DOT),
                TextRule::NotOneOf { values: taken, message: text::errors::NAME_TAKEN.to_owned() },
            ]),
        })],
        element: None,
        about: None,
        key: None,
    }
}

/// `db.createView("<name>", "<collection>", [ … ])`.
#[must_use]
pub fn create_view_request(place: &PipelinePlace, name: &str, pipeline: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: place.database.clone(),
        collection: None,
        method: "createView".to_owned(),
        arguments: vec![Json::from(name), Json::from(place.collection.as_str()), Json::Array(pipeline)],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

fn view_plan(place: &PipelinePlace, name: &str, pipeline: Vec<Json>) -> Outcome {
    let request = EngineRequest::Mongodb(create_view_request(place, name, pipeline));
    let target = collection_target(place);
    let step = EngineStep {
        text: step_text(StepToWrite::Engine(&request), Some(&target)),
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
    };
    let shows = json!({
        "kind": "collection",
        "connection": place.connection.as_str(),
        "database": place.database,
        "collection": name,
        "view": true,
    });
    let open = NotificationAction {
        label: text::results::OPEN_VIEW.to_owned(),
        element: None,
        feature: FeatureId::from("tab.open"),
        target,
        args: Some(json!({ "shows": shows })),
    };
    let after = vec![
        After::Refresh { connection: Some(place.connection.clone()) },
        After::Notify {
            level: Level::Success,
            text: text::results::created_view(&format!("{}.{name}", place.database)),
            actions: Some(vec![open]),
            details: None,
            element: None,
        },
    ];
    run(Plan {
        title: text::save_as_view::PLAN.to_owned(),
        steps: vec![Step::Engine(step)],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::save_as_view::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

/// Asks the name of the view, then creates it.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::save_as_view::PLAN, vec![], vec![])));
    };
    if place.read_only {
        return Ok(refuse("aggregate.save-as-view/read-only", text::errors::read_only(&place.connection_name)));
    }
    let editor = editor_of(context, answers);
    let read = match stages_of_editor(&editor, &mut makers_of(context)) {
        Ok(read) => read,
        Err(message) => return Ok(refuse("aggregate.save-as-view/invalid-text", message)),
    };
    #[allow(clippy::cast_possible_wrap)]
    let up_to = if editor.text.is_none() { up_to_index(&editor) } else { read.stages.len() as i64 - 1 };
    let built = match built_pipeline(&read.stages, up_to, &mut makers_of(context)) {
        Ok(built) => built,
        Err(error) => return Ok(refuse("aggregate.save-as-view/invalid-stage", error.message)),
    };
    if let Some(writes) = &built.writes {
        return Ok(refuse("aggregate.save-as-view/writes", text::errors::view_writes(&writes.name)));
    }
    if !answers.contains_key("names") {
        return Ok(need_read(
            "names",
            "palette.find-collections",
            json!({ "connection": place.connection.as_str(), "databases": [place.database] }),
        ));
    }
    let Some(Json::String(name)) = answers.get("name") else {
        let taken = taken_names(answers.get("names"), &place.database);
        return Ok(ask(name_question(&place, built.pipeline.len(), taken)));
    };
    Ok(view_plan(&place, js_trim(name), built.pipeline))
}

/// Feature: aggregate.save-as-view.
pub const SAVE_AS_VIEW: OperationFeature = OperationFeature { id: "aggregate.save-as-view", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_save_as_view {
        use super::super::*;
        use crate::aggregate::testing::{
            answered, context_on, editor_of, found_names as names, off, outcome_json, plan_of, question_of, stage,
        };
        use crate::aggregate::types::PipelineEditor;
        use crate::connection::testing::assert_match;
        use datardo_shared::json::to_json;

        fn sorted() -> PipelineEditor {
            editor_of(vec![stage("$match", "{ status: \"paid\" }"), stage("$sort", "{ createdAt: -1 }")], None)
        }

        fn saved(editor: &PipelineEditor, more: &Json, read_only: bool) -> Decided<Outcome> {
            plan(&context_on("aggregate.save-as-view", read_only), &answered(editor, more))
        }

        #[test]
        fn asks_the_name_then_creates_the_view_of_the_pipeline() {
            assert_match(
                &outcome_json(saved(&sorted(), &json!({}), false)),
                &json!({ "kind": "read", "need": { "key": "names", "read": "palette.find-collections" } }),
            );
            let asked = outcome_json(saved(&sorted(), &json!({ "names": names(&["orders"]) }), false));
            assert_match(&asked, &json!({ "kind": "ask" }));
            let plan = plan_of(saved(&sorted(), &json!({ "names": names(&["orders"]), "name": "paid_orders" }), false));
            assert_eq!(
                plan.steps[0].text(),
                "db.createView(\"paid_orders\", \"orders\", [{ $match: { status: \"paid\" } }, { $sort: { createdAt: -1 } }])"
            );
            assert!(plan.after.iter().any(|each| matches!(each, After::Refresh { .. })));
        }

        #[test]
        fn says_how_many_stages_the_view_holds() {
            let question = question_of(saved(&sorted(), &json!({ "names": names(&[]) }), false));
            assert_match(&to_json(&question.fields[0]), &json!({ "label": "Name of the view on orders (2 stages)" }));
            let one = question_of(saved(
                &editor_of(vec![stage("$limit", "1")], None),
                &json!({ "names": names(&[]) }),
                false,
            ));
            assert_match(&to_json(&one.fields[0]), &json!({ "label": "Name of the view on orders (1 stage)" }));
        }

        #[test]
        fn does_not_take_the_name_of_a_collection_that_exists() {
            let question = question_of(saved(&sorted(), &json!({ "names": names(&["orders", "archive"]) }), false));
            let Field::Text(field) = &question.fields[0] else { panic!("Expected a text field") };
            let rules = field.rules.clone().unwrap_or_default();
            assert!(rules.contains(&TextRule::NotOneOf {
                values: vec!["orders".to_owned(), "archive".to_owned()],
                message: "A collection or view with this name already exists".to_owned(),
            }));
        }

        #[test]
        fn holds_the_stages_up_to_the_one_shown_without_the_disabled_ones() {
            let editor = editor_of(
                vec![stage("$match", "{}"), off("$limit", "1"), stage("$sort", "{ a: 1 }"), stage("$skip", "1")],
                Some(2),
            );
            let plan = plan_of(saved(&editor, &json!({ "names": names(&[]), "name": "v" }), false));
            assert_match(
                &to_json(&plan.steps[0]),
                &json!({ "request": { "arguments": ["v", "orders",
                    [{ "$match": {} }, { "$sort": { "a": { "$numberInt": "1" } } }]] } }),
            );
        }

        #[test]
        fn refuses_a_pipeline_that_writes_without_asking_the_name() {
            let paid_out = editor_of(vec![stage("$match", "{ status: \"paid\" }"), stage("$out", "\"x\"")], None);
            assert_eq!(
                outcome_json(saved(&paid_out, &json!({}), false)),
                json!({ "kind": "refuse", "code": "aggregate.save-as-view/writes",
                    "message": "A view can't contain $out: select an earlier stage." })
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection() {
            assert_eq!(
                outcome_json(saved(&sorted(), &json!({}), true)),
                json!({ "kind": "refuse", "code": "aggregate.save-as-view/read-only",
                    "message": "The connection Production is read-only." })
            );
        }

        #[test]
        fn offers_open_view_in_its_notification() {
            let plan = plan_of(saved(&sorted(), &json!({ "names": names(&[]), "name": "paid_orders" }), false));
            let notify = plan.after.iter().find(|each| matches!(each, After::Notify { .. })).unwrap();
            assert_match(&to_json(notify), &json!({ "actions": [{ "label": "Open view", "feature": "tab.open" }] }));
        }

        #[test]
        fn creates_a_view_with_create_view() {
            let place = PipelinePlace {
                connection: "c".into(),
                connection_name: "L".to_owned(),
                read_only: false,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: false,
                tab: None,
            };
            assert_match(
                &to_json(&create_view_request(&place, "v", vec![])),
                &json!({ "method": "createView", "arguments": ["v", "orders", []] }),
            );
        }
    }
}
