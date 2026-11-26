//! Ported from `src/features/undo/plans/record-args.ts`
//! What the runner needs to record a plan in the undo history (`undo.record`, `runner.run`): the arguments it gives
//! `undo.record` from the plan, the target of the write, the operation the plan undoes, the `_id`s of inserts that
//! failed, and the operation that was added once the plan's record was saved. Pure, so that the runner only carries it
//! out.

use crate::undo::reads::keep::{BeforeRead, before_read_of};
use crate::undo::record::RecordArgs;
use crate::undo::types::{Keeps, OperationId, UndoEntry, fields_of, keeps_of, operation_id};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{AppStep, Danger, EngineStep, Plan, Step, Undo};
use datardo_shared::json::{Json, to_json};
use datardo_shared::target::Target;

/// The app step of `undo.revert` that marks the operation it undoes as undone.
pub const MARK_UNDONE_ACTION: &str = "undo.mark-undone";

/// The app step of `undo.record` that writes an operation's file.
pub const WRITE_OPERATION_ACTION: &str = "undo.write-operation";

/// The app step of `undo.record` that adds the operation to the index.
pub const ADD_OPERATION_ACTION: &str = "undo.add-operation";

fn app_steps<'a>(steps: &'a [Step], action: &'a str) -> impl Iterator<Item = &'a AppStep> + 'a {
    steps.iter().filter_map(move |step| match step {
        Step::App(step) if step.action == action => Some(step),
        _ => None,
    })
}

/// The operation a plan undoes: the `operation` of its step that marks it undone; none for any other plan.
#[must_use]
pub fn undone_operation(plan: &Plan) -> Option<OperationId> {
    let mark = app_steps(&plan.steps, MARK_UNDONE_ACTION).next()?;
    fields_of(&mark.args).get("operation").and_then(Json::as_str).map(operation_id)
}

/// How many documents or keys a plan announces from what it keeps; 0 for a filter, which is counted while read.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn announced(keeps: &Keeps) -> f64 {
    match keeps {
        Keeps::Ids { ids, .. } | Keeps::Inserted { ids, .. } => ids.len() as f64,
        Keeps::Keys { keys, .. } => keys.len() as f64,
        Keeps::Images { images } => match before_read_of(images) {
            Some(BeforeRead::Documents { docs }) => docs.len() as f64,
            Some(BeforeRead::Keys { keys }) => keys.len() as f64,
            _ => 0.0,
        },
        Keeps::Filter { .. } => 0.0,
    }
}

/// The arguments of `undo.record` for a plan whose `undo` names what to keep: its title, what it keeps, how many it
/// announces, the button of its confirmation (none for a plan not confirmed: **Continue**), the operation it undoes,
/// and the identifier the runner made. None for a plan that keeps nothing.
#[must_use]
pub fn record_args_for(plan: &Plan, id: OperationId) -> Option<RecordArgs> {
    let Undo::Keeps { keeps } = &plan.undo else {
        return None;
    };
    let keeps = keeps_of(keeps)?;
    let action = match &plan.danger {
        Danger::None => None,
        Danger::Confirm { button, .. } | Danger::Destructive { button, .. } => Some(button.clone()),
    };
    Some(RecordArgs {
        title: plan.title.clone(),
        count: announced(&keeps),
        keeps,
        action,
        undo_of: undone_operation(plan),
        id: Some(id),
    })
}

/// The arguments as JSON, as the runner starts `undo.record` with them (under `args`).
#[must_use]
pub fn record_args_json(args: &RecordArgs) -> Json {
    to_json(args)
}

/// The target of a plan's write, from its first step that writes: a collection, or a Redis database.
#[must_use]
pub fn write_target(plan: &Plan) -> Option<Target> {
    let step = plan.steps.iter().find_map(|step| match step {
        Step::Engine(step) if step.writes => Some(step),
        _ => None,
    })?;
    match &step.request {
        EngineRequest::Redis(request) => {
            Some(Target::RedisDatabase { connection: step.connection.clone(), database: request.database })
        }
        EngineRequest::Mongodb(request) => Some(Target::Collection {
            connection: step.connection.clone(),
            database: request.database.clone(),
            collection: request.collection.clone()?,
        }),
    }
}

/// How a step of the plan ended, as far as the `_id`s it inserted go.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InsertOutcome {
    /// It ran.
    Done,
    /// It did not run.
    NotRun,
    /// It failed, with the indexes of its operations the server refused (`insertMany`, `bulkWrite`).
    Failed {
        /// The indexes refused.
        failed_operations: Vec<usize>,
    },
}

fn mongo_request(step: &EngineStep) -> Option<&MongoRequest> {
    match &step.request {
        EngineRequest::Mongodb(request) => Some(request),
        EngineRequest::Redis(_) => None,
    }
}

fn inserted_documents(step: &EngineStep) -> Vec<Json> {
    let Some(request) = mongo_request(step) else {
        return vec![];
    };
    let first = request.arguments.first();
    match request.method.as_str() {
        "insertOne" => first.cloned().into_iter().collect(),
        "insertMany" => first.and_then(Json::as_array).cloned().unwrap_or_default(),
        _ => vec![],
    }
}

fn is_ordered(step: &EngineStep) -> bool {
    let options = mongo_request(step).and_then(|request| request.arguments.get(1));
    options.is_none_or(|options| fields_of(options).get("ordered") != Some(&Json::Bool(false)))
}

/// The `_id` of each document that has one.
fn ids_of(documents: &[Json]) -> Vec<Json> {
    documents.iter().filter_map(|document| fields_of(document).get("_id").cloned()).collect()
}

/// The `_id`s of the documents an insert step did not insert: all of them when it did not run or failed as a whole;
/// for an `insertMany`, those the server refused, and in order every one from the first refused.
#[must_use]
pub fn failed_insert_ids(step: &Step, outcome: &InsertOutcome) -> Vec<Json> {
    let Step::Engine(step) = step else {
        return vec![];
    };
    let documents = inserted_documents(step);
    match outcome {
        InsertOutcome::Done => vec![],
        InsertOutcome::NotRun => ids_of(&documents),
        InsertOutcome::Failed { failed_operations } => {
            let Some(first) = failed_operations.iter().min() else {
                return ids_of(&documents);
            };
            if is_ordered(step) {
                ids_of(documents.get(*first..).unwrap_or_default())
            } else {
                let refused: Vec<Json> = documents
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| failed_operations.contains(index))
                    .map(|(_, document)| document)
                    .collect();
                ids_of(&refused)
            }
        }
    }
}

/// The `_id`s an insert step gave to the documents that had none, from its reply: `insertedId` of an `insertOne`,
/// `insertedIds` of an `insertMany` (by the position of each document). The documents that carried an `_id` are kept
/// by it already.
#[must_use]
pub fn generated_insert_ids(step: &Step, reply: &Json) -> Vec<Json> {
    let Step::Engine(step) = step else {
        return vec![];
    };
    let documents = inserted_documents(step);
    let fields = fields_of(reply);
    let is_insert_one = mongo_request(step).is_some_and(|request| request.method == "insertOne");
    let given = |index: usize| -> Option<Json> {
        if is_insert_one {
            if index == 0 { Some(fields.get("insertedId").cloned().unwrap_or(Json::Null)) } else { None }
        } else {
            fields_of(fields.get("insertedIds").unwrap_or(&Json::Null)).get(&index.to_string()).cloned()
        }
    };
    documents
        .iter()
        .enumerate()
        .filter_map(|(index, document)| {
            let id = given(index)?;
            (fields_of(document).get("_id").is_none() && !id.is_null()).then_some(id)
        })
        .collect()
}

/// The operation `undo.record` adds to the index, from the steps of its saving plan, with the size of its file.
#[must_use]
pub fn recorded_entry(plan: &Plan, size: u64) -> Option<UndoEntry> {
    let add = app_steps(&plan.steps, ADD_OPERATION_ACTION).next()?;
    let mut entry = fields_of(&add.args).get("entry")?.clone();
    if let Json::Object(fields) = &mut entry {
        fields.insert("size".to_owned(), Json::from(size));
    }
    serde_json::from_value(entry).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use datardo_shared::feature::NO_DANGER;
    use serde_json::json;

    fn insert_step(method: &str, arguments: Vec<Json>) -> Step {
        Step::Engine(EngineStep {
            text: "insert".into(),
            on_failure: None,
            group: None,
            connection: "c-local".into(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: "shop".into(),
                collection: Some("orders".into()),
                method: method.into(),
                arguments,
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
            writes: true,
        })
    }

    fn plan_with(steps: Vec<Step>, undo: Undo) -> Plan {
        Plan { title: "Insert".into(), steps, danger: NO_DANGER, touches: None, undo, publishes: false, after: vec![] }
    }

    #[test]
    fn gives_undo_record_the_arguments_of_a_plan_that_keeps_something_and_none_for_one_that_keeps_nothing() {
        let keeps = json!({ "kind": "inserted", "database": "shop", "collection": "orders", "ids": [1, 2] });
        let plan = plan_with(vec![insert_step("insertOne", vec![json!({ "_id": 1 })])], Undo::Keeps { keeps });
        let args = record_args_for(&plan, operation_id("op-7")).unwrap();
        assert_eq!(
            record_args_json(&args),
            json!({
                "title": "Insert",
                "keeps": { "kind": "inserted", "database": "shop", "collection": "orders", "ids": [1, 2] },
                "count": 2,
                "id": "op-7",
            })
        );
        assert_eq!(
            write_target(&plan),
            Some(Target::Collection {
                connection: "c-local".into(),
                database: "shop".into(),
                collection: "orders".into()
            })
        );
        let none = plan_with(vec![], Undo::Cannot { cannot: "No.".into() });
        assert_eq!(record_args_for(&none, operation_id("op-8")), None);
    }

    /// `test/unit/document/before-replies.test.ts`.
    mod undo_record {
        use super::*;
        use crate::document::insert::plan;
        use crate::document::testing::{context, plan_of, recorded, started};

        fn first_step(documents: &str) -> Step {
            let inserted =
                plan_of(plan(&context("document.insert"), &started(json!({}), json!({ "documents": documents }))));
            serde_json::from_value(inserted["steps"][0].clone()).unwrap()
        }

        #[test]
        fn takes_the_id_the_server_gave_to_an_inserted_document_that_had_none_from_the_reply_of_insert_one() {
            assert_eq!(
                generated_insert_ids(&first_step("{ name: \"Ada\" }"), &recorded("insertOne")),
                vec![json!({ "$oid": "6afe48bc6ece4e0d19cc4293" })]
            );
            assert!(generated_insert_ids(&first_step("{ _id: 1 }"), &recorded("insertOne")).is_empty());
        }
    }

    #[test]
    fn takes_out_the_ids_of_inserts_that_failed_and_keeps_those_the_server_gave() {
        let documents = json!([{ "_id": 1 }, { "_id": 2 }, { "_id": 3 }]);
        let ordered = insert_step("insertMany", vec![documents.clone()]);
        let failed = InsertOutcome::Failed { failed_operations: vec![1] };
        assert_eq!(failed_insert_ids(&ordered, &failed), vec![json!(2), json!(3)]);
        let unordered = insert_step("insertMany", vec![documents, json!({ "ordered": false })]);
        assert_eq!(failed_insert_ids(&unordered, &failed), vec![json!(2)]);
        assert_eq!(failed_insert_ids(&unordered, &InsertOutcome::NotRun).len(), 3);
        assert!(failed_insert_ids(&unordered, &InsertOutcome::Done).is_empty());
        let given = json!({ "$oid": "6afe48bc6ece4e0d19cc4293" });
        let one = insert_step("insertOne", vec![json!({ "name": "a" })]);
        assert_eq!(generated_insert_ids(&one, &json!({ "insertedId": given })), vec![given.clone()]);
        let many = insert_step("insertMany", vec![json!([{ "_id": 1 }, { "name": "b" }])]);
        assert_eq!(generated_insert_ids(&many, &json!({ "insertedIds": { "0": 1, "1": given } })), vec![given]);
    }

    #[test]
    fn reads_the_operation_added_with_the_size_of_its_file_and_the_operation_an_undo_undoes() {
        let entry = json!({
            "id": "op-7", "time": 1000, "connection": "c-local", "connectionName": "Local", "title": "Insert",
            "inserted": 1, "updated": 0, "deleted": 0, "size": 0, "engine": "mongodb", "database": "shop",
            "collection": "orders",
        });
        let plan = plan_with(
            vec![
                crate::undo::types::app_step(MARK_UNDONE_ACTION, json!({ "operation": "op-1" }), "mark".into()),
                crate::undo::types::app_step(ADD_OPERATION_ACTION, json!({ "entry": entry }), "add".into()),
            ],
            Undo::Cannot { cannot: "No.".into() },
        );
        assert_eq!(recorded_entry(&plan, 2048).map(|entry| entry.size), Some(2048));
        assert_eq!(undone_operation(&plan), Some(operation_id("op-1")));
    }
}
