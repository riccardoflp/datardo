//! Ported from `src/features/manage/create-database.ts`
//! Feature: manage.create-database
//!
//! Creates a database with its first collection, since MongoDB creates a database only together with a collection, and
//! opens that collection. Started with `{ connection }`, or on the current connection from Go to.

use super::name_rules::{NameKind, name_error, name_rules};
use super::text;
use super::types::{
    ManagePlace, connection_target, database_names, databases_need, mongo_request, place_of, trimmed_answer, write_step,
};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use serde_json::json;

/// The keys of the two fields of the form.
pub mod keys {
    /// The name of the database.
    pub const DATABASE: &str = "name";
    /// The name of its first collection.
    pub const COLLECTION: &str = "first";
}

fn default_of(answers: &Answers, key: &str) -> Option<String> {
    answers.get(key).and_then(Json::as_str).map(str::to_owned)
}

fn text_field(key: &str, label: String, answers: &Answers, rules: Vec<TextRule>) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label,
        default: default_of(answers, key),
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    })
}

/// Feature: manage.create-database — the form **Create database**; `problem` is shown above it when asked again.
#[must_use]
pub fn create_question(
    place: &ManagePlace,
    existing: &[String],
    answers: &Answers,
    problem: Option<String>,
) -> Outcome {
    let mut database_rules = name_rules(NameKind::Database);
    database_rules
        .push(TextRule::NotOneOf { values: existing.to_vec(), message: text::names::DATABASE_EXISTS.to_owned() });
    ask(Question {
        title: text::create_database::TITLE.to_owned(),
        text: problem,
        button: text::create_database::BUTTON.to_owned(),
        fields: vec![
            text_field(
                keys::DATABASE,
                text::create_database::database_field(&place.connection.saved.name),
                answers,
                database_rules,
            ),
            text_field(
                keys::COLLECTION,
                text::create_database::COLLECTION_FIELD.to_owned(),
                answers,
                name_rules(NameKind::Collection),
            ),
        ],
        element: None,
        about: None,
        key: None,
    })
}

/// The message of the first name of the form that cannot be accepted, trimmed.
#[must_use]
pub fn form_problem(database: &str, collection: &str, existing: &[String]) -> Option<String> {
    name_error(NameKind::Database, database)
        .or_else(|| existing.iter().any(|each| each == database).then(|| text::names::DATABASE_EXISTS.to_owned()))
        .or_else(|| name_error(NameKind::Collection, collection))
}

/// Feature: manage.create-database — `db.getSiblingDB("shop").createCollection("orders")`, then its tab opens.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(Failure::new("manage.create-database needs a connection."));
    };
    if place.connection.saved.read_only {
        return Ok(refuse("manage.create-database/read-only", text::read_only(&place.connection.saved.name)));
    }
    if !answers.contains_key("databases") {
        return Ok(databases_need(&place));
    }
    let existing = database_names(answers, "databases");
    let (Some(database), Some(collection)) =
        (trimmed_answer(answers, keys::DATABASE), trimmed_answer(answers, keys::COLLECTION))
    else {
        return Ok(create_question(&place, &existing, answers, None));
    };
    if let Some(problem) = form_problem(&database, &collection, &existing) {
        return Ok(create_question(&place, &existing, answers, Some(problem)));
    }
    let request = mongo_request(&database, None, "createCollection", vec![Json::from(collection.as_str())]);
    let shows = json!({
        "kind": "collection",
        "connection": place.connection.saved.id,
        "database": database,
        "collection": collection,
    });
    Ok(run(Plan {
        title: text::create_database::TITLE.to_owned(),
        steps: vec![Step::Engine(write_step(&place, request, &connection_target(&place)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOT_A_DOCUMENT_WRITE.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(place.connection.saved.id.clone()) },
            After::Start {
                feature: FeatureId::from("tab.open"),
                target: connection_target(&place),
                args: Some(json!({ "shows": shows })),
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.create-database", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{decided, plan_of, question_of, steps_of};
    use crate::manage::testing::{manage_context, started};

    fn planned(more: Json) -> Json {
        decided(plan(&manage_context("manage.create-database", vec![], None), &started(json!({}), more)))
    }

    fn databases() -> Json {
        json!([{ "name": "admin" }, { "name": "shop" }])
    }

    mod manage_create_database {
        use super::*;

        #[test]
        fn reads_the_databases_then_asks_the_two_names() {
            assert_eq!(
                planned(json!({})),
                json!({
                    "kind": "read",
                    "need": { "key": "databases", "read": "tree.list-databases", "args": { "connection": "c-local" } },
                })
            );
            let question = question_of(&planned(json!({ "databases": databases() })));
            assert_eq!(question["title"], "Create database");
            assert_eq!(question["button"], "Create");
            let labels: Vec<&Json> =
                question["fields"].as_array().unwrap().iter().map(|field| &field["label"]).collect();
            assert_eq!(
                labels,
                [
                    &json!("Database name on Local"),
                    &json!("Name of its first collection (MongoDB creates a database together with a collection)"),
                ]
            );
        }

        #[test]
        fn with_shop_and_orders_runs_db_get_sibling_db_shop_create_collection_orders_and_opens_its_tab() {
            let created = planned(json!({ "databases": [], "name": "shop", "first": "orders" }));
            assert_eq!(steps_of(&created), ["db.getSiblingDB(\"shop\").createCollection(\"orders\")"]);
            let created = plan_of(&created);
            assert_eq!(created["danger"], json!({ "kind": "none" }));
            assert_eq!(
                created["after"],
                json!([
                    { "kind": "refresh", "connection": "c-local" },
                    {
                        "kind": "start",
                        "feature": "tab.open",
                        "target": { "kind": "connection", "connection": "c-local" },
                        "args": { "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" } },
                    },
                ])
            );
            assert!(created["undo"].get("cannot").is_some());
        }

        #[test]
        fn trims_the_names_shop_creates_shop() {
            let created = planned(json!({ "databases": [], "name": " shop ", "first": " orders " }));
            assert_eq!(steps_of(&created), ["db.getSiblingDB(\"shop\").createCollection(\"orders\")"]);
        }

        #[test]
        fn cannot_accept_an_invalid_name_the_form_is_asked_again_with_the_message_of_manage_name_rules() {
            let long = "a".repeat(64);
            let invalid = [
                ("", "Enter a name"),
                ("my shop", "A database name cannot contain spaces or / \\ . \" $ * < > : | ?"),
                (long.as_str(), "A database name is at most 63 bytes"),
            ];
            for (name, message) in invalid {
                let question = question_of(&planned(json!({ "databases": [], "name": name, "first": "orders" })));
                assert_eq!(question["text"], message);
            }
            let question = question_of(&planned(json!({ "databases": databases() })));
            let messages: Vec<&Json> =
                question["fields"][0]["rules"].as_array().unwrap().iter().map(|rule| &rule["message"]).collect();
            assert!(messages.contains(&&json!("Enter a name")));
        }

        #[test]
        fn shows_this_database_already_exists_for_the_name_of_a_database_that_exists() {
            let question =
                question_of(&planned(json!({ "databases": databases(), "name": "shop", "first": "orders" })));
            assert_eq!(question["text"], "This database already exists");
            let question = question_of(&planned(json!({ "databases": databases() })));
            assert!(question["fields"][0]["rules"].as_array().unwrap().contains(&json!({
                "kind": "not-one-of",
                "values": ["admin", "shop"],
                "message": "This database already exists",
            })));
        }

        #[test]
        fn is_refused_on_a_read_only_connection_before_any_question() {
            assert_eq!(
                decided(plan(
                    &manage_context("manage.create-database", vec![], None),
                    &started(json!({ "connection": "c-production" }), json!({}))
                )),
                json!({
                    "kind": "refuse",
                    "code": "manage.create-database/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }
    }
}
