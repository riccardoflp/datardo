//! Ported from `src/runner/publish.ts`
//! Publishing the writes of a plan for redis-oplog (`runner.run`, step 5; `oplog.publish`): before an update or a
//! delete by filter, the `_id`s it matches; before and after a `bulkWrite`, the documents it may touch; after each
//! write, what it did (`effect_of`). Once the steps have run, `oplog.publish` turns each write into `PUBLISH`
//! commands, which go out in the background. Nothing here fails the plan: a read that fails leaves that write
//! unpublished, and says so in the Log.

use crate::decide::{Decided, Hook};
use crate::log::LogEntry;
use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::steps::StepEnded;
use crate::thrown::Thrown;
use datardo_features::oplog::publish::{PublishArgs, WriteEffect, bulk_write_ids, effect_of, matched_ids_request};
use datardo_features::oplog::scope::in_scope;
use datardo_features::oplog::text::MISSING_LINK;
use datardo_features::oplog::types::{Publishing as PublishingTo, oplog_settings_of, publishing_of};
use datardo_features::undo::plans::record_args::{InsertOutcome, failed_insert_ids};
use datardo_shared::engine_request::EngineName;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::feature::{Answers, Context, EngineStep, Plan, Step};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The feature that publishes.
pub const PUBLISH_FEATURE: &str = "oplog.publish";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one write did, on its connection and collection.
struct Written {
    step: EngineStep,
    effect: WriteEffect,
}

fn documents_of(reply: &Json) -> Vec<Json> {
    reply.as_array().cloned().unwrap_or_default()
}

fn ids_of(documents: &[Json]) -> Vec<Json> {
    documents.iter().filter_map(|document| document.as_object().and_then(|fields| fields.get("_id")).cloned()).collect()
}

/// The request of a step that writes to the documents of a collection.
fn mongo_of(step: &EngineStep) -> Option<&MongoRequest> {
    match &step.request {
        EngineRequest::Mongodb(request) if request.collection.is_some() => Some(request),
        _ => None,
    }
}

/// The writes of one plan, watched for redis-oplog.
pub struct Publishing<'a> {
    runner: &'a Runner,
    context: Context,
    cancel: CancellationToken,
    before: Mutex<HashMap<usize, Vec<Json>>>,
    /// The documents the batch being sent replaces, as they were.
    batch_before: Mutex<Vec<Json>>,
    written: Mutex<Vec<Written>>,
}

impl<'a> Publishing<'a> {
    /// The watcher of a plan whose `publishes` is true; none for any other, or without the feature.
    #[must_use]
    pub fn of(runner: &'a Runner, plan: &Plan, context: &Context, cancel: &CancellationToken) -> Option<Self> {
        (plan.publishes && runner.ports().features.has(PUBLISH_FEATURE)).then(|| Self {
            runner,
            context: context.clone(),
            cancel: cancel.clone(),
            before: Mutex::new(HashMap::new()),
            batch_before: Mutex::new(Vec::new()),
            written: Mutex::new(Vec::new()),
        })
    }

    /// Whether a step writes to a collection whose writes are published, or would be but for a missing link.
    fn relevant<'s>(&self, step: &'s Step) -> Option<(&'s EngineStep, &'s MongoRequest)> {
        let Step::Engine(step) = step else {
            return None;
        };
        // A fed step is published batch by batch (`before_batch`, `after_batch`), not as a whole.
        if step.fed.is_some() {
            return None;
        }
        self.relevant_write(step).map(|request| (step, request))
    }

    fn relevant_write<'s>(&self, step: &'s EngineStep) -> Option<&'s MongoRequest> {
        if !step.writes {
            return None;
        }
        let request = mongo_of(step)?;
        let state = self.runner.ports().state.get();
        let mongo = saved_connection(&state.connections, &step.connection)?;
        if mongo.saved.engine != EngineName::Mongodb || mongo.saved.publishes_to.is_none() {
            return None;
        }
        let scope = oplog_settings_of(mongo.saved.oplog.as_ref()).scope;
        let collection = request.collection.as_deref().unwrap_or_default();
        in_scope(Some(scope.as_slice()), &request.database, collection).then_some(request)
    }

    /// Before a batch of a fed step: for a `bulkWrite`, the documents it replaces, read by their `_id`s.
    pub async fn before_batch(&self, step: &EngineStep, batch: &MongoRequest) {
        if self.relevant_write(step).is_none() || batch.method != "bulkWrite" {
            return;
        }
        match self.find_by_ids(step, batch, bulk_write_ids(batch)).await {
            Ok(found) => *lock(&self.batch_before) = found,
            Err(error) => self.failed_read(&error),
        }
    }

    /// After a batch of a fed step, what it did is published at once, so that the events follow the batches in
    /// their order: the `_id`s an `insertMany` inserted, or what a `bulkWrite` changed.
    pub async fn after_batch(&self, step: &EngineStep, batch: &MongoRequest, inserted: &[Json]) {
        if self.relevant_write(step).is_none() {
            return;
        }
        let effect = if batch.method == "bulkWrite" {
            let before = std::mem::take(&mut *lock(&self.batch_before));
            match self.find_by_ids(step, batch, bulk_write_ids(batch)).await {
                Ok(after) => WriteEffect::Changes { before, after },
                Err(error) => {
                    self.failed_read(&error);
                    return;
                }
            }
        } else {
            WriteEffect::Inserted { ids: inserted.to_vec() }
        };
        let written = Written { step: step.clone(), effect };
        if let Err(error) = self.publish_one(&written).await {
            self.runner.warn_publishing(&step.connection, &error.text(), &[]);
        }
    }

    async fn find(&self, step: &EngineStep, request: EngineRequest) -> Result<Vec<Json>, Thrown> {
        let request = ConnectionRequest { connection: step.connection.clone(), request };
        Ok(documents_of(&self.runner.ports().engines.send(&request, &self.cancel).await?.to_json()))
    }

    async fn find_by_ids(
        &self,
        step: &EngineStep,
        request: &MongoRequest,
        ids: Vec<Json>,
    ) -> Result<Vec<Json>, Thrown> {
        let find = MongoRequest {
            database: request.database.clone(),
            collection: request.collection.clone(),
            method: "find".to_owned(),
            arguments: vec![json!({ "_id": { "$in": ids } })],
            limit: None,
            time_limit_ms: None,
            session: None,
        };
        self.find(step, EngineRequest::Mongodb(find)).await
    }

    fn failed_read(&self, error: &Thrown) {
        let text = format!("read before publishing failed: {}", error.text());
        self.runner.log(vec![LogEntry::new(PUBLISH_FEATURE, LogKind::Error, text)]);
    }

    /// Before a write: the `_id`s an update or a delete matches, or the documents a `bulkWrite` may touch.
    pub async fn before_step(&self, step: &Step, index: usize) {
        let Some((write, request)) = self.relevant(step) else {
            return;
        };
        let read = if request.method == "bulkWrite" {
            self.find_by_ids(write, request, bulk_write_ids(request)).await.map(Some)
        } else {
            match matched_ids_request(&write.connection, request) {
                None => Ok(None),
                Some(matched) => self.find(write, matched.request).await.map(|found| Some(ids_of(&found))),
            }
        };
        match read {
            Ok(Some(found)) => {
                lock(&self.before).insert(index, found);
            }
            Ok(None) => {}
            Err(error) => self.failed_read(&error),
        }
    }

    /// After a write, done or failed: what it did.
    pub async fn after_step(&self, step: &Step, index: usize, ended: &StepEnded) {
        let Some((write, request)) = self.relevant(step) else {
            return;
        };
        match self.effect_of(step, write, request, index, ended).await {
            Ok(Some(effect)) if effect != WriteEffect::None => {
                lock(&self.written).push(Written { step: write.clone(), effect });
            }
            Ok(_) => {}
            Err(error) => self.failed_read(&error),
        }
    }

    async fn effect_of(
        &self,
        step: &Step,
        write: &EngineStep,
        request: &MongoRequest,
        index: usize,
        ended: &StepEnded,
    ) -> Result<Option<WriteEffect>, Thrown> {
        let before = lock(&self.before).get(&index).cloned().unwrap_or_default();
        if request.method == "bulkWrite" {
            let after = self.find_by_ids(write, request, bulk_write_ids(request)).await?;
            return Ok(Some(WriteEffect::Changes { before, after }));
        }
        let error = match ended {
            StepEnded::Done(reply) => return Ok(Some(effect_of(request, reply, &before))),
            StepEnded::Failed(error) => error,
        };
        let all = match request.method.as_str() {
            "insertOne" => vec![request.arguments.first().cloned().unwrap_or(Json::Null)],
            "insertMany" => documents_of(request.arguments.first().unwrap_or(&Json::Null)),
            _ => return Ok(None),
        };
        let failed_operations = error
            .failed_operations()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|each| usize::try_from(each).ok())
            .collect();
        let failed: HashSet<String> =
            failed_insert_ids(step, &InsertOutcome::Failed { failed_operations }).iter().map(Json::to_string).collect();
        let ids = ids_of(&all).into_iter().filter(|id| !failed.contains(&id.to_string())).collect();
        Ok(Some(WriteEffect::Inserted { ids }))
    }

    /// Once the steps have run: the `PUBLISH` commands of each write, queued to go out in the background.
    pub async fn publish(&self) {
        let written = std::mem::take(&mut *lock(&self.written));
        for each in written {
            if let Err(error) = self.publish_one(&each).await {
                self.runner.warn_publishing(&each.step.connection, &error.text(), &[]);
            }
        }
    }

    async fn publish_one(&self, written: &Written) -> Result<(), Thrown> {
        let runner = self.runner;
        let state = runner.ports().state.get();
        let mongo = &written.step.connection;
        let linked = match publishing_of(&state, mongo) {
            PublishingTo::MissingLink => {
                runner.warn_publishing(mongo, MISSING_LINK, &[]);
                return Ok(());
            }
            PublishingTo::None => return Ok(()),
            PublishingTo::Publishes { linked, .. } => linked.saved.id.clone(),
        };
        let Some(request) = mongo_of(&written.step) else {
            return Ok(());
        };
        let args = PublishArgs {
            connection: mongo.clone(),
            database: request.database.clone(),
            collection: request.collection.clone().unwrap_or_default(),
            effect: written.effect.clone(),
        };
        let hook = Hook {
            context: Context {
                state,
                target: Target::Collection {
                    connection: mongo.clone(),
                    database: args.database.clone(),
                    collection: args.collection.clone(),
                },
                ..self.context.clone()
            },
            cancel: self.cancel.clone(),
            answered: None,
        };
        let mut given = Answers::new();
        given.insert("args".to_owned(), args.to_args());
        let Decided::Plan { plan, .. } = runner.decide(&hook, PUBLISH_FEATURE, given).await? else {
            return Ok(());
        };
        let requests: Vec<RedisRequest> = plan
            .steps
            .into_iter()
            .filter_map(|each| match each {
                Step::Engine(EngineStep { request: EngineRequest::Redis(request), .. }) => Some(request),
                _ => None,
            })
            .collect();
        runner.publishing().enqueue(mongo, &linked, requests);
        Ok(())
    }
}

/// The runner after the steps of a plan that publishes (`runner.run`, step 5), from `test/unit/oplog/runner-publish
/// .test.ts`: the matched `_id`s read before a write by filter, the events of each write sent to the linked Redis
/// connection in the background (`oplog.publish`), and the warning when they cannot be sent, at most once every 30
/// seconds and without secrets (`oplog.publish-error`). The server is the fake one of the undo history's tests.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing::world::{WorldOptions, delete_documents, update_documents, world};

    fn sent(channel: &str, message: &str) -> (String, String) {
        (channel.to_owned(), message.to_owned())
    }

    mod oplog_publish {
        use super::*;

        #[tokio::test]
        async fn publishes_an_update_of_three_documents_to_the_collection_s_and_to_each_document_s_channel() {
            let tested = world(WorldOptions::default());
            tested.start(&update_documents(&["o1", "o2", "o3"], json!({ "status": "paid" }))).await;
            let expected: Vec<(String, String)> = ["o1", "o2", "o3"]
                .iter()
                .flat_map(|id| {
                    let message = format!(r#"{{"e":"u","d":{{"_id":"{id}"}},"f":["status"]}}"#);
                    [sent("orders", &message), sent(&format!("orders::{id}"), &message)]
                })
                .collect();
            assert_eq!(tested.published().await, expected);
        }

        #[tokio::test]
        async fn publishes_a_delete_by_filter_for_the_documents_it_matched_before() {
            let tested = world(WorldOptions::default());
            tested.start(&delete_documents(json!({ "_id": "o2" }))).await;
            let message = r#"{"e":"r","d":{"_id":"o2"}}"#;
            assert_eq!(tested.published().await, vec![sent("orders", message), sent("orders::o2", message)]);
        }

        #[tokio::test]
        async fn publishes_the_documents_a_fed_step_inserts_batch_by_batch_in_their_order() {
            use crate::testing::fed_insert_step;
            use datardo_shared::feed::DocumentsFeed;
            let tested = world(WorldOptions::default());
            let documents: Vec<Json> = (1..=120).map(|n| json!({ "_id": format!("p{n}") })).collect();
            let feed = DocumentsFeed::Documents { documents };
            let mut step = fed_insert_step("orders", "insertMany", json!({ "ordered": false }), feed, None);
            if let Some(fed) = step.fed.as_mut() {
                fed.batches.documents = 50;
            }
            let keeps = json!({ "kind": "ids", "database": "shop", "collection": "orders", "ids": [] });
            tested.start(&crate::testing::world::orders_plan("Paste", step, keeps)).await;
            let on_collection: Vec<String> = tested
                .published()
                .await
                .into_iter()
                .filter(|(channel, _)| channel == "orders")
                .map(|(_, message)| message)
                .collect();
            let expected: Vec<String> = (1..=120).map(|n| format!(r#"{{"e":"i","d":{{"_id":"p{n}"}}}}"#)).collect();
            assert_eq!(on_collection, expected);
        }

        #[tokio::test]
        async fn publishes_nothing_for_a_connection_linked_to_no_redis_connection() {
            let tested = world(WorldOptions { publishes_to: None, ..WorldOptions::default() });
            tested.start(&update_documents(&["o1"], json!({ "status": "paid" }))).await;
            assert!(tested.published().await.is_empty());
        }
    }

    mod oplog_publish_error {
        use super::*;

        #[tokio::test]
        async fn warns_once_in_30_seconds_without_the_secrets_of_the_linked_connection_and_the_write_stays_done() {
            let tested = world(WorldOptions {
                publish_fails: Some("NOAUTH for redis://u:s3cret@cache:6379"),
                ..WorldOptions::default()
            });
            let update = update_documents(&["o1"], json!({ "status": "paid" }));
            tested.start(&update).await;
            tested.published().await;
            tested.start(&update).await;
            tested.published().await;
            let state = tested.test.state();
            let warnings: Vec<&str> = state
                .runner
                .notifications
                .iter()
                .filter(|each| each.level == datardo_shared::feature::Level::Warning)
                .map(|each| each.text.as_str())
                .collect();
            assert_eq!(
                warnings,
                vec![
                    "The change was saved, but couldn't be published to Redis for redis-oplog (Local): NOAUTH for redis://…@cache:6379"
                ]
            );
            let last = datardo_shared::json::to_json(&state.oplog);
            assert_eq!(last["lastErrors"]["local"]["message"], "NOAUTH for redis://…@cache:6379");
            assert_eq!(tested.orders()[0]["status"], "paid");
        }

        #[tokio::test]
        async fn warns_when_the_linked_connection_is_missing() {
            let tested = world(WorldOptions { publishes_to: Some("c-gone"), ..WorldOptions::default() });
            tested.start(&update_documents(&["o1"], json!({ "status": "paid" }))).await;
            tested.published().await;
            let texts: Vec<String> =
                tested.test.state().runner.notifications.iter().map(|each| each.text.clone()).collect();
            assert!(
                texts.contains(
                    &"The change was saved, but couldn't be published to Redis for redis-oplog (Local): The linked \
                  connection is missing: choose it again in the connection."
                        .to_owned()
                )
            );
        }
    }
}
