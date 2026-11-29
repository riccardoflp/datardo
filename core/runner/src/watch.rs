//! Ported from `src/runner/watch.ts`
//! What watches the steps of a plan while they run: how each ended, for the `_id`s of the inserts that failed, which
//! the undo history does not keep (`undo.kept`), and the writes to publish for redis-oplog (`oplog.publish`).

use crate::ports::PortFuture;
use crate::publish::Publishing;
use crate::steps::{StepEnded, StepObserver};
use datardo_features::undo::plans::record_args::{InsertOutcome, failed_insert_ids, generated_insert_ids};
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{EngineStep, Plan, Step};
use datardo_shared::json::Json;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn insert_outcome(ended: Option<&StepEnded>) -> InsertOutcome {
    match ended {
        None => InsertOutcome::NotRun,
        Some(StepEnded::Done(_)) => InsertOutcome::Done,
        Some(StepEnded::Failed(error)) => InsertOutcome::Failed {
            failed_operations: error
                .failed_operations()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|each| usize::try_from(each).ok())
                .collect(),
        },
    }
}

/// The observer of a plan's steps.
pub struct PlanWatch<'a> {
    ended: Mutex<HashMap<usize, StepEnded>>,
    publishing: Option<&'a Publishing<'a>>,
}

impl<'a> PlanWatch<'a> {
    /// Watches for the undo history, and for redis-oplog when the plan publishes.
    #[must_use]
    pub fn new(publishing: Option<&'a Publishing<'a>>) -> Self {
        Self { ended: Mutex::new(HashMap::new()), publishing }
    }

    /// The `_id`s of the documents the plan's inserts did not insert: failed, or never sent.
    #[must_use]
    pub fn failed_ids(&self, plan: &Plan) -> Vec<Json> {
        let ended = lock(&self.ended);
        plan.steps
            .iter()
            .enumerate()
            .flat_map(|(index, step)| failed_insert_ids(step, &insert_outcome(ended.get(&index))))
            .collect()
    }

    /// The `_id`s the plan's inserts gave to the documents that had none, from their replies.
    #[must_use]
    pub fn inserted_ids(&self, plan: &Plan) -> Vec<Json> {
        let ended = lock(&self.ended);
        plan.steps
            .iter()
            .enumerate()
            .flat_map(|(index, step)| match ended.get(&index) {
                Some(StepEnded::Done(reply)) => generated_insert_ids(step, reply),
                _ => vec![],
            })
            .collect()
    }
}

impl StepObserver for PlanWatch<'_> {
    /// Before a step: the reads of redis-oplog.
    fn before<'b>(&'b self, step: &'b Step, index: usize) -> PortFuture<'b, ()> {
        Box::pin(async move {
            if let Some(publishing) = self.publishing {
                publishing.before_step(step, index).await;
            }
        })
    }

    /// After a step: how it ended, and what it did for redis-oplog.
    fn after<'b>(&'b self, step: &'b Step, index: usize, ended: &'b StepEnded) -> PortFuture<'b, ()> {
        lock(&self.ended).insert(index, ended.clone());
        Box::pin(async move {
            if let Some(publishing) = self.publishing {
                publishing.after_step(step, index, ended).await;
            }
        })
    }

    fn before_batch<'b>(&'b self, step: &'b EngineStep, request: &'b MongoRequest) -> PortFuture<'b, ()> {
        Box::pin(async move {
            if let Some(publishing) = self.publishing {
                publishing.before_batch(step, request).await;
            }
        })
    }

    fn after_batch<'b>(
        &'b self,
        step: &'b EngineStep,
        request: &'b MongoRequest,
        inserted: &'b [Json],
    ) -> PortFuture<'b, ()> {
        Box::pin(async move {
            if let Some(publishing) = self.publishing {
                publishing.after_batch(step, request, inserted).await;
            }
        })
    }
}

/// The observer of a plan's steps and the tally of its fed steps, one after the other.
pub struct Both<'a>(pub &'a dyn StepObserver, pub &'a dyn StepObserver);

impl StepObserver for Both<'_> {
    fn before<'b>(&'b self, step: &'b Step, index: usize) -> PortFuture<'b, ()> {
        Box::pin(async move {
            self.0.before(step, index).await;
            self.1.before(step, index).await;
        })
    }

    fn after<'b>(&'b self, step: &'b Step, index: usize, ended: &'b StepEnded) -> PortFuture<'b, ()> {
        Box::pin(async move {
            self.0.after(step, index, ended).await;
            self.1.after(step, index, ended).await;
        })
    }

    fn before_batch<'b>(&'b self, step: &'b EngineStep, request: &'b MongoRequest) -> PortFuture<'b, ()> {
        Box::pin(async move {
            self.0.before_batch(step, request).await;
            self.1.before_batch(step, request).await;
        })
    }

    fn after_batch<'b>(
        &'b self,
        step: &'b EngineStep,
        request: &'b MongoRequest,
        inserted: &'b [Json],
    ) -> PortFuture<'b, ()> {
        Box::pin(async move {
            self.0.after_batch(step, request, inserted).await;
            self.1.after_batch(step, request, inserted).await;
        })
    }
}
