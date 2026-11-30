//! Ported from `src/runner/fed.ts`
//! The steps whose documents come from a feed ([`DocumentsFeed`](datardo_shared::feed::DocumentsFeed)): each batch
//! the feed gives is sent as the step's `insertMany` or `bulkWrite`, and **Cancel** is looked at between batches,
//! never in the middle of one. The steps fed from one archive are run together, so that the file is read once. What
//! each batch did is counted for the message that ends the plan ([`FedTotals`]), with the `_id`s inserted, which the
//! undo history keeps.

use crate::fed_record::{ReplacedImages, replaced_for};
use crate::log::LogEntry;
use crate::ports::{CancellationToken, FedBatch, PortFuture};
use crate::steps::{Running, StepEnded, StepObserver};
use crate::thrown::Thrown;
use datardo_features::transfer::text::counted;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{EngineStep, Step};
use datardo_shared::feed::{
    DocumentsFeed, FailedIndex, FedEnd, FedIndexes, FedStepTotals, FedTotals, StepFeed, fed_step,
};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::{LogKind, WorkChange};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The code of a write refused because its `_id` (or another unique key) already exists.
const DUPLICATE_KEY: i64 = 11000;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a tally has counted so far.
#[derive(Default)]
struct Counted {
    counts: BTreeMap<usize, FedStepTotals>,
    created: u64,
    failed_indexes: Vec<FailedIndex>,
    /// The `_id`s inserted by each step, in the order the steps first inserted.
    ids: Vec<(usize, Vec<Json>)>,
}

/// What the runner counts of a plan with fed steps: the documents of each, the indexes the plan creates, and the
/// `_id`s inserted. It also watches the plan's steps, for the indexes.
pub struct FedTally {
    started: f64,
    counted: Mutex<Counted>,
}

fn mongo_of(step: &EngineStep) -> Option<&MongoRequest> {
    match &step.request {
        EngineRequest::Mongodb(request) => Some(request),
        EngineRequest::Redis(_) => None,
    }
}

fn new_counts(step: &EngineStep) -> FedStepTotals {
    let request = mongo_of(step);
    FedStepTotals {
        database: request.map(|request| request.database.clone()).unwrap_or_default(),
        collection: request.and_then(|request| request.collection.clone()).unwrap_or_default(),
        read: 0,
        inserted: 0,
        duplicates: 0,
        failed: 0,
        first_error: None,
        first_other_error: None,
    }
}

impl FedTally {
    /// Starts counting at `now`.
    #[must_use]
    pub fn new(now: f64) -> Self {
        Self { started: now, counted: Mutex::new(Counted::default()) }
    }

    /// The counts of a fed step as they are now, made the first time.
    pub fn counts_of(&self, index: usize, step: &EngineStep) -> FedStepTotals {
        lock(&self.counted).counts.entry(index).or_insert_with(|| new_counts(step)).clone()
    }

    /// Changes the counts of a fed step, made the first time, and gives them as they are after.
    fn count(&self, index: usize, step: &EngineStep, change: impl FnOnce(&mut FedStepTotals)) -> FedStepTotals {
        let mut counted = lock(&self.counted);
        let counts = counted.counts.entry(index).or_insert_with(|| new_counts(step));
        change(counts);
        counts.clone()
    }

    /// Keeps the `_id`s a batch of a step inserted.
    pub fn inserted(&self, index: usize, ids: Vec<Json>) {
        let mut counted = lock(&self.counted);
        match counted.ids.iter_mut().find(|(each, _)| *each == index) {
            Some((_, kept)) => kept.extend(ids),
            None => counted.ids.push((index, ids)),
        }
    }

    /// The `_id`s every fed step inserted.
    #[must_use]
    pub fn inserted_ids(&self) -> Vec<Json> {
        lock(&self.counted).ids.iter().flat_map(|(_, ids)| ids.iter().cloned()).collect()
    }

    /// The `_id`s one fed step inserted.
    #[must_use]
    pub fn inserted_ids_of(&self, index: usize) -> Vec<Json> {
        lock(&self.counted).ids.iter().find(|(each, _)| *each == index).map(|(_, ids)| ids.clone()).unwrap_or_default()
    }

    /// What was counted, once the plan ended.
    #[must_use]
    pub fn totals(
        &self,
        now: f64,
        ended: FedEnd,
        error: Option<String>,
        recorded: u64,
        not: Option<String>,
    ) -> FedTotals {
        let counted = lock(&self.counted);
        FedTotals {
            milliseconds: now - self.started,
            steps: counted.counts.values().cloned().collect(),
            indexes: FedIndexes { created: counted.created, failed: counted.failed_indexes.clone() },
            ended,
            error,
            recorded,
            not_recorded: not,
            failed_groups: Vec::new(),
        }
    }
}

impl StepObserver for FedTally {
    /// Nothing is looked at before a step.
    fn before<'a>(&'a self, _step: &'a Step, _index: usize) -> PortFuture<'a, ()> {
        Box::pin(async {})
    }

    /// After a step: an index created, or one that failed.
    fn after<'a>(&'a self, step: &'a Step, _index: usize, ended: &'a StepEnded) -> PortFuture<'a, ()> {
        if let Step::Engine(step) = step
            && let Some(request) = mongo_of(step)
            && request.method == "createIndexes"
        {
            let mut counted = lock(&self.counted);
            match ended {
                StepEnded::Done(_) => counted.created += 1,
                StepEnded::Failed(error) => {
                    let first = request.arguments.first().and_then(Json::as_array).and_then(|indexes| indexes.first());
                    let name = first.and_then(|first| first.get("name")).and_then(Json::as_str).unwrap_or_default();
                    counted.failed_indexes.push(FailedIndex {
                        index: name.to_owned(),
                        on: request.collection.clone().unwrap_or_default(),
                        error: error.text(),
                    });
                }
            }
        }
        Box::pin(async {})
    }
}

/// The steps run with the fed step at `index`: the steps after it fed from the same archive, and itself.
#[must_use]
pub fn fed_group(steps: &[Step], index: usize) -> Vec<usize> {
    let archive_of = |step: &Step| match fed_step(step) {
        Some((_, StepFeed { feed: DocumentsFeed::Archive { path, .. }, .. })) => Some(path.clone()),
        _ => None,
    };
    let Some(path) = steps.get(index).and_then(archive_of) else {
        return vec![index];
    };
    (index..steps.len()).take_while(|at| steps.get(*at).and_then(archive_of).as_ref() == Some(&path)).collect()
}

fn id_of(document: &Json) -> Option<&Json> {
    document.as_object().and_then(|fields| fields.get("_id"))
}

/// The request of one batch: the step's own, with the batch's documents in place of its empty list. A `bulkWrite`
/// replaces each document by `_id`, with `upsert`, and inserts one without `_id`.
///
/// # Errors
/// A fed step whose request is not one of MongoDB.
pub fn batch_request(step: &EngineStep, documents: &[Json]) -> Result<MongoRequest, Thrown> {
    let Some(request) = mongo_of(step) else {
        return Err(Thrown::message("Datardo cannot read the documents of this step."));
    };
    let options = request.arguments.get(1).cloned().unwrap_or_else(|| Json::Object(JsonObject::new()));
    let first = if request.method == "bulkWrite" {
        documents
            .iter()
            .map(|document| match id_of(document) {
                None => json!({ "insertOne": { "document": document } }),
                Some(id) => {
                    json!({ "replaceOne": { "filter": { "_id": id }, "replacement": document, "upsert": true } })
                }
            })
            .collect()
    } else {
        documents.to_vec()
    };
    Ok(MongoRequest { arguments: vec![Json::Array(first), options], ..request.clone() })
}

/// What the server refused of a batch, from its error; none when the whole batch failed.
struct Refused {
    operations: Vec<u64>,
    codes: Vec<i64>,
    message: String,
}

fn refused_of(error: &Thrown) -> Option<Refused> {
    let operations = error.failed_operations().unwrap_or_default();
    if operations.is_empty() {
        return None;
    }
    Some(Refused { operations, codes: error.failed_codes(), message: error.text() })
}

/// How a batch ended: the server's reply, or what it refused of it.
enum BatchEnded {
    Sent(Json),
    Refused(Refused),
}

/// Counts what a batch did, from its reply or its error; gives the `_id`s it inserted.
fn count_batch(counts: &mut FedStepTotals, documents: &[Json], ended: &BatchEnded) -> Vec<Json> {
    let refused: HashSet<u64> = match ended {
        BatchEnded::Refused(refused) => refused.operations.iter().copied().collect(),
        BatchEnded::Sent(_) => HashSet::new(),
    };
    let given = match ended {
        BatchEnded::Sent(reply) => reply.get("insertedIds").and_then(Json::as_object).cloned().unwrap_or_default(),
        BatchEnded::Refused(_) => JsonObject::new(),
    };
    let size = refused.len() as u64;
    counts.read += documents.len() as u64;
    counts.inserted = (counts.inserted + documents.len() as u64).saturating_sub(size);
    if let BatchEnded::Refused(Refused { codes, message, .. }) = ended {
        let duplicates = codes.iter().filter(|code| **code == DUPLICATE_KEY).count() as u64;
        counts.duplicates += duplicates;
        counts.failed += size.saturating_sub(duplicates);
        counts.first_error.get_or_insert_with(|| message.clone());
        if duplicates < size {
            counts.first_other_error.get_or_insert_with(|| message.clone());
        }
    }
    documents
        .iter()
        .enumerate()
        .filter(|(at, _)| !refused.contains(&(*at as u64)))
        .filter_map(|(at, document)| id_of(document).or_else(|| given.get(&at.to_string())).cloned())
        .collect()
}

/// What the work in progress says after a batch of a step.
fn report_progress(running: &Running<'_>, fed: &StepFeed, counts: &FedStepTotals) {
    let work = fed.work.as_ref();
    let done = counts.read + work.and_then(|work| work.before).unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let change = match work {
        Some(work) if work.total.is_some() => WorkChange {
            title: Some(work.title.clone()),
            done: Some(done as f64),
            total: work.total.map(|total| total as f64),
            unit: Some(work.unit.clone().unwrap_or_default()),
            ..WorkChange::default()
        },
        _ => WorkChange {
            title: work.map(|work| work.title.clone()),
            detail: Some(format!(
                "{}.{}: {}",
                counts.database,
                counts.collection,
                counted(done as f64, "document", None)
            )),
            ..WorkChange::default()
        },
    };
    running.work.change(change);
}

/// The fed steps run together, with their indexes, their tally and what reads what they replace.
struct Group<'a> {
    steps: Vec<(&'a EngineStep, &'a StepFeed)>,
    indexes: &'a [usize],
    tally: &'a FedTally,
    replaced: &'a [ReplacedImages],
}

impl Running<'_> {
    /// Sends one batch: a whole batch that fails stops the plan; documents the server refused are counted.
    async fn send_batch(&self, step: &EngineStep, batch: &MongoRequest) -> Result<BatchEnded, Thrown> {
        let request =
            ConnectionRequest { connection: step.connection.clone(), request: EngineRequest::Mongodb(batch.clone()) };
        // The batch is sent whole even when Cancel is pressed meanwhile: the plan stops after it.
        let cancel = CancellationToken::new();
        match self.runner.ports().engines.send(&request, &cancel).await {
            Ok(reply) => Ok(BatchEnded::Sent(reply.to_json())),
            Err(error) => refused_of(&error).map(BatchEnded::Refused).ok_or(error),
        }
    }

    /// Sends a batch to its step and counts it; stops after it when Cancel was pressed.
    async fn send_fed(&self, group: &Group<'_>, batch: FedBatch) -> Result<(), Thrown> {
        let (Some(index), Some((step, fed))) = (group.indexes.get(batch.feed), group.steps.get(batch.feed)) else {
            return Ok(());
        };
        if let Some(replaced) = replaced_for(group.replaced, step) {
            replaced.before_batch(self.runner, step, &batch.documents).await?;
        }
        let request = batch_request(step, &batch.documents)?;
        if let Some(observer) = self.observer {
            observer.before_batch(step, &request).await;
        }
        let ended = self.send_batch(step, &request).await?;
        let mut ids = Vec::new();
        let counts = group.tally.count(*index, step, |counts| ids = count_batch(counts, &batch.documents, &ended));
        if let Some(observer) = self.observer {
            observer.after_batch(step, &request, &ids).await;
        }
        group.tally.inserted(*index, ids);
        report_progress(self, fed, &counts);
        if self.work.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        Ok(())
    }

    /// Runs the fed steps at `indexes` of the plan: their feeds read together, each batch sent to its step, the
    /// documents counted in `tally`. Cancelled between two batches.
    ///
    /// # Errors
    /// A batch that failed whole, a feed that could not be read, or the cancel.
    pub(crate) async fn run_fed(
        &self,
        steps: &[Step],
        indexes: &[usize],
        tally: &FedTally,
        replaced: &[ReplacedImages],
    ) -> Result<(), Thrown> {
        let fed: Vec<(&EngineStep, &StepFeed)> =
            indexes.iter().filter_map(|index| steps.get(*index).and_then(fed_step)).collect();
        let Some((first, first_feed)) = fed.first().copied() else {
            return Ok(());
        };
        let runner = self.runner;
        let Some(feeds) = runner.ports().feeds.clone() else {
            return Err(Thrown::message("Datardo cannot read the documents of this step."));
        };
        let connection = runner.connection_name(&first.connection);
        let feature = self.context.feature.as_str();
        runner.log(
            fed.iter()
                .map(|(step, _)| LogEntry::new(feature, LogKind::Step, step.text.clone()).on(Some(connection.clone())))
                .collect(),
        );
        if let Some(work) = &first_feed.work {
            self.work.change(WorkChange { title: Some(work.title.clone()), ..WorkChange::default() });
        }
        for (index, (step, _)) in indexes.iter().zip(&fed) {
            tally.counts_of(*index, step);
        }
        let group = Group { steps: fed.clone(), indexes, tally, replaced };
        let feeds_read: Vec<DocumentsFeed> = fed.iter().map(|(_, each)| each.feed.clone()).collect();
        let mut reader = feeds.read(feeds_read, first_feed.batches, self.work.token().clone());
        let read: Result<(), Thrown> = async {
            while let Some(batch) = reader.next().await {
                self.send_fed(&group, batch?).await?;
            }
            Ok(())
        }
        .await;
        // A feed whose reading was stopped by Cancel ends with its own error: the plan was cancelled.
        if let Err(error) = read {
            return Err(if self.work.is_cancelled() { Thrown::cancelled() } else { error });
        }
        if self.work.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        runner.log(
            indexes
                .iter()
                .zip(&fed)
                .map(|(index, (step, _))| {
                    let counts = tally.counts_of(*index, step);
                    LogEntry::new(feature, LogKind::Outcome, format!("{} changed", counts.inserted))
                        .on(Some(connection.clone()))
                })
                .collect(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::{EngineReply, FedSummary};
    use crate::runtime::Runner;
    use crate::start::StartOptions;
    use crate::testing::{
        Harness, Options, Server, TestFeeds, fed_insert_step, harness, plan_feature, plan_intent, plan_of,
    };
    use datardo_shared::bridge::IntentResult;
    use datardo_shared::feature::{After, Danger, Level, Plan};
    use datardo_shared::feed::FedWork;
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::json::to_json;
    use std::sync::{Arc, OnceLock, Weak};

    fn archive(collection: &str, path: &str) -> Step {
        let feed = DocumentsFeed::Archive {
            path: path.to_owned(),
            database: "shop".to_owned(),
            collection: collection.to_owned(),
        };
        Step::Engine(fed_insert_step(collection, "insertMany", json!({}), feed, None))
    }

    fn documents(count: usize) -> Vec<Json> {
        (1..=count).map(|at| json!({ "_id": { "$numberInt": at.to_string() } })).collect()
    }

    fn insert_step(count: usize, total: Option<u64>) -> Step {
        let work = FedWork {
            title: "Importing into shop.orders".into(),
            total,
            unit: total.map(|_| "documents".to_owned()),
            before: None,
        };
        let feed = DocumentsFeed::Documents { documents: documents(count) };
        Step::Engine(fed_insert_step("orders", "insertMany", json!({ "ordered": false }), feed, Some(work)))
    }

    fn plan(steps: Vec<Step>) -> Plan {
        Plan { steps, ..plan_of("Import", vec![], Danger::None) }
    }

    /// The runner with the feeds of the tests and a summary that counts, given a server.
    struct Fed {
        test: Harness,
        result: IntentResult,
        totals: Arc<Mutex<Vec<FedTotals>>>,
    }

    fn ok_reply() -> Server {
        Arc::new(|_request, _cancel| Box::pin(async { Ok(EngineReply::Mongo(json!({ "insertedCount": 1 }))) }))
    }

    async fn running(plan: &Plan, server: Server, runner: Option<Arc<OnceLock<Weak<Runner>>>>) -> Fed {
        let totals: Arc<Mutex<Vec<FedTotals>>> = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&totals);
        let summary: FedSummary = Arc::new(move |_context, _plan, counted| {
            kept.lock().unwrap().push(counted.clone());
            let inserted = counted.steps.first().map_or(0, |step| step.inserted);
            Some(vec![After::Notify {
                level: Level::Success,
                text: format!("Imported {inserted}."),
                actions: None,
                details: None,
                element: None,
            }])
        });
        let test = harness(Options {
            features: vec![plan_feature("transfer.import")],
            server: Some(server),
            feeds: Some(Arc::new(TestFeeds)),
            fed_summary: Some(summary),
            ..Options::default()
        });
        if let Some(holder) = runner {
            holder.set(Arc::downgrade(&test.runner)).unwrap();
        }
        let result = test.runner.start(plan_intent("transfer.import", plan), StartOptions::default()).await;
        Fed { test, result, totals }
    }

    fn sent_documents(test: &Harness) -> Vec<usize> {
        test.sent
            .lock()
            .unwrap()
            .iter()
            .map(|request| match &request.request {
                EngineRequest::Mongodb(request) => {
                    request.arguments.first().and_then(Json::as_array).map_or(0, Vec::len)
                }
                EngineRequest::Redis(_) => 0,
            })
            .collect()
    }

    fn first_totals(fed: &Fed) -> Json {
        to_json(&fed.totals.lock().unwrap()[0])
    }

    mod runner_run {
        use super::*;

        #[tokio::test]
        async fn sends_the_documents_of_a_fed_step_in_batches_and_ends_with_the_message_of_its_card() {
            let fed = running(&plan(vec![insert_step(2500, None)]), ok_reply(), None).await;
            assert_eq!(fed.result, IntentResult::Done);
            assert_eq!(sent_documents(&fed.test), vec![1000, 1000, 500]);
            let totals = first_totals(&fed);
            assert_eq!(totals["ended"], "done");
            assert_eq!(
                totals["steps"],
                json!([{ "database": "shop", "collection": "orders", "read": 2500, "inserted": 2500,
                         "duplicates": 0, "failed": 0 }])
            );
            let texts: Vec<String> =
                fed.test.state().runner.notifications.iter().map(|each| each.text.clone()).collect();
            assert_eq!(texts, vec!["Imported 2500."]);
        }

        #[tokio::test]
        async fn counts_documents_refused_for_their_id_as_duplicates_and_the_others_as_failed_and_goes_on() {
            let calls = Arc::new(Mutex::new(0));
            let server: Server = Arc::new(move |_request, _cancel| {
                let mut count = calls.lock().unwrap();
                *count += 1;
                let first = *count == 1;
                Box::pin(async move {
                    if first {
                        Err(Thrown::Error(json!({
                            "message": "E11000 duplicate key error",
                            "failedOperations": [0, 1, 2],
                            "failedCodes": [11000, 11000, 121],
                        })))
                    } else {
                        Ok(EngineReply::Mongo(json!({})))
                    }
                })
            });
            let fed = running(&plan(vec![insert_step(1500, None)]), server, None).await;
            assert_eq!(fed.result, IntentResult::Done);
            let step = &first_totals(&fed)["steps"][0];
            assert_eq!(step["read"], 1500);
            assert_eq!(step["inserted"], 1497);
            assert_eq!(step["duplicates"], 2);
            assert_eq!(step["failed"], 1);
            assert_eq!(step["firstError"], "E11000 duplicate key error");
            assert_eq!(step["firstOtherError"], "E11000 duplicate key error");
        }

        #[tokio::test]
        async fn stops_between_two_batches_when_cancel_is_pressed_never_in_the_middle_of_one() {
            let holder: Arc<OnceLock<Weak<Runner>>> = Arc::new(OnceLock::new());
            let seen = Arc::clone(&holder);
            let server: Server = Arc::new(move |_request, _cancel| {
                if let Some(runner) = seen.get().and_then(Weak::upgrade) {
                    runner.cancel_latest();
                }
                Box::pin(async { Ok(EngineReply::Mongo(json!({}))) })
            });
            let fed = running(&plan(vec![insert_step(3000, Some(3000))]), server, Some(holder)).await;
            assert_eq!(fed.result, IntentResult::Cancelled);
            assert_eq!(sent_documents(&fed.test), vec![1000]);
            let totals = first_totals(&fed);
            assert_eq!(totals["ended"], "cancelled");
            assert_eq!(totals["steps"][0]["read"], 1000);
            assert_eq!(totals["steps"][0]["inserted"], 1000);
        }

        #[tokio::test]
        async fn stops_the_plan_at_a_batch_that_fails_whole_with_what_was_counted_before_it() {
            let calls = Arc::new(Mutex::new(0));
            let server: Server = Arc::new(move |_request, _cancel| {
                let mut count = calls.lock().unwrap();
                *count += 1;
                let second = *count == 2;
                Box::pin(async move {
                    if second { Err(Thrown::message("not primary")) } else { Ok(EngineReply::Mongo(json!({}))) }
                })
            });
            let fed = running(&plan(vec![insert_step(2500, None)]), server, None).await;
            assert!(matches!(fed.result, IntentResult::Failed { .. }));
            let totals = first_totals(&fed);
            assert_eq!(totals["ended"], "failed");
            assert_eq!(totals["error"], "not primary");
            assert_eq!(totals["steps"][0]["read"], 1000);
        }

        #[test]
        fn crosses_as_the_typescript_writes_a_fed_step_with_its_feed_at_the_level_of_the_step() {
            let step = insert_step(1, Some(1));
            let json = to_json(&step);
            assert_eq!(json["kind"], "engine");
            assert_eq!(json["feed"]["kind"], "documents");
            assert_eq!(json["batches"], json!({ "documents": 1000 }));
            assert_eq!(json["work"]["title"], "Importing into shop.orders");
            let back: Step = serde_json::from_value(json).unwrap();
            assert_eq!(back, step);
            let plain: Step = serde_json::from_value(to_json(&Step::Engine(crate::testing::del_step("a")))).unwrap();
            assert!(!datardo_shared::feed::is_fed_step(&plain));
        }

        #[test]
        fn runs_the_fed_steps_of_one_archive_together_and_a_step_of_another_feed_alone() {
            let documents = DocumentsFeed::Documents { documents: vec![json!({ "_id": 1 })] };
            let steps = vec![
                archive("orders", "D:\\b\\shop.agz"),
                archive("users", "D:\\b\\shop.agz"),
                archive("logs", "D:\\b\\other.agz"),
                Step::Engine(fed_insert_step("orders", "insertMany", json!({ "ordered": false }), documents, None)),
            ];
            assert_eq!(fed_group(&steps, 0), vec![0, 1]);
            assert_eq!(fed_group(&steps, 2), vec![2]);
            assert_eq!(fed_group(&steps, 3), vec![3]);
        }

        #[test]
        fn writes_a_batch_of_a_bulk_write_as_replace_one_with_upsert_by_id_insert_one_without_one() {
            let feed = DocumentsFeed::Documents { documents: vec![] };
            let step = fed_insert_step("orders", "bulkWrite", json!({ "ordered": false }), feed, None);
            let request = batch_request(&step, &[json!({ "_id": 1, "a": 1 }), json!({ "a": 2 })]).unwrap();
            assert_eq!(
                Json::Array(request.arguments),
                json!([
                    [
                        { "replaceOne": { "filter": { "_id": 1 }, "replacement": { "_id": 1, "a": 1 }, "upsert": true } },
                        { "insertOne": { "document": { "a": 2 } } }
                    ],
                    { "ordered": false }
                ])
            );
            assert_eq!(step.connection, ConnectionId::from("local"));
        }
    }
}
