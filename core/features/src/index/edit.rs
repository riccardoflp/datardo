//! Ported from `src/features/index/edit.ts`
//! Feature: index.edit
//!
//! Changes an existing index: hiding it and changing its TTL in place; anything else by dropping it and building it
//! again, after a confirmation, never leaving the collection without the index when that can be avoided. Started with
//! `{ connection, database, collection, index }`; the dialog answers with `keys` and `options`.

use crate::index::change_plan::{IndexChange, editable_definition, index_change, index_name, ttl_parts};
use crate::index::create::{
    AnsweredDefinition, answered_definition, answered_list, create_indexes_command, create_step,
};
use crate::index::hide::{ID_INDEX, hide_step};
use crate::index::parts::dialog_question::{DialogAbout, dialog_question};
use crate::index::text;
use crate::index::types::{
    IndexDefinition, IndexInfo, IndexList, IndexSubject, JsonDocument, RequestOn, read_target, subject_request,
    subject_with_text, write_step,
};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, NO_DANGER, OnFailure, OperationFeature, Outcome, Plan,
    Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::js::js_number_text;
use datardo_shared::json::Json;
use serde_json::json;

/// The codes of the server's refusal of two indexes side by side: the same keys (85) or the same name (86).
pub const SIDE_BY_SIDE_CODES: [i64; 2] = [85, 86];

/// The server's code for an index it cannot find.
pub const INDEX_NOT_FOUND: i64 = 27;

/// `db.runCommand({ collMod: "orders", index: { name: "created_1", expireAfterSeconds: 7200 } })`.
fn ttl_step(subject: &IndexSubject, name: &str, seconds: f64) -> Step {
    let command = json!({
        "collMod": subject.collection,
        "index": { "name": name, "expireAfterSeconds": datardo_shared::json::js_number(seconds) },
    });
    Step::Engine(write_step(subject, subject_request(subject, "runCommand", vec![command], RequestOn::Database), None))
}

fn drop_step(subject: &IndexSubject, name: &str, on_failure: Option<OnFailure>) -> Step {
    let request = subject_request(subject, "dropIndex", vec![Json::from(name)], RequestOn::Collection);
    Step::Engine(write_step(subject, request, on_failure))
}

fn create_next_step(subject: &IndexSubject, next: &IndexDefinition, on_failure: OnFailure) -> Step {
    let command = Json::Object(create_indexes_command(&subject.collection, next));
    let request = subject_request(subject, "runCommand", vec![command], RequestOn::Database);
    Step::Engine(write_step(subject, request, Some(on_failure)))
}

/// The index as `getIndexes` reported it, without `v` and `ns`: what the recovery step creates again.
#[must_use]
pub fn reported_definition(index: &IndexInfo) -> IndexDefinition {
    let mut options = index.options.clone();
    options.shift_remove("v");
    options.shift_remove("ns");
    options.insert("name".to_owned(), Json::from(index.name.as_str()));
    IndexDefinition { keys: index.key.clone(), options }
}

/// A TTL in words, from the largest unit that divides it: `2 hours`, `1 day`.
#[must_use]
pub fn ttl_text(seconds: f64) -> String {
    let parts = ttl_parts(seconds);
    let unit = parts.unit.as_str();
    // The units are ASCII: `slice(0, -1)` drops the last letter.
    let unit = if parts.value == 1.0 { unit.get(..unit.len().saturating_sub(1)).unwrap_or(unit) } else { unit };
    format!("{} {unit}", js_number_text(parts.value))
}

/// What changed, in words: `keys, name and unique`.
#[must_use]
pub fn changed_text(changed: &[String]) -> String {
    match changed.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => changed.join(""),
    }
}

fn codes(codes: &[i64]) -> Option<Vec<Json>> {
    Some(codes.iter().map(|code| Json::from(*code)).collect())
}

/// Feature: index.edit — the steps of a rebuild. Under another name the new index is built first and the old one
/// dropped once it is there; when the server refuses the two side by side, the old one is dropped first, as it is
/// at once when only the name changes. Under the same name the old one is dropped first, and created again as it was
/// when the new definition is refused.
#[must_use]
pub fn recreate_steps(
    subject: &IndexSubject,
    current: &IndexInfo,
    next: &IndexDefinition,
    changed: &[String],
) -> Vec<Step> {
    let recovery = Step::Engine(create_step(subject, &reported_definition(current)));
    let drop_first = vec![
        drop_step(subject, &current.name, None),
        create_next_step(subject, next, OnFailure::Instead { steps: vec![recovery], codes: None }),
    ];
    if index_name(next) == current.name || (changed.len() == 1 && changed.first().is_some_and(|each| each == "name")) {
        return drop_first;
    }
    let build =
        create_next_step(subject, next, OnFailure::Instead { steps: drop_first, codes: codes(&SIDE_BY_SIDE_CODES) });
    // Once the old index was dropped first, dropping it again finds nothing (code 27): the change is made all the same.
    vec![
        build,
        drop_step(subject, &current.name, Some(OnFailure::Instead { steps: vec![], codes: codes(&[INDEX_NOT_FOUND]) })),
    ]
}

fn modify_steps(
    subject: &IndexSubject,
    name: &str,
    hidden: Option<bool>,
    expire_after_seconds: Option<f64>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(hidden) = hidden {
        steps.push(Step::Engine(hide_step(subject, name, hidden)));
    }
    if let Some(seconds) = expire_after_seconds {
        steps.push(ttl_step(subject, name, seconds));
    }
    steps
}

/// Feature: index.edit — what a notification says once the index is changed.
#[must_use]
pub fn done_text(name: &str, next: &IndexDefinition, change: &IndexChange) -> String {
    match change {
        IndexChange::None => text::edit::unchanged(name),
        IndexChange::Modify { hidden, expire_after_seconds } => {
            let mut parts: Vec<String> = Vec::new();
            if let Some(hidden) = hidden {
                parts.push((if *hidden { text::edit::HIDDEN } else { text::edit::UNHIDDEN }).to_owned());
            }
            if let Some(seconds) = expire_after_seconds {
                parts.push(text::edit::expires(&ttl_text(*seconds)));
            }
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            text::edit::modified(name, &parts)
        }
        IndexChange::Recreate { .. } => {
            let new_name = index_name(next);
            if new_name == name {
                text::edit::recreated(name)
            } else {
                text::edit::created_and_dropped(&new_name, name)
            }
        }
    }
}

fn rebuild_danger(current: &IndexInfo, changed: &[String]) -> Danger {
    Danger::Confirm {
        text: text::edit::recreate_text(
            &changed_text(changed),
            current.options.get("unique") == Some(&Json::Bool(true)),
        ),
        button: text::edit::RECREATE_BUTTON.to_owned(),
    }
}

fn change_plan(subject: &IndexSubject, current: &IndexInfo, next: &IndexDefinition) -> Outcome {
    let change = index_change(&editable_definition(&current.name, &current.key, &current.options), next);
    let after = vec![
        After::Refresh { connection: Some(subject.connection.saved.id.clone()) },
        After::Notify {
            level: Level::Success,
            text: done_text(&current.name, next, &change),
            actions: None,
            details: None,
            element: None,
        },
    ];
    let (title, steps, danger) = match &change {
        IndexChange::None => (text::edit::plan(&current.name), vec![], NO_DANGER),
        IndexChange::Modify { hidden, expire_after_seconds } => (
            text::edit::plan(&current.name),
            modify_steps(subject, &current.name, *hidden, *expire_after_seconds),
            NO_DANGER,
        ),
        IndexChange::Recreate { changed } => (
            text::edit::recreate_title(&current.name, &subject.collection),
            recreate_steps(subject, current, next, changed),
            rebuild_danger(current, changed),
        ),
    };
    run(Plan {
        title,
        steps,
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

fn index_named<'a>(list: &'a IndexList, name: &str) -> Option<&'a IndexInfo> {
    list.indexes.iter().find(|index| index.name == name)
}

/// Feature: index.edit — asks the dialog on the index as listed, then reads `getIndexes` again and decides on the
/// index as it is now (`index.change-plan`): no step, `collMod` in place, or a rebuild after a confirmation.
///
/// # Errors
///
/// When it is not started on an index of a collection of a saved connection, or the answer is a definition the dialog
/// refuses.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some((subject, name)) = subject_with_text(context, answers, "index") else {
        return Err(Failure::new("index.edit needs { connection, database, collection, index }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.edit/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.edit/view", text::VIEW_NO_INDEXES));
    }
    if name == ID_INDEX {
        return Ok(refuse("index.edit/id-index", text::ID_INDEX));
    }
    let mut args = JsonDocument::new();
    args.insert("connection".to_owned(), Json::from(subject.connection.saved.id.as_str()));
    args.insert("database".to_owned(), Json::from(subject.database.as_str()));
    args.insert("collection".to_owned(), Json::from(subject.collection.as_str()));
    let read_args = Json::Object(args.clone());
    if !answers.contains_key("keys") {
        let Some(listed) = answered_list(answers, "indexes")? else {
            return Ok(need_read("indexes", "index.list", read_args));
        };
        let Some(index) = index_named(&listed, &name) else {
            return Ok(refuse("index.edit/gone", text::edit::gone(&name)));
        };
        let definition = editable_definition(&index.name, &index.key, &index.options);
        let target = read_target(&read_args);
        let about = DialogAbout {
            connection: target.connection,
            database: target.database,
            collection: target.collection,
            definition: Some(definition.clone()),
            editing: Some(name.clone()),
            list: Some(listed.clone()),
        };
        return Ok(ask(dialog_question(
            &text::edit::title(&name),
            text::edit::BUTTON,
            Some(&definition),
            Some(&about),
        )));
    }
    let next = match answered_definition(answers) {
        AnsweredDefinition::Definition(next) => next,
        wrong => {
            let code = match wrong {
                AnsweredDefinition::NoKeys => "no-keys",
                AnsweredDefinition::KeysNotAnObject => "keys-not-an-object",
                AnsweredDefinition::OptionsNotAnObject | AnsweredDefinition::Definition(_) => "options-not-an-object",
            };
            return Err(Failure::new(format!(
                "index.edit was answered with a definition the dialog refuses ({code})."
            )));
        }
    };
    let Some(now) = answered_list(answers, "current")? else {
        args.insert("definitionsOnly".to_owned(), Json::Bool(true));
        return Ok(need_read("current", "index.list", Json::Object(args)));
    };
    Ok(match index_named(&now, &name) {
        None => refuse("index.edit/gone", text::edit::gone(&name)),
        Some(current) => change_plan(&subject, current, &next),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.edit", plan };

#[cfg(test)]
mod tests {
    mod index_edit {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::index::dialog::{DialogStart, Editing, open_dialog, view};
        use crate::index::testing::{context_on, mongo_requests, notices, plan_of, refusal_of, started, value};
        use datardo_shared::engine_request::EngineRequest;

        fn context() -> Context {
            context_on(false, "index.edit")
        }

        /// The collection as getIndexes reports it now: `status_1` and `created_1` (TTL 1 day).
        fn now() -> Json {
            json!({
                "indexes": [
                    { "name": "_id_", "key": { "_id": 1 }, "options": { "v": 2 }, "building": false },
                    { "name": "status_1", "key": { "status": 1 }, "options": { "v": 2 }, "building": false },
                    {
                        "name": "created_1",
                        "key": { "created": 1 },
                        "options": { "v": 2, "expireAfterSeconds": 86_400 },
                        "building": false,
                    },
                ],
                "totals": {},
            })
        }

        fn saved(index: &str, keys: Json, options: Json) -> Answers {
            let mut answers = started(json!({ "index": index }), "orders");
            answers.insert("indexes".to_owned(), now());
            answers.insert("keys".to_owned(), value(keys));
            answers.insert("options".to_owned(), value(options));
            answers.insert("current".to_owned(), now());
            answers
        }

        fn command_of(step: &Step) -> Json {
            let Step::Engine(step) = step else { panic!("not an engine step") };
            let EngineRequest::Mongodb(request) = &step.request else { panic!("not a MongoDB step") };
            let first = request.arguments.first().cloned().unwrap_or(Json::Null);
            if request.method == "dropIndex" {
                Json::from(format!("dropIndex {}", first.as_str().unwrap_or("")))
            } else {
                first
            }
        }

        fn commands(plan: &Plan) -> Json {
            Json::Array(plan.steps.iter().map(command_of).collect())
        }

        fn on_failure(step: &Step) -> Option<&OnFailure> {
            let Step::Engine(step) = step else { panic!("not an engine step") };
            step.on_failure.as_ref()
        }

        #[test]
        fn hides_with_one_coll_mod_with_no_confirmation_and_no_rebuild() {
            let shown =
                plan_of(plan(&context(), &saved("status_1", json!({ "status": 1 }), json!({ "hidden": true }))));
            assert_json(
                &commands(&shown),
                &json!([{ "collMod": "orders", "index": { "name": "status_1", "hidden": true } }]),
            );
            assert_json(&shown.danger, &json!({ "kind": "none" }));
            assert_eq!(notices(&shown), ["Index status_1: hidden."]);
        }

        #[test]
        fn changes_a_ttl_from_1_days_to_2_hours_in_place() {
            let shown = plan_of(plan(
                &context(),
                &saved("created_1", json!({ "created": 1 }), json!({ "expireAfterSeconds": 7200 })),
            ));
            assert_json(
                &commands(&shown),
                &json!([{ "collMod": "orders", "index": { "name": "created_1", "expireAfterSeconds": 7200 } }]),
            );
            assert_eq!(notices(&shown), ["Index created_1: documents expire after 2 hours."]);
            let both = plan_of(plan(
                &context(),
                &saved("created_1", json!({ "created": 1 }), json!({ "expireAfterSeconds": 7200, "hidden": true })),
            ));
            assert_eq!(notices(&both), ["Index created_1: hidden, documents expire after 2 hours."]);
        }

        #[test]
        fn asks_to_drop_and_recreate_for_unique_and_recreates_the_index_under_the_same_name() {
            let shown =
                plan_of(plan(&context(), &saved("status_1", json!({ "status": 1 }), json!({ "unique": true }))));
            assert_eq!(shown.title, "Drop and recreate the index status_1 of orders?");
            assert_json(
                &shown.danger,
                &json!({
                    "kind": "confirm",
                    "text": "MongoDB can't change the unique of an existing index: it is dropped and built again with the new definition. Building reads the whole collection, and until it ends queries can't use the index.",
                    "button": "Drop and recreate",
                }),
            );
            assert_json(
                &commands(&shown),
                &json!([
                    "dropIndex status_1",
                    { "createIndexes": "orders", "indexes": [{ "key": { "status": 1 }, "name": "status_1", "unique": true }] },
                ]),
            );
            assert_eq!(notices(&shown), ["Recreated index status_1."]);
        }

        #[test]
        fn builds_the_new_index_first_and_drops_the_old_one_afterwards_when_the_keys_and_the_name_change() {
            let shown = plan_of(plan(
                &context(),
                &saved("status_1", json!({ "status": 1, "created": -1 }), json!({ "name": "byStatus" })),
            ));
            assert_json(
                &commands(&shown),
                &json!([
                    { "createIndexes": "orders", "indexes": [{ "key": { "status": 1, "created": -1 }, "name": "byStatus" }] },
                    "dropIndex status_1",
                ]),
            );
            let Some(OnFailure::Instead { codes, .. }) = on_failure(&shown.steps[0]) else { panic!("not instead") };
            assert_eq!(codes.clone(), Some(vec![json!(85), json!(86)]));
            // Dropped first when the two could not be side by side: the second drop finding nothing is no failure.
            assert_json(&on_failure(&shown.steps[1]), &json!({ "kind": "instead", "steps": [], "codes": [27] }));
            assert_eq!(notices(&shown), ["Created index byStatus and dropped status_1."]);
        }

        #[test]
        fn drops_the_old_index_first_under_another_name_with_the_same_keys_and_options() {
            let shown =
                plan_of(plan(&context(), &saved("status_1", json!({ "status": 1 }), json!({ "name": "byStatus" }))));
            assert_json(
                &commands(&shown),
                &json!([
                    "dropIndex status_1",
                    { "createIndexes": "orders", "indexes": [{ "key": { "status": 1 }, "name": "byStatus" }] },
                ]),
            );
        }

        #[test]
        fn creates_the_index_again_as_it_was_when_the_new_definition_is_refused() {
            let shown = plan_of(plan(
                &context(),
                &saved("created_1", json!({ "created": 1 }), json!({ "unique": true, "expireAfterSeconds": 86_400 })),
            ));
            let Some(OnFailure::Instead { steps, .. }) = on_failure(&shown.steps[1]) else { panic!("not instead") };
            assert_json(
                &command_of(&steps[0]),
                &json!({
                    "createIndexes": "orders",
                    "indexes": [{ "key": { "created": 1 }, "name": "created_1", "expireAfterSeconds": 86_400 }],
                }),
            );
        }

        #[test]
        fn disables_save_changes_and_says_no_changes_yet_without_changes() {
            let shown = plan_of(plan(&context(), &saved("status_1", json!({ "status": 1 }), json!({}))));
            assert!(shown.steps.is_empty());
            assert_eq!(notices(&shown), ["No changes to the index status_1."]);
            let definition = IndexDefinition {
                keys: json!({ "status": 1 }).as_object().cloned().unwrap(),
                options: JsonDocument::new(),
            };
            let state = open_dialog(DialogStart {
                collection: "orders".to_owned(),
                definition: None,
                editing: Some(Editing { name: "status_1".to_owned(), definition }),
                list: Some(serde_json::from_value(now()).unwrap()),
            });
            assert!(!view(&state).main.enabled);
            assert_eq!(view(&state).note.as_deref(), Some("No changes yet."));
        }

        #[test]
        fn shows_the_steps_of_a_rebuild_in_order_and_says_it_cannot_be_undone_from_the_undo_history() {
            let shown =
                plan_of(plan(&context(), &saved("status_1", json!({ "status": 1 }), json!({ "unique": true }))));
            let texts: Vec<&str> = shown.steps.iter().map(Step::text).collect();
            assert_eq!(texts.len(), 2);
            assert_eq!(texts[0], "db.orders.dropIndex(\"status_1\")");
            assert!(texts[1].contains("createIndexes"));
            assert_json(
                &shown.undo,
                &json!({ "cannot": "An index is not a document: this can't be undone from the undo history." }),
            );
            assert_eq!(mongo_requests(&shown).len(), 2);
        }

        #[test]
        fn says_that_an_index_dropped_meanwhile_no_longer_exists() {
            let mut gone = saved("status_1", json!({ "status": 1 }), json!({ "hidden": true }));
            gone.insert("current".to_owned(), json!({ "indexes": [], "totals": {} }));
            assert_eq!(
                refusal_of(plan(&context(), &gone)),
                ("index.edit/gone".to_owned(), "The index status_1 no longer exists.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "index": "_id_" }), "orders"))).0,
                "index.edit/id-index"
            );
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.edit"), &started(json!({ "index": "status_1" }), "orders"))).0,
                "index.edit/read-only"
            );
            let mut answers = started(json!({ "index": "status_1" }), "orders");
            answers.insert("indexes".to_owned(), now());
            let Ok(Outcome::Ask { question }) = plan(&context(), &answers) else { panic!("not a question") };
            assert_eq!(question.title, "Edit index · status_1");
        }
    }
}
