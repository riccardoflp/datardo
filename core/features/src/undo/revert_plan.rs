//! Ported from `src/features/undo/revert-plan.ts`
//! Feature: undo.revert-plan — the steps an undo sends, and what it records of its own, from the operation's records.
//!
//! `undo.revert` builds its plan with [`revert_steps`]; the runner's revert (the undo started from the page or by
//! `undo.last`) calls the same function, so the steps the confirmation shows are the steps that are sent.

use super::changed_since::{ChangedSince, Current, Now, RecordKey, UndoChoice, now_by_record};
use super::reads::keep::{BeforeRead, DocumentImage, KeyImageRead};
use super::text::revert_text;
use super::types::{DocumentRecord, KeyRecord, OperationRecords, base64_bytes, bytes_of_base64, same_value_key};
use crate::runner::step_text::{StepToWrite, step_text};
use crate::task::show::size_text;
use datardo_shared::engine_request::{EngineRequest, MongoRequest, RedisRequest, redis_command_bytes};
use datardo_shared::feature::{Decided, EngineStep, Failure};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_number_text, utf16_length};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::HashSet;

/// Documents are put back by `bulkWrite` in steps of 1,000.
pub const REVERT_BATCH: usize = 1000;

/// What an undo starts from: the operation's target (a collection or a Redis database, as
/// [`entry_target`](super::types::entry_target) gives it), its records, and the same documents or keys as they are now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RevertInput<'a> {
    /// The operation's target.
    pub target: &'a Target,
    /// The records of its file.
    pub records: &'a OperationRecords,
    /// The same documents or keys as they are now.
    pub current: &'a Current,
}

/// The steps of an undo, what it keeps for its own record, its title, and how many documents or keys it takes.
#[derive(Clone, PartialEq, Debug)]
pub struct RevertSteps {
    /// The steps that put the documents or keys back; running them twice leaves the same result.
    pub steps: Vec<EngineStep>,
    /// What the undo keeps for its own record (so that it can be undone in its turn), as `undo.keep` answers it.
    pub keeps: BeforeRead,
    /// The undo's title: [`undo_title`] of the operation's.
    pub title: String,
    /// How many documents or keys it takes.
    pub taken: usize,
}

/// `Undo: <title>`; the undo of `Undo: X` is `Redo: X`, and the undo of `Redo: X` is `Undo: X`.
#[must_use]
pub fn undo_title(title: &str) -> String {
    if let Some(rest) = title.strip_prefix("Undo: ") {
        return format!("Redo: {rest}");
    }
    if let Some(rest) = title.strip_prefix("Redo: ") {
        return format!("Undo: {rest}");
    }
    format!("Undo: {title}")
}

/// The records an undo takes: all, or those unchanged since after **Undo unchanged only**.
fn taken<'a, T: RecordKey>(records: &'a [T], changed: &ChangedSince, choice: Option<UndoChoice>) -> Vec<&'a T> {
    if choice != Some(UndoChoice::Unchanged) {
        return records.iter().collect();
    }
    let changed_keys: HashSet<&str> = changed.changed.iter().map(String::as_str).collect();
    records.iter().filter(|record| !changed_keys.contains(record.record_key().as_str())).collect()
}

fn document_operation(record: &DocumentRecord) -> Json {
    match &record.before {
        None => json!({ "deleteOne": { "filter": { "_id": record.id } } }),
        Some(before) => {
            json!({ "replaceOne": { "filter": { "_id": record.id }, "replacement": before, "upsert": true } })
        }
    }
}

fn connection_of(target: &Target) -> ConnectionId {
    target.connection().cloned().unwrap_or_default()
}

fn document_steps(target: &Target, records: &[&DocumentRecord]) -> Vec<EngineStep> {
    let Target::Collection { connection, database, collection } = target else {
        return vec![];
    };
    records
        .chunks(REVERT_BATCH)
        .map(|batch| {
            let operations: Vec<Json> = batch.iter().map(|record| document_operation(record)).collect();
            let request = EngineRequest::Mongodb(MongoRequest {
                database: database.clone(),
                collection: Some(collection.clone()),
                method: "bulkWrite".to_owned(),
                arguments: vec![Json::Array(operations), json!({ "ordered": false })],
                limit: None,
                time_limit_ms: None,
                session: None,
            });
            let text = step_text(StepToWrite::Engine(&request), Some(target));
            EngineStep {
                text,
                on_failure: None,
                group: None,
                connection: connection.clone(),
                request,
                writes: true,
                fed: None,
            }
        })
        .collect()
}

fn database_of(target: &Target) -> u32 {
    match target {
        Target::RedisDatabase { database, .. } => *database,
        _ => 0,
    }
}

/// The bytes of a text in base64, or the error `atob` throws.
fn decoded(base64: &str) -> Decided<Vec<u8>> {
    bytes_of_base64(base64).ok_or_else(|| Failure::new("Invalid character"))
}

/// `RESTORE <key> <ttl> <dump> REPLACE`, with `<ttl>` the `PTTL` kept or `0` when it had no expiry; `DEL` for a key
/// created.
fn key_step(target: &Target, record: &KeyRecord) -> Decided<EngineStep> {
    let key = Bytes(decoded(&record.key)?);
    let connection = connection_of(target);
    let Some(before) = &record.before else {
        let request =
            EngineRequest::Redis(redis_command_bytes(database_of(target), vec![Bytes::from_text("DEL"), key]));
        let text = step_text(StepToWrite::Engine(&request), Some(target));
        return Ok(EngineStep { text, on_failure: None, group: None, connection, request, writes: true, fed: None });
    };
    let ttl = Bytes::from_text(&js_number_text(if before.pttl < 0.0 { 0.0 } else { before.pttl }));
    let restore = Bytes::from_text("RESTORE");
    let request = EngineRequest::Redis(RedisRequest {
        database: database_of(target),
        command: vec![
            restore.clone(),
            key.clone(),
            ttl.clone(),
            Bytes(decoded(&before.dump)?),
            Bytes::from_text("REPLACE"),
        ],
        time_limit_ms: None,
    });
    let shown = EngineRequest::Redis(redis_command_bytes(database_of(target), vec![restore, key, ttl]));
    let text = format!(
        "{} {} REPLACE",
        step_text(StepToWrite::Engine(&shown), Some(target)),
        revert_text::dump(&size_text(base64_bytes(&before.dump)))
    );
    Ok(EngineStep { text, on_failure: None, group: None, connection, request, writes: true, fed: None })
}

/// What the undo keeps for its own record: each record taken as it is now, as *did not exist* when it does not.
fn undo_keeps(records: &OperationRecords, chosen: &HashSet<String>, current: &Current) -> BeforeRead {
    let now = now_by_record(current);
    match records {
        OperationRecords::Documents { docs } => BeforeRead::Documents {
            docs: docs
                .iter()
                .filter(|record| chosen.contains(&record.record_key()))
                .map(|record| {
                    let found = match now.get(&record.record_key()) {
                        Some(Now::Document(found)) => Some(*found),
                        _ => None,
                    };
                    let document = found.map(|found| &found.document).filter(|document| !document.is_null());
                    let sized = document.cloned().unwrap_or_else(|| json!({ "_id": record.id }));
                    #[allow(clippy::cast_precision_loss)]
                    let size = utf16_length(&same_value_key(&sized)) as f64;
                    DocumentImage {
                        id: record.id.clone(),
                        before: document.cloned(),
                        before_fingerprint: found.map(|found| found.fingerprint.clone()),
                        size,
                    }
                })
                .collect(),
        },
        OperationRecords::Keys { keys } => BeforeRead::Keys {
            keys: keys
                .iter()
                .filter(|record| chosen.contains(&record.record_key()))
                .map(|record| {
                    let found = match now.get(&record.record_key()) {
                        Some(Now::Key(found)) => Some(*found),
                        _ => None,
                    };
                    KeyImageRead {
                        key: record.key.clone(),
                        before: found.map(|found| found.image.clone()),
                        before_fingerprint: found.map(|found| found.fingerprint.clone()),
                    }
                })
                .collect(),
        },
    }
}

/// Feature: undo.revert-plan. The steps of the undo of an operation, from its records and how they are now: a
/// `bulkWrite` of 1,000 documents at most per step (`deleteOne` for a document inserted, `replaceOne` with `upsert`
/// for one updated or deleted), or for each key `DEL` (created) or `RESTORE … REPLACE` (changed or deleted). With
/// `choice` **Undo unchanged only**, the records `changed` names are left out. The steps are idempotent: running them
/// twice leaves the same documents and keys.
///
/// # Errors
/// When a key's name or dump is not base64, as `atob` throws.
pub fn revert_steps(
    input: RevertInput<'_>,
    changed: &ChangedSince,
    choice: Option<UndoChoice>,
    title: &str,
) -> Decided<RevertSteps> {
    let RevertInput { target, records, current } = input;
    match records {
        OperationRecords::Documents { docs } => {
            let docs = taken(docs, changed, choice);
            let chosen = docs.iter().map(|record| record.record_key()).collect();
            Ok(RevertSteps {
                steps: document_steps(target, &docs),
                keeps: undo_keeps(records, &chosen, current),
                title: undo_title(title),
                taken: docs.len(),
            })
        }
        OperationRecords::Keys { keys } => {
            let keys = taken(keys, changed, choice);
            let chosen = keys.iter().map(|record| record.record_key()).collect();
            Ok(RevertSteps {
                steps: keys.iter().map(|record| key_step(target, record)).collect::<Decided<_>>()?,
                keeps: undo_keeps(records, &chosen, current),
                title: undo_title(title),
                taken: keys.len(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::changed_since::{DocumentNow, KeyNow, changed_since};
    use crate::undo::kept::{Candidates, DocumentCandidate, kept_records};
    use crate::undo::testing::assert_json;
    use crate::undo::types::{KeyFingerprint, KeyImage, fingerprint};
    use datardo_shared::js::base64_encode;
    use datardo_shared::json::to_json;

    const SESSION: &str = "c2Vzc2lvbjo5";
    const ORDER: &str = "b3JkZXJzOjQy";

    fn orders() -> Target {
        Target::Collection { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() }
    }

    fn db0() -> Target {
        Target::RedisDatabase { connection: "c-cache".into(), database: 0 }
    }

    fn dump_of(text: &str) -> String {
        base64_encode(text.as_bytes())
    }

    fn image(text: &str, pttl: f64) -> KeyImage {
        KeyImage { dump: dump_of(text), pttl, type_: "string".into() }
    }

    fn revert(target: &Target, records: &OperationRecords, current: &Current) -> RevertSteps {
        revert_steps(RevertInput { target, records, current }, &changed_since(records, current), None, "Edit").unwrap()
    }

    fn bulk(step: Option<&EngineStep>) -> Json {
        match step.map(|step| &step.request) {
            Some(EngineRequest::Mongodb(request)) => request.arguments[0].clone(),
            _ => Json::Null,
        }
    }

    fn words(step: Option<&EngineStep>) -> Vec<String> {
        match step.map(|step| &step.request) {
            Some(EngineRequest::Redis(request)) => {
                request.command.iter().map(|word| String::from_utf8_lossy(word.as_slice()).into_owned()).collect()
            }
            _ => vec![],
        }
    }

    fn doc(id: Json, before: Option<Json>, after: Option<&str>) -> DocumentRecord {
        DocumentRecord { id, before, after: after.map(fingerprint) }
    }

    fn now_doc(id: Json, document: Json, found: &str) -> DocumentNow {
        DocumentNow { id, document, fingerprint: fingerprint(found) }
    }

    mod undo_revert_plan {
        use super::*;

        #[test]
        fn deletes_an_inserted_document_and_keeps_it_as_it_is_now() {
            let result = revert(
                &orders(),
                &OperationRecords::Documents { docs: vec![doc(json!(1), None, Some("a"))] },
                &Current::Documents { docs: vec![now_doc(json!(1), json!({ "_id": 1, "a": 1 }), "a")] },
            );
            assert_eq!(bulk(result.steps.first()), json!([{ "deleteOne": { "filter": { "_id": 1 } } }]));
            // The size is that of `{"_id":1,"a":1}`.
            assert_json(
                &result.keeps,
                &json!({
                    "kind": "documents",
                    "docs": [{ "id": 1, "before": { "_id": 1, "a": 1 }, "beforeFingerprint": "a", "size": 15 }],
                }),
            );
        }

        #[test]
        fn replaces_an_updated_document_with_what_it_was_upserting() {
            let result = revert(
                &orders(),
                &OperationRecords::Documents {
                    docs: vec![doc(json!(2), Some(json!({ "_id": 2, "a": 1 })), Some("b"))],
                },
                &Current::Documents { docs: vec![now_doc(json!(2), json!({ "_id": 2, "a": 2 }), "c")] },
            );
            assert_eq!(
                bulk(result.steps.first()),
                json!([{ "replaceOne": { "filter": { "_id": 2 }, "replacement": { "_id": 2, "a": 1 }, "upsert": true } }])
            );
            let keeps = to_json(&result.keeps);
            assert_eq!(keeps["docs"][0]["id"], json!(2));
            assert_eq!(keeps["docs"][0]["before"], json!({ "_id": 2, "a": 2 }));
        }

        #[test]
        fn inserts_a_deleted_document_again_keeping_its_id_only() {
            let result = revert(
                &orders(),
                &OperationRecords::Documents { docs: vec![doc(json!(3), Some(json!({ "_id": 3, "a": 1 })), None)] },
                &Current::Documents { docs: vec![] },
            );
            assert_eq!(
                bulk(result.steps.first()),
                json!([{ "replaceOne": { "filter": { "_id": 3 }, "replacement": { "_id": 3, "a": 1 }, "upsert": true } }])
            );
            let keeps = to_json(&result.keeps);
            assert_eq!(keeps["docs"][0]["id"], json!(3));
            assert_eq!(keeps["docs"][0]["before"], Json::Null);
            assert_eq!(keeps["docs"][0]["beforeFingerprint"], Json::Null);
        }

        #[test]
        fn deletes_a_created_key_keeping_its_dump() {
            let found = KeyFingerprint { sha1: fingerprint("x"), expires_at: None };
            let now = KeyNow { key: SESSION.into(), image: image("x", -1.0), fingerprint: found.clone() };
            let result = revert(
                &db0(),
                &OperationRecords::Keys {
                    keys: vec![KeyRecord { key: SESSION.into(), before: None, after: Some(found) }],
                },
                &Current::Keys { keys: vec![now] },
            );
            assert_eq!(words(result.steps.first()), ["DEL", "session:9"]);
            let keeps = to_json(&result.keeps);
            assert_eq!(keeps["keys"][0]["key"], json!(SESSION));
            assert_eq!(keeps["keys"][0]["before"], to_json(&image("x", -1.0)));
        }

        #[test]
        fn restores_a_changed_persistent_key_with_a_ttl_of_0_and_a_deleted_one_with_its_pttl() {
            let found = KeyFingerprint { sha1: fingerprint("o"), expires_at: None };
            let now = KeyNow { key: ORDER.into(), image: image("other", -1.0), fingerprint: found.clone() };
            let changed = revert(
                &db0(),
                &OperationRecords::Keys {
                    keys: vec![KeyRecord { key: ORDER.into(), before: Some(image("a", -1.0)), after: Some(found) }],
                },
                &Current::Keys { keys: vec![now] },
            );
            assert_eq!(words(changed.steps.first()), ["RESTORE", "orders:42", "0", "a", "REPLACE"]);
            let deleted = revert(
                &db0(),
                &OperationRecords::Keys {
                    keys: vec![KeyRecord { key: ORDER.into(), before: Some(image("h", 90_000.0)), after: None }],
                },
                &Current::Keys { keys: vec![] },
            );
            assert_eq!(words(deleted.steps.first())[..3], ["RESTORE", "orders:42", "90000"]);
            assert_eq!(
                deleted.steps[0].text,
                format!("RESTORE orders:42 90000 <dump, {} B> REPLACE", js_number_text(base64_bytes(&dump_of("h"))))
            );
            assert_json(
                &deleted.keeps,
                &json!({ "kind": "keys", "keys": [{ "key": ORDER, "before": null, "beforeFingerprint": null }] }),
            );
        }

        #[test]
        fn leaves_undoing_the_undo_the_documents_as_the_operation_had_left_them() {
            let operation = OperationRecords::Documents {
                docs: vec![doc(json!(2), Some(json!({ "_id": 2, "a": 1 })), Some("a2"))],
            };
            let now = Current::Documents { docs: vec![now_doc(json!(2), json!({ "_id": 2, "a": 2 }), "a2")] };
            let undo = revert(&orders(), &operation, &now);
            // The undo's own record, once kept, replaces the document with { _id: 2, a: 2 }: what the operation left.
            let BeforeRead::Documents { docs } = undo.keeps else { panic!("The undo keeps documents.") };
            let kept = kept_records(&Candidates::Documents {
                docs: docs
                    .into_iter()
                    .map(|each| DocumentCandidate {
                        id: each.id,
                        before: each.before,
                        after: Some(fingerprint("a1")),
                        before_fingerprint: each.before_fingerprint,
                    })
                    .collect(),
            });
            let redo = revert(
                &orders(),
                &kept.records,
                &Current::Documents { docs: vec![now_doc(json!(2), json!({ "_id": 2, "a": 1 }), "a1")] },
            );
            assert_eq!(
                bulk(redo.steps.first()),
                json!([{ "replaceOne": { "filter": { "_id": 2 }, "replacement": { "_id": 2, "a": 2 }, "upsert": true } }])
            );
        }

        #[test]
        fn titles_the_undo_of_x_undo_x_of_undo_x_redo_x_and_of_redo_x_undo_x_never_undo_undo_x() {
            assert_eq!(undo_title("X"), "Undo: X");
            assert_eq!(undo_title("Undo: X"), "Redo: X");
            assert_eq!(undo_title("Redo: X"), "Undo: X");
            assert_ne!(undo_title(&undo_title("X")), "Undo: Undo: X");
        }

        #[test]
        fn sends_the_documents_in_bulkwrite_batches_of_1_000_unordered() {
            let docs = (0..2500).map(|index| doc(json!(index), None, Some(&index.to_string()))).collect();
            let result = revert(&orders(), &OperationRecords::Documents { docs }, &Current::Documents { docs: vec![] });
            assert_eq!(result.steps.len(), 3);
            let EngineRequest::Mongodb(request) = &result.steps[0].request else { panic!("a MongoDB request") };
            assert_eq!(request.method, "bulkWrite");
            assert!(request.arguments[0].is_array());
            assert_eq!(request.arguments[1], json!({ "ordered": false }));
        }
    }
}
