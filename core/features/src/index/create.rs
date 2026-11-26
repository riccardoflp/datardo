//! Ported from `src/features/index/create.ts`
//! Feature: index.create
//!
//! Creates an index on the collection from the index dialog, empty or filled with keys suggested elsewhere (`keys` in
//! the arguments, from the Explain section, the Index advisor or the Monitor page). The dialog answers with `keys` and
//! `options`, each read from mongosh syntax (`ParsedText`).

use crate::index::change_plan::{editable_definition, index_name, normalized, stable};
use crate::index::parts::dialog_question::{DialogAbout, dialog_question};
use crate::index::text;
use crate::index::types::{
    IndexDefinition, IndexList, IndexSubject, JsonDocument, ParsedText, RequestOn, as_document, parsed_answer,
    read_args, read_target, relaxed_document, subject_of, subject_request, write_step,
};
use datardo_shared::feature::{
    After, Answers, Context, Decided, EngineStep, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step,
    Undo, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;

/// The `createIndexes` command of one index, its name given or generated, `commitQuorum` moved to the command.
#[must_use]
pub fn create_indexes_command(collection: &str, definition: &IndexDefinition) -> JsonDocument {
    let mut options = definition.options.clone();
    options.shift_remove("name");
    let commit_quorum = options.shift_remove("commitQuorum");
    let mut index = JsonDocument::new();
    index.insert("key".to_owned(), Json::Object(definition.keys.clone()));
    index.insert("name".to_owned(), Json::from(index_name(definition)));
    index.extend(options);
    let mut command = JsonDocument::new();
    command.insert("createIndexes".to_owned(), Json::from(collection));
    command.insert("indexes".to_owned(), Json::Array(vec![Json::Object(index)]));
    if let Some(commit_quorum) = commit_quorum {
        command.insert("commitQuorum".to_owned(), commit_quorum);
    }
    command
}

/// `db.runCommand({ createIndexes: "orders", indexes: [{ key, name, … }] })`.
#[must_use]
pub fn create_step(subject: &IndexSubject, definition: &IndexDefinition) -> EngineStep {
    let command = Json::Object(create_indexes_command(&subject.collection, definition));
    write_step(subject, subject_request(subject, "runCommand", vec![command], RequestOn::Database), None)
}

fn named(keys: &JsonDocument, options: &JsonDocument, name: &str) -> String {
    let mut options = options.clone();
    options.insert("name".to_owned(), Json::from(name));
    let each = normalized(&IndexDefinition { keys: keys.clone(), options });
    let mut both = JsonDocument::new();
    both.insert("keys".to_owned(), Json::Object(each.keys));
    both.insert("options".to_owned(), Json::Object(each.options));
    stable(&Json::Object(both))
}

/// Whether the collection already has this very index, under the same name: MongoDB then creates nothing.
#[must_use]
pub fn has_identical(list: &IndexList, definition: &IndexDefinition) -> bool {
    let wanted = named(&definition.keys, &definition.options, &index_name(definition));
    list.indexes.iter().any(|index| {
        let existing = editable_definition(&index.name, &index.key, &index.options);
        named(&existing.keys, &existing.options, &index.name) == wanted
    })
}

/// What the dialog answered: a definition, or what is wrong with it.
#[derive(Clone, PartialEq, Debug)]
pub enum AnsweredDefinition {
    /// A definition.
    Definition(IndexDefinition),
    /// No keys.
    NoKeys,
    /// The keys are not an object.
    KeysNotAnObject,
    /// The options are not an object.
    OptionsNotAnObject,
}

/// The definition the dialog answered with, `keys` and `options` each read from mongosh syntax.
#[must_use]
pub fn answered_definition(answers: &Answers) -> AnsweredDefinition {
    let keys = parsed_answer(answers.get("keys"));
    let options = parsed_answer(answers.get("options"));
    let keys = match keys {
        ParsedText::Empty => return AnsweredDefinition::NoKeys,
        ParsedText::Value { value } => match as_document(&value) {
            Some(keys) if keys.is_empty() => return AnsweredDefinition::NoKeys,
            Some(keys) => keys.clone(),
            None => return AnsweredDefinition::KeysNotAnObject,
        },
        ParsedText::Invalid { .. } => return AnsweredDefinition::KeysNotAnObject,
    };
    let options = match options {
        ParsedText::Invalid { .. } => return AnsweredDefinition::OptionsNotAnObject,
        ParsedText::Value { value } => match as_document(&value) {
            Some(options) => options.clone(),
            None => return AnsweredDefinition::OptionsNotAnObject,
        },
        ParsedText::Empty => JsonDocument::new(),
    };
    AnsweredDefinition::Definition(IndexDefinition { keys, options })
}

fn refusal(wrong: &AnsweredDefinition) -> Outcome {
    match wrong {
        AnsweredDefinition::KeysNotAnObject => refuse("index.create/not-an-object", text::create::KEYS_NOT_OBJECT),
        AnsweredDefinition::OptionsNotAnObject => {
            refuse("index.create/not-an-object", text::create::OPTIONS_NOT_OBJECT)
        }
        AnsweredDefinition::NoKeys | AnsweredDefinition::Definition(_) => {
            refuse("index.create/no-keys", text::create::NO_KEYS)
        }
    }
}

/// The keys the dialog opens with, and the options of a copy (`index.duplicate`): `{ keys, options }` of the arguments.
/// Suggested keys may come in canonical Extended JSON (`{ status: { $numberInt: "1" } }`): they open as `{ status: 1 }`.
fn starting_keys(subject: &IndexSubject) -> Option<IndexDefinition> {
    let keys = subject.args.get("keys").filter(|keys| as_document(keys).is_some())?;
    let options = subject.args.get("options").and_then(as_document).cloned().unwrap_or_default();
    Some(IndexDefinition { keys: relaxed_document(Some(keys)), options })
}

/// The list of indexes read under `key`, when it was read.
///
/// # Errors
///
/// When what was read is not a list of indexes.
pub fn answered_list(answers: &Answers, key: &str) -> Decided<Option<IndexList>> {
    answers.get(key).map(|list| serde_json::from_value(list.clone()).map_err(Failure::from)).transpose()
}

/// Feature: index.create — reads the indexes (for the dialog's note), asks the dialog, then runs `createIndexes`; an
/// index identical to one the collection has, under the same name, creates nothing and says so.
///
/// # Errors
///
/// When it is not started on a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(subject) = subject_of(context, answers) else {
        return Err(Failure::new("index.create needs { connection, database, collection }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.create/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.create/view", text::VIEW_NO_INDEXES));
    }
    let Some(list) = answered_list(answers, "indexes")? else {
        return Ok(need_read("indexes", "index.list", read_args(&subject, JsonDocument::new())));
    };
    if !answers.contains_key("keys") {
        let start = starting_keys(&subject);
        let target = read_target(&read_args(&subject, JsonDocument::new()));
        let about = DialogAbout {
            connection: target.connection,
            database: target.database,
            collection: target.collection,
            definition: start.clone(),
            editing: None,
            list: Some(list),
        };
        return Ok(ask(dialog_question(
            &text::create::title(&subject.collection),
            text::create::BUTTON,
            start.as_ref(),
            Some(&about),
        )));
    }
    let definition = match answered_definition(answers) {
        AnsweredDefinition::Definition(definition) => definition,
        wrong => return Ok(refusal(&wrong)),
    };
    let name = index_name(&definition);
    let identical = has_identical(&list, &definition);
    let after = vec![
        After::Refresh { connection: Some(subject.connection.saved.id.clone()) },
        After::Notify {
            level: Level::Success,
            text: if identical { text::create::IDENTICAL.to_owned() } else { text::create::created(&name) },
            actions: None,
            details: None,
            element: None,
        },
    ];
    Ok(run(Plan {
        title: text::create::plan(&name),
        steps: if identical { vec![] } else { vec![Step::Engine(create_step(&subject, &definition))] },
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

/// The arguments a feature passes to open the dialog filled with suggested keys: `{ …, keys }`.
#[must_use]
pub fn suggested_args(subject: &IndexSubject, keys: Json) -> Json {
    let mut more = JsonDocument::new();
    more.insert("keys".to_owned(), keys);
    read_args(subject, more)
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.create", plan };

#[cfg(test)]
mod tests {
    mod index_create {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::index::change_plan::TtlUnit;
        use crate::index::dialog::{
            DialogStart, FieldRow, IndexDialogState, TtlInput, dialog_answers, open_dialog, view,
        };
        use crate::index::testing::{
            context_on, json_of, mongo_requests, notices, plan_of, recorded_list_json, refusal_of, started, value,
        };
        use serde_json::json;

        fn context() -> Context {
            context_on(false, "index.create")
        }

        fn answered(keys: Json, options: Json, more: Json) -> Answers {
            let mut answers = started(more, "orders");
            answers.insert("indexes".to_owned(), recorded_list_json());
            answers.insert("keys".to_owned(), value(keys));
            answers.insert("options".to_owned(), value(options));
            answers
        }

        fn asked_question(answers: Answers) -> Json {
            match plan(&context(), &answers) {
                Ok(Outcome::Ask { question }) => json_of(&question),
                other => panic!("not a question: {other:?}"),
            }
        }

        #[test]
        fn creates_status_1_created_at_1_unique_with_the_create_indexes_command() {
            assert_json(
                &plan(&context(), &started(json!({}), "orders")).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "indexes",
                        "read": "index.list",
                        "args": { "connection": "c-local", "database": "shop", "collection": "orders" },
                    },
                }),
            );
            let shown = plan_of(plan(
                &context(),
                &answered(json!({ "status": 1, "createdAt": -1 }), json!({ "unique": true }), json!({})),
            ));
            let request = mongo_requests(&shown)[0];
            assert_match(
                request,
                &json!({
                    "database": "shop",
                    "method": "runCommand",
                    "arguments": [{
                        "createIndexes": "orders",
                        "indexes": [{ "key": { "status": 1, "createdAt": -1 }, "name": "status_1_createdAt_-1", "unique": true }],
                    }],
                }),
            );
            assert!(request.collection.is_none());
            assert_eq!(notices(&shown), ["Created index status_1_createdAt_-1."]);
            assert_json(&shown.danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn creates_a_ttl_of_2_hours_with_expire_after_seconds_7200() {
            let state = open_dialog(DialogStart { collection: "orders".to_owned(), ..DialogStart::default() });
            let mut form = state.form.clone();
            form.rows = vec![FieldRow { field: "createdAt".to_owned(), type_: "1".to_owned(), weight: String::new() }];
            form.ttl = TtlInput { on: true, value: "2".to_owned(), unit: TtlUnit::Hours };
            let answers = dialog_answers(&IndexDialogState { form, ..state }).unwrap_or_default();
            let mut all = started(json!({}), "orders");
            all.insert("indexes".to_owned(), recorded_list_json());
            all.extend(answers);
            let shown = plan_of(plan(&context(), &all));
            assert_json(
                &mongo_requests(&shown)[0].arguments,
                &json!([{
                    "createIndexes": "orders",
                    "indexes": [{ "key": { "createdAt": 1 }, "name": "createdAt_1", "expireAfterSeconds": 7200 }],
                }]),
            );
        }

        #[test]
        fn sends_an_option_mongo_db_does_not_know_as_given_for_the_server_to_refuse() {
            let shown = plan_of(plan(&context(), &answered(json!({ "a": 1 }), json!({ "uniqe": true }), json!({}))));
            assert_json(
                &mongo_requests(&shown)[0].arguments,
                &json!([{ "createIndexes": "orders", "indexes": [{ "key": { "a": 1 }, "name": "a_1", "uniqe": true }] }]),
            );
        }

        #[test]
        fn moves_commit_quorum_from_the_index_to_the_command() {
            let shown = plan_of(plan(
                &context(),
                &answered(json!({ "a": 1 }), json!({ "commitQuorum": "majority" }), json!({})),
            ));
            assert_json(
                &mongo_requests(&shown)[0].arguments,
                &json!([{
                    "createIndexes": "orders",
                    "indexes": [{ "key": { "a": 1 }, "name": "a_1" }],
                    "commitQuorum": "majority",
                }]),
            );
        }

        #[test]
        fn says_that_an_identical_index_already_exists_and_creates_nothing() {
            let shown =
                plan_of(plan(&context(), &answered(json!({ "email": 1 }), json!({ "unique": true }), json!({}))));
            assert!(shown.steps.is_empty());
            assert_eq!(notices(&shown), ["An identical index already exists: nothing was created."]);
        }

        #[test]
        fn leaves_the_duplicate_values_of_a_unique_index_to_the_server_whose_error_the_dialog_shows() {
            let shown =
                plan_of(plan(&context(), &answered(json!({ "status": 1 }), json!({ "unique": true }), json!({}))));
            let Step::Engine(step) = &shown.steps[0] else { panic!("not an engine step") };
            assert!(step.on_failure.is_none());
        }

        #[test]
        fn opens_on_the_keys_of_an_advice_for_shop_events_titled_create_index_events_whatever_tab_is_active() {
            let mut answers = started(json!({ "keys": { "kind": 1, "createdAt": -1 } }), "events");
            answers.insert("indexes".to_owned(), recorded_list_json());
            let question = asked_question(answers);
            assert_eq!(question["title"], "Create index · events");
            assert_match(&question["fields"][0], &json!({ "key": "keys", "default": "{ kind: 1, createdAt: -1 }" }));
            let definition = IndexDefinition {
                keys: json!({ "kind": 1, "createdAt": -1 }).as_object().cloned().unwrap(),
                options: JsonDocument::new(),
            };
            let dialog = open_dialog(DialogStart {
                collection: "events".to_owned(),
                definition: Some(definition),
                ..DialogStart::default()
            });
            let rows: Vec<(String, String)> =
                view(&dialog).rows.into_iter().map(|row| (row.row.field, row.row.type_)).collect();
            assert_eq!(rows, [("kind".to_owned(), "1".to_owned()), ("createdAt".to_owned(), "-1".to_owned())]);
        }

        #[test]
        fn opens_on_suggested_keys_of_canonical_extended_json_as_plain_numbers_so_the_index_is_named_status_1() {
            let mut answers = started(json!({ "keys": { "status": { "$numberInt": "1" } } }), "orders");
            answers.insert("indexes".to_owned(), recorded_list_json());
            let question = asked_question(answers);
            assert_match(&question["fields"][0], &json!({ "key": "keys", "default": "{ status: 1 }" }));
        }

        #[test]
        fn notifies_created_index_status_1_when_the_build_ends() {
            let shown = plan_of(plan(&context(), &answered(json!({ "status": 1 }), json!({}), json!({}))));
            assert_eq!(notices(&shown), ["Created index status_1."]);
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_on_a_view() {
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.create"), &started(json!({}), "orders"))),
                ("index.create/read-only".to_owned(), "The connection Production is read-only.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "view": true }), "orders"))),
                ("index.create/view".to_owned(), "Views have no indexes of their own.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &answered(json!({}), json!({}), json!({})))),
                (
                    "index.create/no-keys".to_owned(),
                    "Keys: enter the fields to index, e.g. { status: 1, age: -1 }".to_owned()
                )
            );
            assert_eq!(
                refusal_of(plan(&context(), &answered(json!([1]), json!({}), json!({})))).1,
                "Keys must be an object"
            );
            assert_eq!(
                refusal_of(plan(&context(), &answered(json!({ "a": 1 }), json!("x"), json!({})))).1,
                "Options must be an object"
            );
        }
    }
}
