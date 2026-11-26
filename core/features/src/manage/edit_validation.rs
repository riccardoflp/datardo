//! Ported from `src/features/manage/edit-validation.ts`
//! Feature: manage.edit-validation
//!
//! Applies the validator, the validation level and the validation action typed in the Validation section, with
//! `collMod`. Started by **Save** with `{ connection, database, collection, rules, view? }`, where `rules` is the
//! editor's text as `query.parse` read it.

use super::text;
use super::types::{
    JsonDocument, ParsedText, database_target, is_object_value, known_place, mongo_request, namespace_of, object_value,
    parsed_answer, place_of, unknown_field, write_step,
};
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse,
    run,
};
use datardo_shared::json::Json;

/// The fields of the validation rules, in the order they are sent.
pub const RULE_FIELDS: [&str; 3] = ["validator", "validationLevel", "validationAction"];

/// Rules that can be applied: only the fields present in the text; or why not.
#[derive(Clone, PartialEq, Debug)]
pub enum CheckedRules {
    /// The rules.
    Rules(JsonDocument),
    /// Why they cannot be applied.
    Refuse(Outcome),
}

fn refused(outcome: Outcome) -> CheckedRules {
    CheckedRules::Refuse(outcome)
}

/// Feature: manage.edit-validation — the rules typed, checked in the order of the card.
pub fn check_rules(answer: Option<&Json>, makers: &mut Makers<'_>) -> CheckedRules {
    let value = match parsed_answer(answer, makers) {
        ParsedText::Invalid { message } => {
            return refused(refuse("manage.edit-validation/invalid", text::definition::invalid(&message)));
        }
        ParsedText::Value { value } => Some(value),
        ParsedText::Empty => None,
    };
    let Some(value) = object_value(value.as_ref()) else {
        return refused(refuse("manage.edit-validation/not-an-object", text::definition::NOT_AN_OBJECT));
    };
    if let Some(unknown) = unknown_field(value, &RULE_FIELDS) {
        return refused(refuse(
            "manage.edit-validation/unknown-field",
            text::definition::unknown_rules_field(&unknown),
        ));
    }
    if let Some(validator) = value.get("validator")
        && !is_object_value(Some(validator))
    {
        return refused(refuse("manage.edit-validation/validator", text::definition::VALIDATOR));
    }
    let rules: JsonDocument =
        RULE_FIELDS.iter().filter_map(|name| value.get(*name).map(|rule| ((*name).to_owned(), rule.clone()))).collect();
    CheckedRules::Rules(rules)
}

/// Feature: manage.edit-validation — `db.runCommand({ collMod: "orders", validator: { … }, … })`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let started = place_of(context, answers).filter(|place| place.database.is_some() && place.collection.is_some());
    let Some(started) = started else {
        return Err(Failure::new("manage.edit-validation needs { connection, database, collection, rules }."));
    };
    if started.connection.saved.read_only {
        return Ok(refuse("manage.edit-validation/read-only", text::read_only(&started.connection.saved.name)));
    }
    if started.view == Some(true) {
        return Ok(refuse("manage.edit-validation/view", text::definition::NO_VALIDATION));
    }
    let rules = match check_rules(started.args.get("rules"), &mut makers_of(context)) {
        CheckedRules::Refuse(outcome) => return Ok(outcome),
        CheckedRules::Rules(rules) => rules,
    };
    let place = known_place(started)?;
    let namespace = namespace_of(&place.database, &place.collection);
    let mut command = JsonDocument::new();
    command.insert("collMod".to_owned(), Json::from(place.collection.as_str()));
    command.extend(rules);
    let request = mongo_request(&place.database, None, "runCommand", vec![Json::Object(command)]);
    Ok(run(Plan {
        title: text::edit_validation::title(&namespace),
        steps: vec![Step::Engine(write_step(&place, request, &database_target(&place, &place.database)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::edit_validation::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: text::edit_validation::applied(&namespace),
                actions: None,
                details: None,
                element: None,
            },
            After::Refresh { connection: Some(place.connection.saved.id.clone()) },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.edit-validation", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, decided, plan_of, steps_of};
    use crate::manage::testing::{collection_tab, manage_context, started};
    use serde_json::json;

    fn saved_with(rules: Json, more: Json) -> Json {
        let context = manage_context("manage.edit-validation", vec![], None);
        let mut args = json!({ "database": "shop", "collection": "orders", "rules": rules });
        if let (Some(args), Some(more)) = (args.as_object_mut(), more.as_object()) {
            args.extend(more.clone());
        }
        decided(plan(&context, &started(args, json!({}))))
    }

    mod manage_edit_validation {
        use super::*;

        #[test]
        fn removes_the_rules_with_validator_sending_neither_validation_level_nor_validation_action() {
            let saved = saved_with(json!("{ \"validator\": {} }"), json!({}));
            assert_eq!(steps_of(&saved), ["db.runCommand({ collMod: \"orders\", validator: {} })"]);
            let saved = plan_of(&saved);
            assert_eq!(saved["danger"], json!({ "kind": "none" }));
            assert_eq!(
                saved["after"][0],
                json!({ "kind": "notify", "level": "success", "text": "Applied the validation rules of shop.orders." })
            );
        }

        #[test]
        fn sends_the_three_fields_in_their_order_with_only_those_present_in_the_text() {
            let rules = json!({
                "validationAction": "warn",
                "validator": { "$jsonSchema": { "bsonType": "object", "required": ["status"] } },
                "validationLevel": "strict",
            });
            assert_eq!(
                steps_of(&saved_with(json!({ "kind": "value", "value": rules }), json!({}))),
                [
                    "db.runCommand({ collMod: \"orders\", validator: { $jsonSchema: { bsonType: \"object\", required: [\"status\"] } }, validationLevel: \"strict\", validationAction: \"warn\" })"
                ]
            );
            assert_eq!(
                steps_of(&saved_with(json!("{ \"validationAction\": \"error\" }"), json!({}))),
                ["db.runCommand({ collMod: \"orders\", validationAction: \"error\" })"]
            );
        }

        #[test]
        fn refuses_a_validator_that_is_not_an_object_and_an_unknown_field() {
            assert_eq!(
                saved_with(json!("{ \"validator\": 5 }"), json!({})),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-validation/validator",
                    "message": "validator must be an object ({} removes the rules)",
                })
            );
            assert_eq!(
                saved_with(json!("{ \"validatorLevel\": \"strict\" }"), json!({})),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-validation/unknown-field",
                    "message": "Unknown field validatorLevel: use validator, validationLevel, validationAction",
                })
            );
        }

        #[test]
        fn refuses_text_that_does_not_parse_and_text_that_is_not_an_object() {
            assert_match(
                &saved_with(json!({ "kind": "invalid", "message": "Unexpected end of input" }), json!({})),
                &json!({
                    "code": "manage.edit-validation/invalid",
                    "message": "Invalid definition: Unexpected end of input",
                }),
            );
            assert_match(
                &saved_with(json!("5"), json!({})),
                &json!({ "code": "manage.edit-validation/not-an-object", "message": "The definition must be an object" }),
            );
        }

        #[test]
        fn refuses_a_view() {
            assert_eq!(
                saved_with(json!("{ \"validator\": {} }"), json!({ "view": true })),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-validation/view",
                    "message": "Views have no validation rules.",
                })
            );
            let on_view = manage_context("manage.edit-validation", vec![collection_tab(1, "recent", true)], None);
            let answers = started(json!({ "database": "shop", "collection": "recent", "rules": "{}" }), json!({}));
            assert_match(&decided(plan(&on_view, &answers)), &json!({ "code": "manage.edit-validation/view" }));
        }

        #[test]
        fn refuses_a_save_through_a_connection_made_read_only_and_sends_nothing() {
            assert_eq!(
                saved_with(json!("{ \"validator\": {} }"), json!({ "connection": "c-production" })),
                json!({
                    "kind": "refuse",
                    "code": "manage.edit-validation/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }
    }
}
