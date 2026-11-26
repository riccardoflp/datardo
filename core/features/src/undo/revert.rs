//! Ported from `src/features/undo/revert.ts`
//! Feature: undo.revert — puts the documents or the keys of an operation back as they were: deletes what it created,
//! restores what it changed, creates again what it deleted, with the same BSON types and the same bytes. The undo is
//! an operation too, so it can be undone (redo).

use super::changed_since::{
    ChangedSince, RecordKey, UndoChoice, UndoQuestion, changed_line, changed_since, undo_button,
};
use super::note::undo_note;
use super::reads::operation::{OPERATION_READ, OperationRead, operation_args, operation_read_of};
use super::revert_plan::{RevertInput, revert_steps};
use super::state::history::{entry_by_id, undo_of};
use super::text::{counted, revert_text};
use super::types::{
    Keeps, OperationId, OperationRecords, UndoEntry, app_step, arguments_of, entry_engine, entry_target, keeps_json,
    operation_id, undo_settings, unit_of, where_text,
};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, Step, Undo, ask, need_read,
    refuse, run,
};
use datardo_shared::ids::Place;
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::connections::saved_connection;
use serde::Serialize;
use serde_json::json;
use std::collections::HashSet;

/// The operation an undo was started on: `args.operation`.
#[must_use]
pub fn argument_operation(answers: &Answers) -> Option<OperationId> {
    arguments_of(answers).get("operation").and_then(Json::as_str).map(operation_id)
}

/// Why an operation cannot be undone now, as a refusal; its saved connection when it can.
///
/// # Errors
/// The refusal: the operation is gone or already undone, its connection no longer exists or is read-only.
#[allow(clippy::result_large_err)]
pub fn revert_refusal<'a>(
    context: &'a Context,
    operation: Option<&OperationId>,
) -> Result<&'a ConnectionView, Outcome> {
    let Some(entry) = operation.and_then(|operation| entry_by_id(undo_of(&context.state), operation)) else {
        return Err(refuse("undo.revert/gone", revert_text::GONE));
    };
    if entry.undone.is_some() {
        return Err(refuse("undo.revert/already-undone", revert_text::ALREADY_UNDONE));
    }
    let Some(connection) = saved_connection(&context.state.connections, &entry.connection) else {
        return Err(refuse("undo.revert/no-connection", revert_text::no_connection(&entry.connection_name)));
    };
    if connection.saved.read_only {
        return Err(refuse("undo.revert/read-only", revert_text::read_only(&connection.saved.name)));
    }
    Ok(connection)
}

/// *The undo deletes 2 inserted documents, restores 3 updated documents, inserts again 1 deleted document.*
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn what_the_undo_does(records: &OperationRecords, taken: &HashSet<String>) -> String {
    // Whether each record taken was there before, and after.
    let chosen: Vec<(bool, bool)> = match records {
        OperationRecords::Documents { docs } => docs
            .iter()
            .filter(|each| taken.contains(&each.record_key()))
            .map(|each| (each.before.is_some(), each.after.is_some()))
            .collect(),
        OperationRecords::Keys { keys } => keys
            .iter()
            .filter(|each| taken.contains(&each.record_key()))
            .map(|each| (each.before.is_some(), each.after.is_some()))
            .collect(),
    };
    let inserted = chosen.iter().filter(|(before, _)| !before).count();
    let deleted = chosen.iter().filter(|(before, after)| *before && !after).count();
    let updated = chosen.len() - inserted - deleted;
    let part = |count: usize, text: fn(f64) -> String| if count > 0 { text(count as f64) } else { String::new() };
    let parts = match records {
        OperationRecords::Documents { .. } => [
            part(inserted, revert_text::deletes_inserted),
            part(updated, revert_text::restores_updated),
            part(deleted, revert_text::inserts_deleted),
        ],
        OperationRecords::Keys { .. } => [
            part(inserted, revert_text::deletes_created),
            part(updated, revert_text::restores_changed),
            part(deleted, revert_text::creates_deleted),
        ],
    };
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    revert_text::documents_what(&parts)
}

/// **Undo all** or **Undo unchanged only**, with the line of `undo.changed-since`.
fn choice_question(entry: &UndoEntry, found: &ChangedSince) -> Outcome {
    let choice = |value: &str, label: &str| Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: None,
        color: None,
        element: None,
    };
    ask(Question {
        title: revert_text::question(&entry.title, &where_text(&entry.connection_name, entry)),
        text: found.line.clone(),
        button: revert_text::UNDO.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "choice".to_owned(),
            label: revert_text::CHOICE.to_owned(),
            choices: vec![choice("all", revert_text::UNDO_ALL), choice("unchanged", revert_text::UNDO_UNCHANGED)],
            default: Some("all".to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn choice_of(answers: &Answers) -> Option<UndoChoice> {
    match answers.get("choice").and_then(Json::as_str) {
        Some("all") => Some(UndoChoice::All),
        Some("unchanged") => Some(UndoChoice::Unchanged),
        _ => None,
    }
}

/// What follows a successful undo: the message in the page when started from it, a notification otherwise.
fn after_undo(context: &Context, entry: &UndoEntry, message: &str) -> Vec<After> {
    let refresh = After::Refresh { connection: Some(entry.connection.clone()) };
    if context.place == Some(Place::Table) {
        vec![refresh]
    } else {
        vec![
            After::Notify {
                level: Level::Success,
                text: message.to_owned(),
                actions: None,
                details: None,
                element: None,
            },
            refresh,
        ]
    }
}

/// Feature: undo.revert. `args.operation` is the operation; `answers.operation` the read of its file and records now.
///
/// # Errors
/// When a key's name or dump in the file is not base64, or a `datardo.undo` setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let operation = argument_operation(answers);
    let connection = match revert_refusal(context, operation.as_ref()) {
        Ok(connection) => connection,
        Err(refusal) => return Ok(refusal),
    };
    let (Some(operation), Some(entry)) =
        (operation.as_ref(), operation.as_ref().and_then(|operation| entry_by_id(undo_of(&context.state), operation)))
    else {
        return Ok(refuse("undo.revert/gone", revert_text::GONE));
    };
    let Some(read) = operation_read_of(answers.get("operation").unwrap_or(&Json::Null)) else {
        return Ok(need_read("operation", OPERATION_READ, operation_args(operation, None)));
    };
    let OperationRead::Read { records, current, .. } = read else {
        return Ok(refuse("undo.revert/gone", revert_text::GONE));
    };
    let found = changed_since(&records, &current);
    let choice = choice_of(answers);
    if found.question == UndoQuestion::AllOrUnchanged && choice.is_none() {
        return Ok(choice_question(entry, &found));
    }
    let target = entry_target(entry);
    let reverted = revert_steps(
        RevertInput { target: &target, records: &records, current: &current },
        &found,
        choice,
        &entry.title,
    )?;
    let where_ = where_text(&connection.saved.name, entry);
    #[allow(clippy::cast_precision_loss)]
    let taken = reverted.taken as f64;
    let note =
        undo_note(connection, &Undo::Keeps { keeps: Json::Null }, taken, &undo_settings(&context.state.settings)?);
    let undo = if note.recorded {
        Undo::Keeps { keeps: keeps_json(&Keeps::Images { images: to_json(&reverted.keeps) }) }
    } else {
        Undo::Cannot { cannot: note.line }
    };
    let engine = entry_engine(entry);
    let message = revert_text::undid(&entry.title, taken, unit_of(engine), &where_);
    let taken_keys: HashSet<String> = taken_of(&records, &found, choice).into_iter().collect();
    let what = what_the_undo_does(&records, &taken_keys);
    let text = [Some(what.as_str()), changed_line(&found, choice)].into_iter().flatten().collect::<Vec<_>>().join("\n");
    let mut steps: Vec<Step> = reverted.steps.into_iter().map(Step::Engine).collect();
    steps.push(app_step(
        "undo.mark-undone",
        mark_args(context, operation, &message),
        revert_text::mark_undone(&entry.title),
    ));
    Ok(run(Plan {
        title: reverted.title,
        steps,
        danger: Danger::Confirm { text, button: undo_button(&found, choice).to_owned() },
        touches: Some(counted(taken, unit_of(engine))),
        undo,
        publishes: engine == EngineName::Mongodb,
        after: after_undo(context, entry, &message),
    }))
}

/// Feature: undo.revert.
pub const REVERT: OperationFeature = OperationFeature { id: "undo.revert", plan };

fn mark_args(context: &Context, operation: &OperationId, message: &str) -> Json {
    if context.place == Some(Place::Table) {
        json!({ "operation": operation, "pageMessage": message })
    } else {
        json!({ "operation": operation })
    }
}

fn taken_of(records: &OperationRecords, found: &ChangedSince, choice: Option<UndoChoice>) -> Vec<String> {
    let all: Vec<String> = match records {
        OperationRecords::Documents { docs } => docs.iter().map(RecordKey::record_key).collect(),
        OperationRecords::Keys { keys } => keys.iter().map(RecordKey::record_key).collect(),
    };
    if choice != Some(UndoChoice::Unchanged) {
        return all;
    }
    let changed: HashSet<&String> = found.changed.iter().collect();
    all.into_iter().filter(|key| !changed.contains(key)).collect()
}

/// How an undo the runner carried out ended: how many documents or keys it took, how many failed, and the error.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RevertOutcome {
    /// How many documents or keys it took.
    pub taken: usize,
    /// How many failed.
    pub failed: usize,
    /// The error of the failed ones.
    pub error: Option<String>,
}

/// The result of an undo as its card says it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RevertReport {
    /// *Undid …*, or *Undo of … incomplete: …*.
    pub text: String,
    /// Whether some failed.
    pub failed: bool,
}

/// The result of an undo as its card says it, for the runner: *Undid …*, or *Undo of … incomplete: …* when some
/// failed.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn revert_report(entry: &UndoEntry, connection_name: &str, outcome: &RevertOutcome) -> RevertReport {
    let unit = unit_of(entry_engine(entry));
    if outcome.failed > 0 {
        return RevertReport {
            text: revert_text::incomplete(
                &entry.title,
                outcome.failed as f64,
                outcome.taken as f64,
                unit,
                outcome.error.as_deref().unwrap_or(""),
            ),
            failed: true,
        };
    }
    RevertReport {
        text: revert_text::undid(&entry.title, outcome.taken as f64, unit, &where_text(connection_name, entry)),
        failed: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::files::records::records_json;
    use crate::undo::testing::{
        assert_match, cache, changed, entry, key_entry, local, outcome_of, plan_of, revert, steps_of,
    };
    use crate::undo::types::{DocumentRecord, KeyFingerprint, KeyImage, KeyRecord, fingerprint};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::js::base64_encode;

    const ORDER: &str = "b3JkZXJzOjQy";
    const SESSION: &str = "c2Vzc2lvbjo5";

    /// The answer of the read of the operation: its records and how they are now.
    fn operation(records: &OperationRecords, current: Json) -> Json {
        json!({ "operation": { "records": records_json(records), "current": current } })
    }

    fn updated() -> OperationRecords {
        OperationRecords::Documents {
            docs: (1..=3)
                .map(|id| DocumentRecord {
                    id: json!(id),
                    before: Some(json!({ "_id": id, "n": { "$numberInt": "1" } })),
                    after: Some(fingerprint(&format!("f{id}"))),
                })
                .collect(),
        }
    }

    fn documents_now(changed: &[i32]) -> Json {
        json!({
            "docs": (1..=3).map(|id| json!({
                "id": id,
                "document": { "_id": id, "n": { "$numberInt": "2" } },
                "fingerprint": if changed.contains(&id) { "since".to_owned() } else { format!("f{id}") },
            })).collect::<Vec<_>>(),
        })
    }

    fn bulk_of(outcome: &Decided<Outcome>) -> Json {
        match steps_of(outcome).first() {
            Some(Step::Engine(step)) => match &step.request {
                EngineRequest::Mongodb(request) => request.arguments[0].clone(),
                EngineRequest::Redis(_) => Json::Null,
            },
            _ => Json::Null,
        }
    }

    fn redis_words(outcome: &Decided<Outcome>) -> Vec<String> {
        match steps_of(outcome).first() {
            Some(Step::Engine(step)) => match &step.request {
                EngineRequest::Redis(request) => {
                    request.command.iter().map(|word| String::from_utf8_lossy(word.as_slice()).into_owned()).collect()
                }
                EngineRequest::Mongodb(_) => vec![],
            },
            _ => vec![],
        }
    }

    fn btoa(text: &str) -> String {
        base64_encode(text.as_bytes())
    }

    mod undo_revert {
        use super::*;

        #[test]
        fn reads_the_operation_first_then_puts_back_every_changed_field_with_its_bson_type() {
            assert_match(
                &outcome_of(revert(Some(&entry(&json!({}))), &json!({}), None, None, &json!({}))),
                &json!({ "kind": "read", "need": { "key": "operation", "args": { "operation": "op-1" } } }),
            );
            let outcome =
                revert(Some(&entry(&json!({}))), &operation(&updated(), documents_now(&[])), None, None, &json!({}));
            assert_eq!(
                bulk_of(&outcome),
                json!(
                    (1..=3)
                        .map(|id| json!({
                            "replaceOne": {
                                "filter": { "_id": id },
                                "replacement": { "_id": id, "n": { "$numberInt": "1" } },
                                "upsert": true,
                            },
                        }))
                        .collect::<Vec<_>>()
                )
            );
        }

        #[test]
        fn inserts_the_deleted_documents_again_with_their_ids_and_deletes_inserted_ones() {
            let deleted = OperationRecords::Documents {
                docs: vec![DocumentRecord { id: json!(7), before: Some(json!({ "_id": 7 })), after: None }],
            };
            assert_eq!(
                bulk_of(&revert(
                    Some(&entry(&json!({}))),
                    &operation(&deleted, json!({ "docs": [] })),
                    None,
                    None,
                    &json!({})
                )),
                json!([{ "replaceOne": { "filter": { "_id": 7 }, "replacement": { "_id": 7 }, "upsert": true } }])
            );
            let inserted = OperationRecords::Documents {
                docs: vec![DocumentRecord { id: json!(8), before: None, after: Some(fingerprint("i")) }],
            };
            let now = json!({ "docs": [{ "id": 8, "document": { "_id": 8 }, "fingerprint": "i" }] });
            assert_eq!(
                bulk_of(&revert(Some(&entry(&json!({}))), &operation(&inserted, now), None, None, &json!({}))),
                json!([{ "deleteOne": { "filter": { "_id": 8 } } }])
            );
        }

        #[test]
        fn restores_a_deleted_hash_with_the_90_seconds_it_had_left_in_db0() {
            let records = OperationRecords::Keys {
                keys: vec![KeyRecord {
                    key: ORDER.into(),
                    before: Some(KeyImage { dump: btoa("hash"), pttl: 90_000.0, type_: "hash".into() }),
                    after: None,
                }],
            };
            let outcome = revert(
                Some(&key_entry(&json!({}))),
                &operation(&records, json!({ "keys": [] })),
                None,
                None,
                &json!({}),
            );
            assert_eq!(redis_words(&outcome), ["RESTORE", "orders:42", "90000", "hash", "REPLACE"]);
            let Some(Step::Engine(step)) = steps_of(&outcome).first().cloned() else { panic!("an engine step") };
            assert_match(&step.request, &json!({ "engine": "redis", "database": 0 }));
        }

        #[test]
        fn sends_del_for_a_key_the_operation_created() {
            let records = OperationRecords::Keys {
                keys: vec![KeyRecord {
                    key: SESSION.into(),
                    before: None,
                    after: Some(KeyFingerprint { sha1: fingerprint("x"), expires_at: None }),
                }],
            };
            let now = json!({
                "keys": [{
                    "key": SESSION,
                    "image": { "dump": btoa("x"), "pttl": -1, "type": "string" },
                    "fingerprint": { "sha1": "x", "expiresAt": null },
                }],
            });
            assert_eq!(
                redis_words(&revert(Some(&key_entry(&json!({}))), &operation(&records, now), None, None, &json!({}))),
                ["DEL", "session:9"]
            );
        }

        #[test]
        fn asks_undo_all_or_undo_unchanged_only_and_the_second_leaves_what_changed_and_still_marks_the_operation_undone()
         {
            let answers = operation(&updated(), documents_now(&[2]));
            assert_match(
                &outcome_of(revert(Some(&entry(&json!({}))), &answers, None, None, &json!({}))),
                &json!({
                    "kind": "ask",
                    "question": { "title": "Undo \"Update many in shop.orders\" in Local › shop.orders?" },
                }),
            );
            let mut unchanged = answers.clone();
            unchanged["choice"] = json!("unchanged");
            let outcome = revert(Some(&entry(&json!({}))), &unchanged, None, None, &json!({}));
            assert_eq!(bulk_of(&outcome).as_array().map(Vec::len), Some(2));
            assert_match(
                steps_of(&outcome).last().unwrap(),
                &json!({ "kind": "app", "action": "undo.mark-undone", "args": { "operation": "op-1" } }),
            );
            assert_match(&plan_of(outcome).danger, &json!({ "button": "Undo" }));
        }

        #[test]
        fn says_what_it_undid_in_which_connection_and_target() {
            let outcome = plan_of(revert(
                Some(&entry(&json!({}))),
                &operation(&updated(), documents_now(&[])),
                None,
                None,
                &json!({}),
            ));
            assert!(outcome.after.contains(&After::Notify {
                level: Level::Success,
                text: "Undid \"Update many in shop.orders\": 3 documents in Local › shop.orders.".into(),
                actions: None,
                details: None,
                element: None,
            }));
            assert_eq!(
                revert_report(
                    &key_entry(&json!({})),
                    "Cache local",
                    &RevertOutcome { taken: 5, failed: 0, error: None }
                )
                .text,
                "Undid \"Delete the key orders:42\": 5 keys in Cache local › db0."
            );
        }

        #[test]
        fn says_an_undo_is_incomplete_when_some_failed() {
            assert_eq!(
                revert_report(
                    &entry(&json!({})),
                    "Local",
                    &RevertOutcome { taken: 5, failed: 2, error: Some("E11000".into()) }
                ),
                RevertReport {
                    text: "Undo of \"Update many in shop.orders\" incomplete: 2 documents of 5 failed: E11000".into(),
                    failed: true,
                }
            );
        }

        #[test]
        fn titles_the_undo_undo_x_and_that_of_undo_x_redo_x() {
            let answers = operation(&updated(), documents_now(&[]));
            assert_eq!(
                plan_of(revert(Some(&entry(&json!({}))), &answers, None, None, &json!({}))).title,
                "Undo: Update many in shop.orders"
            );
            let again = entry(&json!({ "title": "Undo: Update many in shop.orders" }));
            assert_eq!(
                plan_of(revert(Some(&again), &answers, None, None, &json!({}))).title,
                "Redo: Update many in shop.orders"
            );
        }

        #[test]
        fn publishes_the_undo_of_documents_like_any_other_write_and_refreshes_the_open_tabs() {
            let result = plan_of(revert(
                Some(&entry(&json!({}))),
                &operation(&updated(), documents_now(&[])),
                None,
                None,
                &json!({}),
            ));
            assert!(result.publishes);
            assert!(result.after.contains(&After::Refresh { connection: Some("c-local".into()) }));
        }

        #[test]
        fn says_the_undo_itself_cannot_be_undone_with_stop_keeping_undo_history_on_or_over_the_limit() {
            let answers = operation(&updated(), documents_now(&[]));
            let stopped = [changed(&local(), &json!({ "keepsUndo": false })), cache()];
            let off = plan_of(revert(Some(&entry(&json!({}))), &answers, None, Some(&stopped[..]), &json!({})));
            assert_eq!(
                off.undo,
                Undo::Cannot { cannot: "The undo history is off for this connection: this can't be undone.".into() }
            );
            let recorded = plan_of(revert(Some(&entry(&json!({}))), &answers, None, None, &json!({})));
            assert!(matches!(recorded.undo, Undo::Keeps { .. }));
            let limited = json!({ "datardo.undo.maxDocumentsPerOperation": 2 });
            let over = plan_of(revert(Some(&entry(&json!({}))), &answers, None, None, &limited));
            assert_eq!(
                over.undo,
                Undo::Cannot {
                    cannot: "This can't be undone: the undo history keeps operations of up to 2 documents.".into()
                }
            );
        }

        #[test]
        fn shows_the_message_in_the_page_when_started_from_it_and_no_notification() {
            let result = plan_of(revert(
                Some(&entry(&json!({}))),
                &operation(&updated(), documents_now(&[])),
                Some(Place::Table),
                None,
                &json!({}),
            ));
            assert!(!result.after.iter().any(|each| matches!(each, After::Notify { .. })));
            let Some(Step::App(step)) = result.steps.last() else { panic!("an app step") };
            assert!(step.args["pageMessage"].is_string());
        }

        #[test]
        fn is_refused_on_a_connection_made_read_only_since_and_sends_nothing() {
            let read_only = [changed(&local(), &json!({ "readOnly": true })), cache()];
            assert_eq!(
                outcome_of(revert(Some(&entry(&json!({}))), &json!({}), None, Some(&read_only[..]), &json!({}))),
                refuse("undo.revert/read-only", "The connection Local is read-only: nothing can be undone through it.")
            );
        }
    }
}
