//! Ported from `src/features/manage/edit-view.ts`
//! Feature: manage.edit-view
//!
//! Applies the source and the pipeline typed in the Definition section to the view, with `collMod`. Started by **Save**
//! with `{ connection, database, collection, definition }`, where `definition` is the editor's text as `query.parse`
//! read it.

use super::text;
use super::types::{
    ParsedText, database_target, known_place, mongo_request, namespace_of, object_value, parsed_answer, place_of,
    unknown_field, write_step,
};
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse,
    run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use serde_json::json;

/// The fields of a view's definition.
pub const VIEW_FIELDS: [&str; 2] = ["viewOn", "pipeline"];

/// A definition that can be applied, or why not.
#[derive(Clone, PartialEq, Debug)]
pub enum Checked {
    /// The definition.
    Definition {
        /// The source collection or view.
        view_on: String,
        /// The stages.
        pipeline: Vec<Json>,
    },
    /// Why it cannot be applied.
    Refuse(Outcome),
}

fn refused(outcome: Outcome) -> Checked {
    Checked::Refuse(outcome)
}

/// Feature: manage.edit-view — the definition typed, checked in the order of the card.
pub fn check_definition(answer: Option<&Json>, makers: &mut Makers<'_>) -> Checked {
    let value = match parsed_answer(answer, makers) {
        ParsedText::Invalid { message } => {
            return refused(refuse("manage.edit-view/invalid", text::definition::invalid(&message)));
        }
        ParsedText::Empty => None,
        ParsedText::Value { value } => Some(value),
    };
    let Some(value) = object_value(value.as_ref()) else {
        return refused(refuse("manage.edit-view/not-an-object", text::definition::NOT_AN_OBJECT));
    };
    let view_on = match value.get("viewOn") {
        Some(Json::String(view_on)) if !js_trim(view_on).is_empty() => view_on.clone(),
        _ => return refused(refuse("manage.edit-view/view-on", text::definition::VIEW_ON)),
    };
    let Some(Json::Array(pipeline)) = value.get("pipeline") else {
        return refused(refuse("manage.edit-view/pipeline", text::definition::PIPELINE));
    };
    if let Some(unknown) = unknown_field(value, &VIEW_FIELDS) {
        return refused(refuse("manage.edit-view/unknown-field", text::definition::unknown_view_field(&unknown)));
    }
    Checked::Definition { view_on, pipeline: pipeline.clone() }
}

/// Feature: manage.edit-view — `db.runCommand({ collMod: "recent", viewOn: "orders", pipeline: [ … ] })`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers).filter(|place| place.database.is_some() && place.collection.is_some());
    let Some(place) = place else {
        return Err(Failure::new("manage.edit-view needs { connection, database, collection, definition }."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("manage.edit-view/read-only", text::read_only(&place.connection.saved.name)));
    }
    let (view_on, pipeline) = match check_definition(place.args.get("definition"), &mut makers_of(context)) {
        Checked::Refuse(outcome) => return Ok(outcome),
        Checked::Definition { view_on, pipeline } => (view_on, pipeline),
    };
    let known = known_place(place)?;
    let namespace = namespace_of(&known.database, &known.collection);
    let command = json!({ "collMod": known.collection, "viewOn": view_on, "pipeline": pipeline });
    let request = mongo_request(&known.database, None, "runCommand", vec![command]);
    Ok(run(Plan {
        title: text::edit_view::title(&namespace),
        steps: vec![Step::Engine(write_step(&known, request, &database_target(&known, &known.database)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::edit_view::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: text::edit_view::saved(&namespace),
                actions: None,
                details: None,
                element: None,
            },
            After::Refresh { connection: Some(known.connection.saved.id.clone()) },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.edit-view", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, decided, plan_of, steps_of};
    use crate::manage::testing::{manage_context, started};

    fn planned_with(definition: Json, connection: &str) -> Json {
        let context = manage_context("manage.edit-view", vec![], None);
        let args = json!({
            "connection": connection,
            "database": "shop",
            "collection": "recent",
            "view": true,
            "definition": definition,
        });
        decided(plan(&context, &started(args, json!({}))))
    }

    mod manage_edit_view {
        use super::*;

        #[test]
        fn sends_coll_mod_with_the_new_pipeline() {
            let definition = json!({ "viewOn": "orders", "pipeline": [{ "$match": { "status": "new" } }] });
            let save = planned_with(json!({ "kind": "value", "value": definition }), "c-local");
            assert_eq!(
                steps_of(&save),
                [
                    "db.runCommand({ collMod: \"recent\", viewOn: \"orders\", pipeline: [{ $match: { status: \"new\" } }] })"
                ]
            );
            let save = plan_of(&save);
            assert_eq!(save["danger"], json!({ "kind": "none" }));
            assert_eq!(
                save["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Saved view shop.recent." })
            );
            assert!(save["undo"].get("cannot").is_some());
        }

        #[test]
        fn applies_values_written_in_mongosh_syntax_with_their_types() {
            let since = json!({ "$date": { "$numberLong": "1704067200000" } });
            let id = json!({ "$oid": "65f1c0de9a7b4e00012f3a2c" });
            let pipeline = json!([{ "$match": { "at": { "$gte": since }, "by": id } }]);
            let definition = json!({ "viewOn": "orders", "pipeline": pipeline });
            let save = plan_of(&planned_with(json!({ "kind": "value", "value": definition }), "c-local"));
            let step = &save["steps"][0];
            assert_match(
                &step["request"],
                &json!({
                    "method": "runCommand",
                    "arguments": [{ "collMod": "recent", "viewOn": "orders", "pipeline": pipeline }],
                }),
            );
            let text = step["text"].as_str().unwrap();
            assert!(text.contains("ISODate(\"2024-01-01T00:00:00.000Z\")"));
            assert!(text.contains("ObjectId(\"65f1c0de9a7b4e00012f3a2c\")"));
        }

        #[test]
        fn refuses_a_definition_without_pipeline_without_view_on_or_that_is_not_an_object() {
            assert_eq!(
                planned_with(json!("{ \"viewOn\": \"orders\" }"), "c-local"),
                json!({ "kind": "refuse", "code": "manage.edit-view/pipeline", "message": "pipeline: an array of stages" })
            );
            assert_eq!(
                planned_with(json!("{ \"pipeline\": [] }"), "c-local"),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-view/view-on",
                    "message": "viewOn: the name of the source collection or view",
                })
            );
            assert_eq!(
                planned_with(json!("[]"), "c-local"),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-view/not-an-object",
                    "message": "The definition must be an object",
                })
            );
        }

        #[test]
        fn refuses_another_field_naming_the_first() {
            let definition = json!({ "viewOn": "orders", "pipeline": [], "collation": { "locale": "en" } });
            assert_eq!(
                planned_with(json!({ "kind": "value", "value": definition }), "c-local"),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-view/unknown-field",
                    "message": "Unknown field collation: a view has viewOn and pipeline",
                })
            );
        }

        #[test]
        fn refuses_text_that_does_not_parse_with_the_parse_error() {
            assert_eq!(
                planned_with(json!({ "kind": "invalid", "message": "Unexpected token }" }), "c-local"),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-view/invalid",
                    "message": "Invalid definition: Unexpected token }",
                })
            );
        }

        #[test]
        fn refuses_a_save_through_a_connection_made_read_only_and_sends_nothing() {
            assert_eq!(
                planned_with(json!("{ \"viewOn\": \"orders\", \"pipeline\": [] }"), "c-production"),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-view/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }
    }
}
