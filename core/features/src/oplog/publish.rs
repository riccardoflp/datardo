//! Ported from `src/features/oplog/publish.ts`
//! Feature: oplog.publish — after a write to documents, sends one event per document changed to the channels
//! redis-oplog listens on, so that a Meteor app reads those documents again.
//!
//! The runner calls [`plan`] after the steps of every plan whose `publishes` is true, with `answers.args` as
//! [`PublishArgs`]: the MongoDB connection, the collection and what the write did ([`effect_of`] turns a step and its
//! reply into it). The plan is the `PUBLISH` commands to the linked connection, which the runner sends in the
//! background, in pipelines of [`PUBLISH_PIPELINE`], in the order of the writes of each MongoDB connection.

use super::changes::change_events;
use super::message::oplog_message;
use super::reads::documents::DOCUMENTS_READ;
use super::scope::in_scope;
use super::text;
use super::types::{OplogEvent, OplogSettings, Publishing, number_of, publishing_of, same_value_key};
use super::updated_fields::{document_fields, updated_fields};
use crate::js_like::js_entries;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, redis_command};
use datardo_shared::feature::{
    Answers, Context, Decided, EngineStep, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, need_read, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// The `PUBLISH` commands are sent in pipelines of at most 1,000.
pub const PUBLISH_PIPELINE: usize = 1000;

/// What a write did to the documents of one collection, as far as redis-oplog needs to know.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WriteEffect {
    /// Nothing to publish.
    None,
    /// The documents inserted, by their `_id`s.
    Inserted {
        /// The `_id`s.
        ids: Vec<Json>,
    },
    /// The documents matched before the write, and the update; at least one was modified.
    Updated {
        /// The `_id`s matched.
        ids: Vec<Json>,
        /// The update, as it was sent.
        update: Json,
    },
    /// The documents replaced, with the fields of the document before and after, added or removed.
    Replaced {
        /// The `_id`s.
        ids: Vec<Json>,
        /// The fields.
        fields: Vec<String>,
    },
    /// The documents matched before the write, and how many were deleted.
    Removed {
        /// The `_id`s matched.
        ids: Vec<Json>,
        /// How many were deleted.
        #[serde(serialize_with = "serialize_js_number")]
        deleted: f64,
    },
    /// The documents it may have touched, read by `_id` before and after.
    Changes {
        /// Before the write.
        before: Vec<Json>,
        /// After it.
        after: Vec<Json>,
    },
}

/// What the runner gives as `answers.args`; its JSON is the arguments of `oplog.publish` ([`PublishArgs::to_args`]).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PublishArgs {
    /// The MongoDB connection written through.
    pub connection: ConnectionId,
    /// The database written.
    pub database: String,
    /// The collection written.
    pub collection: String,
    /// What the write did.
    pub effect: WriteEffect,
}

impl PublishArgs {
    /// The arguments as JSON, as `answers.args` holds them.
    #[must_use]
    pub fn to_args(&self) -> Json {
        to_json(self)
    }
}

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

/// What a step did, from its request and the server's reply: an insert's `_id`s, an update or a delete of the documents
/// `matched` before it. A method whose effect isn't known this way (`bulkWrite`) is read before and after instead.
#[must_use]
pub fn effect_of(request: &MongoRequest, reply: &Json, matched: &[Json]) -> WriteEffect {
    let reply = Some(reply);
    let first = request.arguments.first();
    let second = request.arguments.get(1);
    match request.method.as_str() {
        "insertOne" => {
            // `??`: an `insertedId` that is null gives the `_id` of the document.
            let id = present(field(reply, "insertedId")).or_else(|| field(first, "_id"));
            present(id).map_or(WriteEffect::None, |id| WriteEffect::Inserted { ids: vec![id.clone()] })
        }
        "insertMany" => WriteEffect::Inserted {
            ids: fields_of(field(reply, "insertedIds"))
                .map(|ids| js_entries(ids).into_iter().filter_map(|(_, id)| present(Some(id)).cloned()).collect())
                .unwrap_or_default(),
        },
        "updateOne" | "updateMany" | "replaceOne" => {
            if let Some(id) = present(field(reply, "upsertedId")) {
                return WriteEffect::Inserted { ids: vec![id.clone()] };
            }
            if number_of(field(reply, "modifiedCount")).unwrap_or(0.0) > 0.0 {
                WriteEffect::Updated { ids: matched.to_vec(), update: second.cloned().unwrap_or(Json::Null) }
            } else {
                WriteEffect::None
            }
        }
        "deleteOne" | "deleteMany" => WriteEffect::Removed {
            ids: matched.to_vec(),
            deleted: number_of(field(reply, "deletedCount")).unwrap_or(0.0),
        },
        _ => WriteEffect::None,
    }
}

/// Before an update or a delete by filter, the read of the `_id`s it matches: `db.orders.find(<filter>, { _id: 1 })`
/// (at most one for a method of one document). None for a method that needs none.
#[must_use]
pub fn matched_ids_request(connection: &ConnectionId, request: &MongoRequest) -> Option<ConnectionRequest> {
    let one = ["updateOne", "replaceOne", "deleteOne"].contains(&request.method.as_str());
    let many = ["updateMany", "deleteMany"].contains(&request.method.as_str());
    if !one && !many {
        return None;
    }
    let filter = present(request.arguments.first()).cloned().unwrap_or_else(|| json!({}));
    Some(ConnectionRequest {
        connection: connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: request.database.clone(),
            collection: request.collection.clone(),
            method: "find".to_owned(),
            arguments: vec![filter, json!({ "projection": { "_id": 1 } })],
            limit: one.then_some(1),
            time_limit_ms: None,
            session: None,
        }),
    })
}

/// The `_id`s a `bulkWrite` names: the documents it inserts and the filters on `_id` of its other operations.
#[must_use]
pub fn bulk_write_ids(request: &MongoRequest) -> Vec<Json> {
    let Some(Json::Array(operations)) = request.arguments.first() else {
        return Vec::new();
    };
    operations
        .iter()
        .filter_map(|operation| {
            let (kind, body) = operation.as_object().and_then(|fields| js_entries(fields).into_iter().next())?;
            let id = if kind == "insertOne" {
                field(field(Some(body), "document"), "_id")
            } else {
                field(field(Some(body), "filter"), "_id")
            };
            present(id).cloned()
        })
        .collect()
}

/// What must be read before the events of a write are known.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MissingKind {
    /// The documents after an update whose fields aren't known.
    Documents,
    /// The `_id`s left after a delete that deleted fewer documents than it matched.
    Remaining,
}

impl MissingKind {
    /// The key the read comes back under: `documents` or `remaining`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Documents => "documents",
            Self::Remaining => "remaining",
        }
    }
}

/// What the events still need to be known: the documents after an update, or the `_id`s left after a delete.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Missing {
    /// What is to be read.
    pub kind: MissingKind,
    /// The `_id`s to read.
    pub ids: Vec<Json>,
}

/// The events of a write, or what must be read before they are known.
pub type Events = Result<Vec<OplogEvent>, Missing>;

/// The events of a write, or what must be read before they are known.
///
/// # Errors
/// What must be read first.
pub fn events_of(effect: &WriteEffect, answers: &Answers) -> Events {
    match effect {
        WriteEffect::None => Ok(Vec::new()),
        WriteEffect::Inserted { ids } => {
            Ok(ids.iter().filter(|id| !id.is_null()).map(|id| OplogEvent::Inserted { id: id.clone() }).collect())
        }
        WriteEffect::Updated { ids, update } => update_events(ids, update, answers.get("documents")),
        WriteEffect::Replaced { ids, fields } => {
            Ok(ids.iter().map(|id| OplogEvent::Updated { id: id.clone(), fields: fields.clone() }).collect())
        }
        WriteEffect::Removed { ids, deleted } => remove_events(ids, *deleted, answers.get("remaining")),
        WriteEffect::Changes { before, after } => Ok(change_events(before, after)),
    }
}

fn update_events(ids: &[Json], update: &Json, documents: Option<&Json>) -> Events {
    if let Some(fields) = updated_fields(Some(update)) {
        return Ok(ids.iter().map(|id| OplogEvent::Updated { id: id.clone(), fields: fields.clone() }).collect());
    }
    let Some(Json::Array(documents)) = documents else {
        return Err(Missing { kind: MissingKind::Documents, ids: ids.to_vec() });
    };
    Ok(documents
        .iter()
        .map(|document| OplogEvent::Updated {
            id: present(field(Some(document), "_id")).cloned().unwrap_or(Json::Null),
            fields: document_fields(&[Some(document)]),
        })
        .collect())
}

fn remove_events(ids: &[Json], deleted: f64, remaining: Option<&Json>) -> Events {
    if deleted <= 0.0 {
        return Ok(Vec::new());
    }
    #[allow(clippy::cast_precision_loss)]
    if deleted >= ids.len() as f64 {
        return Ok(ids.iter().map(|id| OplogEvent::Removed { id: id.clone() }).collect());
    }
    let Some(Json::Array(remaining)) = remaining else {
        return Err(Missing { kind: MissingKind::Remaining, ids: ids.to_vec() });
    };
    let left: HashSet<String> = remaining.iter().map(|document| same_value_key(field(Some(document), "_id"))).collect();
    Ok(ids
        .iter()
        .filter(|id| !left.contains(&same_value_key(Some(id))))
        .map(|id| OplogEvent::Removed { id: id.clone() })
        .collect())
}

/// `PUBLISH <channel> <message>` for each channel of each event, to the linked connection, in order.
#[must_use]
pub fn publish_steps(
    linked: &ConnectionId,
    settings: &OplogSettings,
    collection: &str,
    events: &[OplogEvent],
) -> Vec<EngineStep> {
    events
        .iter()
        .filter_map(|event| oplog_message(settings, collection, event))
        .flat_map(|message| {
            message
                .channels
                .iter()
                .map(|channel| {
                    let request = EngineRequest::Redis(redis_command(
                        0,
                        &["PUBLISH", channel.as_str(), message.message.as_str()],
                    ));
                    // PUBLISH changes no key: a linked connection that is read-only still receives the events.
                    EngineStep {
                        text: step_text(StepToWrite::Engine(&request), None),
                        on_failure: None,
                        group: None,
                        connection: linked.clone(),
                        request,
                        writes: false,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The arguments the runner gave; none when they are missing.
#[must_use]
pub fn publish_args_of(answers: &Answers) -> Option<PublishArgs> {
    let args = answers.get("args").and_then(Json::as_object)?;
    let text = |name: &str| args.get(name).and_then(Json::as_str).map(str::to_owned);
    let (connection, database, collection) = (text("connection")?, text("database")?, text("collection")?);
    let effect = args.get("effect").filter(|effect| field(Some(effect), "kind").is_some_and(Json::is_string))?;
    // An effect of a kind this module does not know publishes nothing.
    let effect = serde_json::from_value(effect.clone()).unwrap_or(WriteEffect::None);
    Some(PublishArgs { connection: ConnectionId::from(connection.as_str()), database, collection, effect })
}

fn publish_plan(args: Option<&PublishArgs>, steps: Vec<EngineStep>) -> Outcome {
    run(Plan {
        title: text::publish_title(
            args.map_or("", |args| args.database.as_str()),
            args.map_or("", |args| args.collection.as_str()),
        ),
        steps: steps.into_iter().map(Step::Engine).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// Feature: oplog.publish. Nothing when the connection has no linked connection or the collection is not among its
/// databases and collections; a linked connection that was removed is the runner's to report (`oplog.publish-error`).
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(args) = publish_args_of(answers) else {
        return Ok(publish_plan(None, vec![]));
    };
    let Publishing::Publishes { linked, settings } = publishing_of(&context.state, &args.connection) else {
        return Ok(publish_plan(Some(&args), vec![]));
    };
    if !in_scope(Some(settings.scope.as_slice()), &args.database, &args.collection) {
        return Ok(publish_plan(Some(&args), vec![]));
    }
    match events_of(&args.effect, answers) {
        Err(missing) => {
            // The read is given the arguments of the plan, the effect as the runner gave it, with the `_id`s and
            // whether only the `_id`s are wanted.
            let mut read = JsonObject::new();
            read.insert("connection".to_owned(), Json::from(args.connection.as_str()));
            read.insert("database".to_owned(), Json::from(args.database.as_str()));
            read.insert("collection".to_owned(), Json::from(args.collection.as_str()));
            read.insert("effect".to_owned(), field(answers.get("args"), "effect").cloned().unwrap_or(Json::Null));
            read.insert("ids".to_owned(), Json::Array(missing.ids));
            read.insert("onlyIds".to_owned(), Json::Bool(missing.kind == MissingKind::Remaining));
            Ok(need_read(missing.kind.key(), DOCUMENTS_READ, Json::Object(read)))
        }
        Ok(events) => {
            Ok(publish_plan(Some(&args), publish_steps(&linked.saved.id, &settings, &args.collection, &events)))
        }
    }
}

/// The feature, as the runner starts it.
pub const PUBLISH: OperationFeature = OperationFeature { id: "oplog.publish", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod oplog_publish {
        use super::super::*;
        use crate::oplog::testing::{app_state_with, cache_connection, connection, context_of, steps_of, with_args};
        use datardo_shared::connection::ConnectionView;
        use serde_json::json;

        fn linked() -> ConnectionView {
            connection(
                "c-local",
                "Local",
                json!({
                    "publishesTo": "c-cache",
                    "oplog": { "prefix": "app:", "namespaces": ["tenant1"], "scope": ["shop"] },
                }),
            )
        }

        fn publish_with(effect: &WriteEffect, more: Json, saved: Vec<ConnectionView>) -> Outcome {
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders", "effect": effect });
            plan(&context_of("oplog.publish", app_state_with(saved)), &with_args(args, more)).unwrap()
        }

        fn publish(effect: &WriteEffect, more: Json) -> Outcome {
            publish_with(effect, more, vec![linked(), cache_connection()])
        }

        /// Each step as `<channel> <message>`, the PUBLISH commands sent to db 0 of the linked connection.
        fn published(outcome: &Outcome) -> Vec<String> {
            steps_of(outcome)
                .iter()
                .map(|step| {
                    let Step::Engine(step) = step else {
                        panic!("Not a Redis step.");
                    };
                    let EngineRequest::Redis(request) = &step.request else {
                        panic!("Not a Redis step.");
                    };
                    assert_eq!(step.connection.as_str(), "c-cache");
                    assert!(!step.writes);
                    assert_eq!(request.database, 0);
                    let words: Vec<&str> = request.command.iter().map(|word| word.as_text().unwrap()).collect();
                    assert_eq!(words[0], "PUBLISH");
                    format!("{} {}", words[1], words[2])
                })
                .collect()
        }

        fn on_orders(published: Vec<String>) -> Vec<String> {
            published.into_iter().filter(|each| each.starts_with("app:orders ")).collect()
        }

        fn delete_many() -> MongoRequest {
            MongoRequest {
                database: "shop".to_owned(),
                collection: Some("orders".to_owned()),
                method: "deleteMany".to_owned(),
                arguments: vec![json!({ "status": "old" })],
                limit: None,
                time_limit_ms: None,
                session: None,
            }
        }

        fn with_method(method: &str, arguments: Vec<Json>) -> MongoRequest {
            MongoRequest { method: method.to_owned(), arguments, ..delete_many() }
        }

        fn ids(names: &[&str]) -> Vec<Json> {
            names.iter().map(|name| json!(name)).collect()
        }

        #[test]
        fn sends_an_edit_of_qty_to_the_collection_the_namespace_and_the_document() {
            let message = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
            let effect = WriteEffect::Updated { ids: ids(&["abc"]), update: json!({ "$set": { "qty": 3 } }) };
            assert_eq!(
                published(&publish(&effect, json!({}))),
                vec![
                    format!("app:orders {message}"),
                    format!("app:tenant1::orders {message}"),
                    format!("app:orders::abc {message}"),
                ]
            );
        }

        #[test]
        fn publishes_an_insert_for_each_document_inserted_and_a_removal_for_each_document_deleted() {
            let inserted = effect_of(
                &with_method("insertMany", vec![json!([{ "_id": "a" }, { "_id": "b" }])]),
                &json!({ "insertedIds": { "0": "a", "1": "b" } }),
                &[],
            );
            assert_eq!(
                on_orders(published(&publish(&inserted, json!({})))),
                vec![r#"app:orders {"e":"i","d":{"_id":"a"}}"#, r#"app:orders {"e":"i","d":{"_id":"b"}}"#]
            );
            let removed = effect_of(&delete_many(), &json!({ "deletedCount": 2 }), &ids(&["a", "b"]));
            assert_eq!(
                on_orders(published(&publish(&removed, json!({})))),
                vec![r#"app:orders {"e":"r","d":{"_id":"a"}}"#, r#"app:orders {"e":"r","d":{"_id":"b"}}"#]
            );
        }

        #[test]
        fn publishes_the_fields_of_the_operators_for_each_document_matched_when_at_least_one_was_modified() {
            let request = with_method("updateMany", vec![json!({}), json!({ "$set": { "a": 1 } })]);
            assert_eq!(
                effect_of(&request, &json!({ "matchedCount": 2, "modifiedCount": 0 }), &ids(&["a", "b"])),
                WriteEffect::None
            );
            let effect = effect_of(&request, &json!({ "matchedCount": 2, "modifiedCount": 1 }), &ids(&["a", "b"]));
            assert_eq!(
                on_orders(published(&publish(&effect, json!({})))),
                vec![
                    r#"app:orders {"e":"u","d":{"_id":"a"},"f":["a"]}"#,
                    r#"app:orders {"e":"u","d":{"_id":"b"},"f":["a"]}"#,
                ]
            );
        }

        #[test]
        fn reads_the_documents_after_a_pipeline_with_replace_with_and_publishes_their_fields() {
            let effect = WriteEffect::Updated { ids: ids(&["a"]), update: json!([{ "$replaceWith": "$b" }]) };
            let Outcome::Read { need } = publish(&effect, json!({})) else {
                panic!("Expected a read");
            };
            assert_eq!(need.key, "documents");
            assert_eq!(need.read.as_str(), DOCUMENTS_READ);
            assert_eq!(
                need.args,
                json!({
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "effect": effect,
                    "ids": ["a"],
                    "onlyIds": false,
                })
            );
            let read = publish(&effect, json!({ "documents": [{ "_id": "a", "x": 1, "y": 2 }] }));
            assert_eq!(published(&read)[0], r#"app:orders {"e":"u","d":{"_id":"a"},"f":["x","y"]}"#);
        }

        #[test]
        fn publishes_a_removal_only_for_the_documents_no_longer_there_when_fewer_were_deleted_than_matched() {
            let effect = effect_of(&delete_many(), &json!({ "deletedCount": 1 }), &ids(&["a", "b"]));
            let Outcome::Read { need } = publish(&effect, json!({})) else {
                panic!("Expected a read");
            };
            assert_eq!((need.key.as_str(), need.read.as_str()), ("remaining", DOCUMENTS_READ));
            assert_eq!(need.args["onlyIds"], json!(true));
            let steps = published(&publish(&effect, json!({ "remaining": [{ "_id": "b" }] })));
            assert_eq!(on_orders(steps), vec![r#"app:orders {"e":"r","d":{"_id":"a"}}"#]);
        }

        #[test]
        fn publishes_nothing_without_a_linked_connection_or_for_a_collection_outside_its_databases() {
            let effect = WriteEffect::Inserted { ids: ids(&["a"]) };
            let alone =
                publish_with(&effect, json!({}), vec![connection("c-local", "Local", json!({})), cache_connection()]);
            assert!(steps_of(&alone).is_empty());
            let args =
                json!({ "connection": "c-local", "database": "admin", "collection": "orders", "effect": effect });
            let elsewhere = plan(
                &context_of("oplog.publish", app_state_with(vec![linked(), cache_connection()])),
                &with_args(args, json!({})),
            )
            .unwrap();
            assert!(steps_of(&elsewhere).is_empty());
        }

        #[test]
        fn knows_a_linked_connection_that_was_removed_which_the_runner_reports() {
            let state = app_state_with(vec![linked()]);
            assert_eq!(publishing_of(&state, &ConnectionId::from("c-local")), Publishing::MissingLink);
            let effect = WriteEffect::Inserted { ids: ids(&["a"]) };
            assert!(steps_of(&publish_with(&effect, json!({}), vec![linked()])).is_empty());
        }

        #[test]
        fn publishes_nothing_for_a_document_whose_id_cannot_be_a_meteor_id() {
            let effect = WriteEffect::Inserted { ids: vec![json!({ "a": 1 })] };
            assert!(published(&publish(&effect, json!({}))).is_empty());
        }

        #[test]
        fn reads_the_ids_matched_before_an_update_or_a_delete_by_filter() {
            let connection = ConnectionId::from("c-local");
            let EngineRequest::Mongodb(read) = matched_ids_request(&connection, &delete_many()).unwrap().request else {
                panic!("Expected a read of MongoDB");
            };
            assert_eq!(read.method, "find");
            assert_eq!(read.arguments, vec![json!({ "status": "old" }), json!({ "projection": { "_id": 1 } })]);
            let one = matched_ids_request(&connection, &with_method("deleteOne", vec![json!({ "status": "old" })]));
            let EngineRequest::Mongodb(one) = one.unwrap().request else {
                panic!("Expected a read of MongoDB");
            };
            assert_eq!(one.limit, Some(1));
            assert!(matched_ids_request(&connection, &with_method("insertOne", vec![json!({})])).is_none());
        }

        #[test]
        fn names_the_ids_of_a_bulk_write_to_read_them_before_and_after() {
            let operations = json!([
                { "insertOne": { "document": { "_id": 1 } } },
                { "updateOne": { "filter": { "_id": 2 }, "update": { "$set": { "a": 1 } } } },
                { "deleteMany": { "filter": { "a": 1 } } },
            ]);
            assert_eq!(bulk_write_ids(&with_method("bulkWrite", vec![operations])), vec![json!(1), json!(2)]);
        }
    }
}
