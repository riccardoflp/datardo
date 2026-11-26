//! Ported from `src/features/manage/create-collection.ts`
//! Feature: manage.create-collection
//!
//! Creates a collection in a database, with the options of `createCollection` typed in mongosh syntax: capped, time
//! series, a view. Started with `{ connection, database }`; from Go to, in the database of the active tab, or after
//! picking one.

use super::name_rules::{NameKind, name_error, name_rules};
use super::text;
use super::types::{
    JsonDocument, ManagePlace, ParsedText, collection_entries, collections_need, database_target, mongo_request,
    namespace_of, object_value, parsed_answer, pick_database, place_of, trimmed_answer, write_step,
};
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::types::makers_of;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask,
    refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use serde::Serialize;

/// The keys of the two fields of the form.
pub mod keys {
    /// The name of the collection.
    pub const NAME: &str = "name";
    /// Its options.
    pub const OPTIONS: &str = "options";
}

/// The options typed: none, a document, or the message shown under the field.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(untagged)]
pub enum TypedOptions {
    /// No options, or a document of them.
    Options {
        /// The options; `None` for none.
        #[serde(skip_serializing_if = "Option::is_none")]
        options: Option<JsonDocument>,
    },
    /// The message shown under the field.
    Problem {
        /// The message.
        problem: String,
    },
}

/// Feature: manage.create-collection — the options typed: none, a document, or the message shown under the field.
pub fn options_of(answer: Option<&Json>, makers: &mut Makers<'_>) -> TypedOptions {
    match parsed_answer(answer, makers) {
        ParsedText::Empty => TypedOptions::Options { options: None },
        ParsedText::Invalid { message } => {
            TypedOptions::Problem { problem: text::create_collection::invalid_options(&message) }
        }
        ParsedText::Value { value } => match object_value(Some(&value)) {
            None => TypedOptions::Problem { problem: text::create_collection::NOT_AN_OBJECT.to_owned() },
            Some(options) if options.is_empty() => TypedOptions::Options { options: None },
            Some(options) => TypedOptions::Options { options: Some(options.clone()) },
        },
    }
}

fn default_of(answers: &Answers, key: &str) -> Option<String> {
    answers.get(key).and_then(Json::as_str).map(str::to_owned)
}

/// Feature: manage.create-collection — the form **Create collection in shop**.
#[must_use]
pub fn create_question(
    place: &ManagePlace,
    existing: &[String],
    answers: &Answers,
    problem: Option<String>,
) -> Outcome {
    let mut rules = name_rules(NameKind::Collection);
    rules.push(TextRule::NotOneOf { values: existing.to_vec(), message: text::names::COLLECTION_EXISTS.to_owned() });
    ask(Question {
        title: text::create_collection::title(place.database.as_deref().unwrap_or("")),
        text: problem,
        button: text::create_collection::BUTTON.to_owned(),
        fields: vec![
            Field::Text(TextField {
                key: keys::NAME.to_owned(),
                label: text::create_collection::NAME_FIELD.to_owned(),
                default: default_of(answers, keys::NAME),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(rules),
            }),
            Field::Text(TextField {
                key: keys::OPTIONS.to_owned(),
                label: text::create_collection::OPTIONS_FIELD.to_owned(),
                default: default_of(answers, keys::OPTIONS),
                placeholder: Some(text::create_collection::PLACEHOLDER.to_owned()),
                secret: None,
                selection: None,
                rules: None,
            }),
        ],
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: manage.create-collection — `db.createCollection("orders")`, or `db.createCollection("log", { capped: true,
/// size: 1048576 })` with options, sent with their BSON types.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.create-collection needs a connection."));
    };
    if started.connection.saved.read_only {
        return Ok(refuse("manage.create-collection/read-only", text::read_only(&started.connection.saved.name)));
    }
    if let Some(picking) = pick_database(&started, answers, text::create_collection::PICK_TITLE) {
        return Ok(picking);
    }
    let database = started.database.clone().unwrap_or_default();
    let place = ManagePlace { database: Some(database.clone()), ..started };
    if !answers.contains_key("collections") {
        return Ok(collections_need(&place, "collections"));
    }
    let existing: Vec<String> =
        collection_entries(answers, "collections").into_iter().map(|entry| entry.name).collect();
    let Some(name) = trimmed_answer(answers, keys::NAME) else {
        return Ok(create_question(&place, &existing, answers, None));
    };
    let typed = options_of(answers.get(keys::OPTIONS), &mut makers_of(context));
    let problem = name_error(NameKind::Collection, &name)
        .or_else(|| existing.contains(&name).then(|| text::names::COLLECTION_EXISTS.to_owned()))
        .or_else(|| match &typed {
            TypedOptions::Problem { problem } => Some(problem.clone()),
            TypedOptions::Options { .. } => None,
        });
    let options = match (problem, typed) {
        (None, TypedOptions::Options { options }) => options,
        (problem, _) => return Ok(create_question(&place, &existing, answers, problem)),
    };
    let mut args = vec![Json::from(name.as_str())];
    args.extend(options.map(Json::Object));
    let request = mongo_request(&database, None, "createCollection", args);
    Ok(run(Plan {
        title: text::create_collection::title(&database),
        steps: vec![Step::Engine(write_step(&place, request, &database_target(&place, &database)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOT_A_DOCUMENT_WRITE.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(place.connection.saved.id.clone()) },
            After::Notify {
                level: Level::Success,
                text: text::create_collection::created(&namespace_of(&database, &name)),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.create-collection", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::mongosh::helpers::no_makers;
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of, question_of, steps_of};
    use crate::manage::testing::{collection_tab, listed, manage_context, started};
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    fn context() -> Context {
        manage_context("manage.create-collection", vec![], None)
    }

    fn collections() -> Json {
        listed(&[("orders", "collection"), ("recent", "view")])
    }

    fn on_shop(more: Json) -> Answers {
        started(json!({ "database": "shop" }), more)
    }

    fn planned(answers: &Answers) -> Json {
        decided(plan(&context(), answers))
    }

    fn created(options: Json) -> Json {
        plan_of(&planned(&on_shop(json!({ "collections": collections(), "name": "log", "options": options }))))
    }

    fn options(answer: &Json) -> Json {
        datardo_shared::json::to_json(&options_of(Some(answer), &mut no_makers()))
    }

    mod manage_create_collection {
        use super::*;

        #[test]
        fn reads_the_collections_of_the_database_then_asks_the_name_and_the_options() {
            assert_match(
                &planned(&on_shop(json!({}))),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "collections",
                        "read": "tree.list-collections",
                        "args": { "connection": "c-local", "database": "shop" },
                    },
                }),
            );
            let question = question_of(&planned(&on_shop(json!({ "collections": collections() }))));
            assert_eq!(question["title"], "Create collection in shop");
            assert_match(
                &question["fields"][1],
                &json!({
                    "label": "Options, optional: leave empty for a regular collection",
                    "placeholder": "{ capped: true, size: 1048576 }  or  { timeseries: { timeField: \"ts\" } }",
                }),
            );
        }

        #[test]
        fn creates_a_regular_collection_with_empty_options_db_create_collection_orders() {
            let plain = planned(&on_shop(json!({ "collections": listed(&[]), "name": "orders" })));
            assert_eq!(steps_of(&plain), ["db.createCollection(\"orders\")"]);
            let plain = plan_of(&plain);
            assert_eq!(plain["after"][0], json!({ "kind": "refresh", "connection": "c-local" }));
            assert!(!plain["after"].as_array().unwrap().iter().any(|after| after["kind"] == "start"));
            assert_eq!(created(json!(""))["steps"][0]["text"], "db.createCollection(\"log\")");
        }

        #[test]
        fn creates_a_capped_collection_of_1_mb() {
            assert_eq!(
                created(json!({ "capped": true, "size": 1_048_576 }))["steps"][0]["text"],
                "db.createCollection(\"log\", { capped: true, size: 1048576 })"
            );
        }

        #[test]
        fn creates_a_time_series_collection() {
            assert_eq!(
                created(json!({ "timeseries": { "timeField": "ts" } }))["steps"][0]["text"],
                "db.createCollection(\"log\", { timeseries: { timeField: \"ts\" } })"
            );
        }

        #[test]
        fn creates_a_view_on_orders_as_the_same_call_does_in_mongosh() {
            let options = json!({ "viewOn": "orders", "pipeline": [{ "$match": { "status": "paid" } }] });
            assert_eq!(
                created(options)["steps"][0]["text"],
                "db.createCollection(\"log\", { viewOn: \"orders\", pipeline: [{ $match: { status: \"paid\" } }] })"
            );
        }

        #[test]
        fn sends_size_as_a_64_bit_integer_when_written_number_long_1048576() {
            let options = json!({ "size": { "$numberLong": "1048576" }, "capped": true });
            let step = created(json!({ "kind": "value", "value": options }))["steps"][0].clone();
            assert_match(&step["request"], &json!({ "method": "createCollection", "arguments": ["log", options] }));
            assert_eq!(step["text"], "db.createCollection(\"log\", { size: Long(\"1048576\"), capped: true })");
        }

        #[test]
        fn shows_options_must_be_an_object_for_1_and_5_and_cannot_accept_them() {
            assert_json(&options(&json!("[1]")), &json!({ "problem": "Options must be an object" }));
            assert_json(&options(&json!("5")), &json!({ "problem": "Options must be an object" }));
            assert_json(
                &options(&json!({ "kind": "invalid", "message": "Unexpected token" })),
                &json!({ "problem": "Options: Unexpected token" }),
            );
            let answers = on_shop(json!({ "collections": collections(), "name": "log", "options": "[1]" }));
            assert_eq!(question_of(&planned(&answers))["text"], "Options must be an object");
        }

        #[test]
        fn shows_this_collection_already_exists_and_the_messages_of_manage_name_rules() {
            let again = question_of(&planned(&on_shop(json!({ "collections": collections(), "name": "orders" }))));
            assert_eq!(again["text"], "This collection already exists");
            let reserved = question_of(&planned(&on_shop(json!({ "collections": collections(), "name": "system.x" }))));
            assert_eq!(reserved["text"], "Names starting with \"system.\" are reserved");
        }

        #[test]
        fn from_go_to_takes_the_database_of_the_active_tab_or_asks_to_pick_one() {
            let on_tab =
                manage_context("manage.create-collection", vec![collection_tab(1, "orders", false)], Some(Target::App));
            assert_match(
                &decided(plan(&on_tab, &Answers::new())),
                &json!({ "need": { "args": { "database": "shop" } } }),
            );
            let mut current = manage_context("manage.create-collection", vec![], Some(Target::App));
            let mut state = (*current.state).clone();
            state.nav.current = Some(ConnectionId::from("c-local"));
            current.state = Arc::new(state);
            assert_match(
                &decided(plan(&current, &Answers::new())),
                &json!({ "kind": "read", "need": { "key": "databases", "read": "tree.list-databases" } }),
            );
            let answers =
                crate::connection::testing::answers(json!({ "databases": [{ "name": "shop" }, { "name": "test" }] }));
            let pick = question_of(&decided(plan(&current, &answers)));
            assert_match(
                &pick["fields"][0],
                &json!({ "kind": "pick-one", "key": "database", "choices": [{ "value": "shop" }, { "value": "test" }] }),
            );
            let answers =
                crate::connection::testing::answers(json!({ "databases": [{ "name": "shop" }], "database": "shop" }));
            assert_match(&decided(plan(&current, &answers)), &json!({ "need": { "args": { "database": "shop" } } }));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_eq!(
                planned(&started(json!({ "connection": "c-production", "database": "shop" }), json!({}))),
                json!({
                    "kind": "refuse",
                    "code": "manage.create-collection/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }
    }
}
