//! Ported from `src/features/oplog/playground-writes.ts`
//! Feature: oplog.playground-writes — the writes of a playground script are published like the others, and those of a
//! transaction only once it commits.
//!
//! The playground (M28) runs the script's write in the main process. Before it, it reads what [`read_before`] says (in
//! the write's session when it has one), runs the write restricted by [`restricted_filter`], and gives what it learned
//! as a [`PlaygroundWrite`] to [`plan`], whose plan is the `PUBLISH` commands of `oplog.publish`. In a transaction,
//! [`pending_after`] keeps the writes until the commit.

use super::publish::{WriteEffect, plan as publish};
use super::updated_fields::document_fields;
use crate::javascript::number_of_json;
use crate::js_like::js_entries;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::json::{Json, JsonObject, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn fields_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

fn field<'a>(value: Option<&'a Json>, name: &str) -> Option<&'a Json> {
    fields_of(value).and_then(|fields| fields.get(name))
}

/// A value that is neither missing nor `null`.
fn present(id: Option<&Json>) -> Option<&Json> {
    id.filter(|id| !id.is_null())
}

/// The filter restricted to the document found: `_id: <found>`, inside `$and` when the filter already has `_id`.
#[must_use]
pub fn restricted_filter(filter: &Json, id: &Json) -> Json {
    let fields = fields_of(Some(filter));
    if fields.is_some_and(|fields| fields.contains_key("_id")) {
        return json!({ "$and": [filter, { "_id": id }] });
    }
    let mut restricted: JsonObject = fields
        .map(|fields| js_entries(fields).into_iter().map(|(key, value)| (key.clone(), value.clone())).collect())
        .unwrap_or_default();
    restricted.insert("_id".to_owned(), id.clone());
    Json::Object(restricted)
}

/// What a write reads before it runs: the document it changes (with its sort), the `_id`s of many, or the bulk's.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReadBefore {
    /// Nothing.
    None,
    /// The document it changes.
    One {
        /// Its filter.
        filter: Json,
        /// Its sort.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<Json>,
        /// Whether the whole document is read (a replacement), not only its `_id`.
        whole: bool,
    },
    /// The `_id`s of the documents it matches.
    Many {
        /// Its filter.
        filter: Json,
    },
    /// The documents a `bulkWrite` may touch.
    Bulk,
}

/// What to read before a write of the script; with a session in its options, the read runs in it.
#[must_use]
pub fn read_before(method: &str, args: &[Json]) -> ReadBefore {
    let filter = args.first().cloned().unwrap_or_else(|| json!({}));
    // The sort is in the options, the third argument, of `findOneAnd…` as of the others.
    let sort = field(args.get(2), "sort").cloned();
    match method {
        "updateOne" | "deleteOne" | "findOneAndUpdate" | "findOneAndDelete" => {
            ReadBefore::One { filter, sort, whole: false }
        }
        "replaceOne" | "findOneAndReplace" => ReadBefore::One { filter, sort, whole: true },
        "updateMany" | "deleteMany" => ReadBefore::Many { filter },
        "bulkWrite" => ReadBefore::Bulk,
        _ => ReadBefore::None,
    }
}

/// Which operations of a failed bulk write ran: all but the failed ones, and an ordered write stops at the first.
#[must_use]
pub fn ran_operations(total: usize, failed: &[f64], ordered: bool) -> Vec<usize> {
    #[allow(clippy::cast_precision_loss)]
    let all = total as f64;
    // `Math.min`: NaN when one of them is not a number.
    let stop = if ordered {
        failed.iter().fold(all, |least, each| if least.is_nan() || each.is_nan() { f64::NAN } else { least.min(*each) })
    } else {
        all
    };
    #[allow(clippy::cast_precision_loss)]
    (0..total).filter(|index| (*index as f64) < stop && !failed.contains(&(*index as f64))).collect()
}

/// What the playground learned of one write: what it found before, what the server answered, what failed.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaygroundWrite {
    /// The method of the collection.
    #[serde(default)]
    pub method: String,
    /// Its arguments.
    #[serde(default)]
    pub arguments: Vec<Json>,
    /// The document found before a write of one document (`{ _id }` only, but whole for a replacement); none found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<Json>,
    /// The `_id`s matched before `updateMany` and `deleteMany`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<Vec<Json>>,
    /// The server's reply; for `findOneAnd…`, the document it returned (`None` when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    /// The indexes of the operations of `insertMany` that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<f64>>,
    /// For `bulkWrite`: the documents it may touch, read before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Vec<Json>>,
    /// For `bulkWrite`: the same documents, read after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<Json>>,
}

fn id_of(document: Option<&Json>) -> Option<&Json> {
    present(field(document, "_id"))
}

/// A count of the reply: a number, or the text of `$numberInt` or `$numberLong` as `Number` reads it; 0 otherwise.
fn count(result: Option<&Json>, name: &str) -> f64 {
    let value = field(result, name);
    let number = match value {
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        _ => number_of_json(present(field(value, "$numberInt")).or_else(|| field(value, "$numberLong"))),
    };
    if number.is_finite() { number } else { 0.0 }
}

fn inserted(id: &Json) -> WriteEffect {
    WriteEffect::Inserted { ids: vec![id.clone()] }
}

fn insert_effect(write: &PlaygroundWrite) -> WriteEffect {
    if write.method == "insertOne" {
        let id = present(field(write.result.as_ref(), "insertedId")).or_else(|| id_of(write.arguments.first()));
        return id.map_or(WriteEffect::None, inserted);
    }
    let documents = match write.arguments.first() {
        Some(Json::Array(documents)) => documents.as_slice(),
        _ => &[],
    };
    let ordered = field(write.arguments.get(1), "ordered") != Some(&Json::Bool(false));
    let ran = ran_operations(documents.len(), write.failed.as_deref().unwrap_or_default(), ordered);
    WriteEffect::Inserted {
        ids: documents
            .iter()
            .enumerate()
            .filter(|(index, _)| ran.contains(index))
            .filter_map(|(_, each)| id_of(Some(each)).cloned())
            .collect(),
    }
}

fn one_effect(write: &PlaygroundWrite) -> WriteEffect {
    let found = id_of(write.found.as_ref());
    if let Some(upserted) = present(field(write.result.as_ref(), "upsertedId")) {
        return inserted(upserted);
    }
    let Some(found) = found else {
        return WriteEffect::None;
    };
    let result = write.result.as_ref();
    match write.method.as_str() {
        "updateOne" if count(result, "modifiedCount") > 0.0 => WriteEffect::Updated {
            ids: vec![found.clone()],
            update: write.arguments.get(1).cloned().unwrap_or(Json::Null),
        },
        "replaceOne" if count(result, "modifiedCount") > 0.0 => WriteEffect::Replaced {
            ids: vec![found.clone()],
            fields: document_fields(&[write.found.as_ref(), write.arguments.get(1)]),
        },
        "updateOne" | "replaceOne" => WriteEffect::None,
        _ if count(result, "deletedCount") > 0.0 => WriteEffect::Removed { ids: vec![found.clone()], deleted: 1.0 },
        _ => WriteEffect::None,
    }
}

fn find_and_modify_effect(write: &PlaygroundWrite) -> WriteEffect {
    let found = id_of(write.found.as_ref());
    let returned = write.result.as_ref().filter(|returned| !returned.is_null());
    let Some(found) = found else {
        // Nothing matched: an upsert inserted the document it returned, or the one now matching.
        let options = if write.method == "findOneAndDelete" { write.arguments.get(1) } else { write.arguments.get(2) };
        let after = write.after.as_ref().and_then(|after| after.first());
        let upserted = id_of(returned).or_else(|| id_of(after));
        return match upserted {
            Some(id) if field(options, "upsert") == Some(&Json::Bool(true)) => inserted(id),
            _ => WriteEffect::None,
        };
    };
    if returned.is_none() {
        return WriteEffect::None;
    }
    match write.method.as_str() {
        "findOneAndUpdate" => WriteEffect::Updated {
            ids: vec![found.clone()],
            update: write.arguments.get(1).cloned().unwrap_or(Json::Null),
        },
        "findOneAndReplace" => WriteEffect::Replaced {
            ids: vec![found.clone()],
            fields: document_fields(&[write.found.as_ref(), write.arguments.get(1)]),
        },
        _ => WriteEffect::Removed { ids: vec![found.clone()], deleted: 1.0 },
    }
}

fn many_effect(write: &PlaygroundWrite) -> WriteEffect {
    let result = write.result.as_ref();
    if let Some(upserted) = present(field(result, "upsertedId")) {
        return inserted(upserted);
    }
    let matched = write.matched.clone().unwrap_or_default();
    if write.method == "deleteMany" {
        return WriteEffect::Removed { ids: matched, deleted: count(result, "deletedCount") };
    }
    if count(result, "modifiedCount") > 0.0 {
        WriteEffect::Updated { ids: matched, update: write.arguments.get(1).cloned().unwrap_or(Json::Null) }
    } else {
        WriteEffect::None
    }
}

/// What a write of the script did, as `oplog.publish` publishes it.
#[must_use]
pub fn playground_effect(write: &PlaygroundWrite) -> WriteEffect {
    match write.method.as_str() {
        "insertOne" | "insertMany" => insert_effect(write),
        "updateOne" | "replaceOne" | "deleteOne" => one_effect(write),
        "findOneAndUpdate" | "findOneAndReplace" | "findOneAndDelete" => find_and_modify_effect(write),
        "updateMany" | "deleteMany" => many_effect(write),
        "bulkWrite" => WriteEffect::Changes {
            before: write.before.clone().unwrap_or_default(),
            after: write.after.clone().unwrap_or_default(),
        },
        _ => WriteEffect::None,
    }
}

/// What happens to a transaction's session: a write in it, a new attempt, a commit, an abort, its end.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SessionSignal {
    /// A write in the transaction.
    Write {
        /// The write, as [`plan`] is given it.
        write: Json,
    },
    /// A new attempt of `withTransaction`.
    Attempt,
    /// The commit.
    Commit,
    /// An abort.
    Abort,
    /// The end of the session.
    End,
}

/// The writes kept after a signal, and those to publish now.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct PendingWrites {
    /// The writes kept until the commit.
    pub pending: Vec<Json>,
    /// The writes to publish now.
    pub publish: Vec<Json>,
}

/// The writes of a transaction kept until it commits: a commit publishes them in their order; an abort, a failed
/// commit, a session ended with its transaction open, or a new attempt of `withTransaction` drops them.
#[must_use]
pub fn pending_after(pending: &[Json], signal: &SessionSignal) -> PendingWrites {
    match signal {
        SessionSignal::Write { write } => {
            PendingWrites { pending: pending.iter().cloned().chain([write.clone()]).collect(), publish: vec![] }
        }
        SessionSignal::Commit => PendingWrites { pending: vec![], publish: pending.to_vec() },
        SessionSignal::Attempt | SessionSignal::Abort | SessionSignal::End => PendingWrites::default(),
    }
}

/// Feature: oplog.playground-writes. `answers.args` holds the connection, the written database and collection, and the
/// [`PlaygroundWrite`]; the plan is that of `oplog.publish` for its effect.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = answers.get("args");
    // A write that is not one, as a missing write, is published as nothing.
    let write = field(args, "write").and_then(|write| serde_json::from_value::<PlaygroundWrite>(write.clone()).ok());
    let effect = write.as_ref().map_or(WriteEffect::None, playground_effect);
    let given = |name: &str| field(args, name).cloned().unwrap_or(Json::Null);
    let mut published = answers.clone();
    published.insert(
        "args".to_owned(),
        json!({
            "connection": given("connection"),
            "database": given("database"),
            "collection": given("collection"),
            "effect": to_json(&effect),
        }),
    );
    publish(context, &published)
}

/// The feature, as the runner starts it.
pub const PLAYGROUND_WRITES: OperationFeature = OperationFeature { id: "oplog.playground-writes", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod oplog_playground_writes {
        use super::super::*;
        use crate::oplog::testing::{app_state_with, cache_connection, connection, context_of, steps_of, with_args};

        /// A write as the playground gives it, from its JSON.
        fn write(value: Json) -> PlaygroundWrite {
            serde_json::from_value(value).unwrap()
        }

        /// The effect of a write, as JSON.
        fn effect(value: Json) -> Json {
            to_json(&playground_effect(&write(value)))
        }

        fn signal(value: Json) -> SessionSignal {
            serde_json::from_value(value).unwrap()
        }

        fn after(pending: &[Json], value: Json) -> PendingWrites {
            pending_after(pending, &signal(value))
        }

        #[test]
        fn publishes_the_inserts_of_insert_one_and_insert_many_with_the_id_the_driver_gave() {
            assert_eq!(
                effect(json!({ "method": "insertOne", "arguments": [{ "_id": 10 }], "result": { "insertedId": 10 } })),
                json!({ "kind": "inserted", "ids": [10] })
            );
            assert_eq!(
                effect(json!({ "method": "insertMany", "arguments": [[{ "_id": 11 }, { "_id": 12 }]] })),
                json!({ "kind": "inserted", "ids": [11, 12] })
            );
            let given = json!({ "$oid": "0123456789abcdef01234567" });
            assert_eq!(
                effect(json!({ "method": "insertOne", "arguments": [{ "x": 1 }], "result": { "insertedId": given } })),
                json!({ "kind": "inserted", "ids": [given] })
            );
        }

        #[test]
        fn publishes_only_the_inserts_before_the_failure_of_an_ordered_insert_many() {
            let documents = json!([{ "_id": 20 }, { "_id": 1 }, { "_id": 21 }]);
            assert_eq!(
                effect(json!({ "method": "insertMany", "arguments": [documents], "failed": [1] })),
                json!({ "kind": "inserted", "ids": [20] })
            );
            assert_eq!(
                effect(
                    json!({ "method": "insertMany", "arguments": [documents, { "ordered": false }], "failed": [1] })
                ),
                json!({ "kind": "inserted", "ids": [20, 21] })
            );
        }

        #[test]
        fn reads_the_document_update_one_changes_in_its_sort_restricts_the_write_to_it_and_publishes_its_fields() {
            let update = json!({ "$set": { "name": "B", "tags.0": "y" }, "$inc": { "n": 1 } });
            let args = vec![json!({ "n": { "$gte": 2 } }), update.clone(), json!({ "sort": { "n": -1 } })];
            assert_eq!(
                to_json(&read_before("updateOne", &args)),
                json!({ "kind": "one", "filter": { "n": { "$gte": 2 } }, "sort": { "n": -1 }, "whole": false })
            );
            assert_eq!(
                restricted_filter(&json!({ "n": { "$gte": 2 } }), &json!(7)),
                json!({ "n": { "$gte": 2 }, "_id": 7 })
            );
            assert_eq!(
                restricted_filter(&json!({ "_id": { "$gt": 1 } }), &json!(7)),
                json!({ "$and": [{ "_id": { "$gt": 1 } }, { "_id": 7 }] })
            );
            assert_eq!(
                effect(json!({
                    "method": "updateOne",
                    "arguments": args,
                    "found": { "_id": 7 },
                    "result": { "matchedCount": 1, "modifiedCount": 1 },
                })),
                json!({ "kind": "updated", "ids": [7], "update": update })
            );
        }

        #[test]
        fn publishes_nothing_for_an_update_that_modifies_nothing_and_an_insert_for_an_upsert() {
            let args = json!([{ "a": 1 }, { "$set": { "a": 1 } }]);
            assert_eq!(
                effect(json!({
                    "method": "updateOne",
                    "arguments": args,
                    "found": { "_id": 1 },
                    "result": { "modifiedCount": 0 },
                })),
                json!({ "kind": "none" })
            );
            assert_eq!(
                effect(
                    json!({ "method": "updateOne", "arguments": args, "result": { "upsertedId": 9, "modifiedCount": 0 } })
                ),
                json!({ "kind": "inserted", "ids": [9] })
            );
        }

        #[test]
        fn publishes_one_event_for_each_document_update_many_and_delete_many_matched() {
            assert_eq!(
                to_json(&read_before("deleteMany", &[json!({ "a": 1 })])),
                json!({ "kind": "many", "filter": { "a": 1 } })
            );
            assert_eq!(
                effect(json!({
                    "method": "deleteMany",
                    "arguments": [{ "a": 1 }],
                    "matched": [1, 2],
                    "result": { "deletedCount": 2 },
                })),
                json!({ "kind": "removed", "ids": [1, 2], "deleted": 2 })
            );
            assert_eq!(
                effect(json!({
                    "method": "updateMany",
                    "arguments": [{}, { "$set": { "b": 1 } }],
                    "matched": [1, 2],
                    "result": { "modifiedCount": 2 },
                })),
                json!({ "kind": "updated", "ids": [1, 2], "update": { "$set": { "b": 1 } } })
            );
        }

        #[test]
        fn publishes_the_fields_of_the_document_before_and_after_a_replace_one() {
            let read = to_json(&read_before("replaceOne", &[json!({ "_id": 1 }), json!({ "b": 2 })]));
            assert_eq!((&read["kind"], &read["whole"]), (&json!("one"), &json!(true)));
            assert_eq!(
                effect(json!({
                    "method": "replaceOne",
                    "arguments": [{ "_id": 1 }, { "b": 2 }],
                    "found": { "_id": 1, "a": 1 },
                    "result": { "modifiedCount": 1 },
                })),
                json!({ "kind": "replaced", "ids": [1], "fields": ["a", "b"] })
            );
        }

        #[test]
        fn publishes_an_update_a_removal_and_an_insert_for_find_one_and_update_find_one_and_delete_and_an_upserting_find_one_and_replace()
         {
            assert_eq!(
                effect(json!({
                    "method": "findOneAndUpdate",
                    "arguments": [{}, { "$set": { "a": 1 } }],
                    "found": { "_id": 1 },
                    "result": { "_id": 1 },
                })),
                json!({ "kind": "updated", "ids": [1], "update": { "$set": { "a": 1 } } })
            );
            assert_eq!(
                effect(
                    json!({ "method": "findOneAndDelete", "arguments": [{}], "found": { "_id": 2 }, "result": { "_id": 2 } })
                ),
                json!({ "kind": "removed", "ids": [2], "deleted": 1 })
            );
            assert_eq!(
                effect(json!({
                    "method": "findOneAndReplace",
                    "arguments": [{ "a": 9 }, { "a": 9 }, { "upsert": true }],
                    "result": null,
                    "after": [{ "_id": 3, "a": 9 }],
                })),
                json!({ "kind": "inserted", "ids": [3] })
            );
        }

        #[test]
        fn publishes_the_events_of_oplog_changes_for_a_bulk_write_also_when_some_operations_failed() {
            assert_eq!(
                effect(json!({
                    "method": "bulkWrite",
                    "arguments": [[]],
                    "before": [{ "_id": 1, "a": 1 }],
                    "after": [{ "_id": 1, "a": 2 }],
                })),
                json!({ "kind": "changes", "before": [{ "_id": 1, "a": 1 }], "after": [{ "_id": 1, "a": 2 }] })
            );
        }

        #[test]
        fn keeps_the_writes_of_a_transaction_until_it_commits_and_drops_them_otherwise() {
            let state = after(&[], json!({ "kind": "write", "write": "first" }));
            let state = after(&state.pending, json!({ "kind": "write", "write": "second" }));
            assert!(state.publish.is_empty());
            assert_eq!(
                to_json(&after(&state.pending, json!({ "kind": "commit" }))),
                json!({ "pending": [], "publish": ["first", "second"] })
            );
            for kind in ["abort", "end", "attempt"] {
                assert_eq!(
                    to_json(&after(&state.pending, json!({ "kind": kind }))),
                    json!({ "pending": [], "publish": [] })
                );
            }
        }

        #[test]
        fn publishes_only_the_attempt_of_with_transaction_that_committed() {
            let state = after(&[], json!({ "kind": "write", "write": "tried" }));
            let state = after(&state.pending, json!({ "kind": "attempt" }));
            let state = after(&state.pending, json!({ "kind": "write", "write": "committed" }));
            assert_eq!(after(&state.pending, json!({ "kind": "commit" })).publish, vec![json!("committed")]);
        }

        #[test]
        fn publishes_nothing_without_a_linked_connection() {
            let write = json!({ "method": "insertOne", "arguments": [{ "_id": 10 }], "result": { "insertedId": 10 } });
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders", "write": write });
            let alone = app_state_with(vec![connection("c-local", "Local", json!({})), cache_connection()]);
            let outcome = plan(&context_of("oplog.playground-writes", alone), &with_args(args.clone(), json!({})));
            assert!(steps_of(&outcome.unwrap()).is_empty());
            let linked = connection("c-local", "Local", json!({ "publishesTo": "c-cache" }));
            let both = app_state_with(vec![linked, cache_connection()]);
            let outcome = plan(&context_of("oplog.playground-writes", both), &with_args(args, json!({})));
            assert_eq!(steps_of(&outcome.unwrap()).len(), 2);
        }
    }
}
