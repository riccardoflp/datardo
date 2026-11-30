//! Ported from `src/runner/fed-record.ts`
//! Recording in the undo history the plans whose documents come from feeds (`undo.record`), which name what they
//! keep in two ways `undo.record` does not read before the steps:
//!
//! - `{ kind: 'replaced', … }`, a copy that replaces matching documents: before each batch, the documents with the
//!   batch's `_id`s are read as they are; when what is kept passes the limits of the undo history, the question of
//!   `undo.record` is asked once, before that batch, and the copy goes on without undo or stops there;
//! - `{ kind: 'per-collection', operations }`, a restore or a paste: one operation per collection, each keeping the
//!   `_id`s its step inserted, or, for an operation `{ kind: 'replaced', … }` (`transfer.paste` with **Replace
//!   matching**), the documents its step replaces, read as for a copy.
//!
//! A plan that keeps `{ kind: 'inserted' }` is recorded as any other, with the `_id`s its fed steps inserted.

use crate::decide::Hook;
use crate::fed::FedTally;
use crate::log::LogEntry;
use crate::ports::CancellationToken;
use crate::record::{RECORD_FEATURE, Recorded, Recording, base36, next_count, whole_time};
use crate::runtime::Runner;
use crate::steps::StepsOutcome;
use crate::thrown::Thrown;
use datardo_features::undo::plans::record_args::record_args_json;
use datardo_features::undo::reads::keep::{BeforeRead, KEEP_READ, before_read_of};
use datardo_features::undo::record::{RecordArgs, over_limit_reason, with_images, without_undo_question};
use datardo_features::undo::types::{Keeps, keeps_json, keeps_of, operation_id, undo_settings};
use datardo_shared::engine_request::EngineRequest;
use datardo_shared::feature::{After, Answers, Context, Danger, EngineStep, Outcome, Plan, Undo};
use datardo_shared::feed::{FedEnd, is_fed_step};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::atomic::AtomicU32;
use std::sync::{Mutex, MutexGuard, PoisonError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text_of(fields: &JsonObject, name: &str) -> String {
    fields.get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// How a plan with fed steps keeps what it changes, when the runner records it itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FedKeepsKind {
    /// A copy that replaces matching documents.
    Replaced,
    /// A restore that adds documents, one operation per collection.
    PerCollection,
}

/// What a plan keeps that the runner records itself: its kind and its fields; none for every other plan.
#[must_use]
pub fn fed_keeps(plan: &Plan) -> Option<(FedKeepsKind, &JsonObject)> {
    let Undo::Keeps { keeps } = &plan.undo else {
        return None;
    };
    let fields = keeps.as_object()?;
    match fields.get("kind").and_then(Json::as_str) {
        Some("replaced") => Some((FedKeepsKind::Replaced, fields)),
        Some("per-collection") => Some((FedKeepsKind::PerCollection, fields)),
        _ => None,
    }
}

/// The count of the operations the runner records itself.
static MADE: AtomicU32 = AtomicU32::new(0);

fn new_id(now: f64) -> String {
    format!("{}-f{}", base36(whole_time(now)), next_count(&MADE))
}

/// The button of a plan's confirmation; none for a plan not confirmed.
fn button_of(plan: &Plan) -> Option<String> {
    match &plan.danger {
        Danger::None => None,
        Danger::Confirm { button, .. } | Danger::Destructive { button, .. } => Some(button.clone()),
    }
}

impl Runner {
    /// A hook of `undo.record` on a collection, as the runner's own recording makes it.
    fn hook_on(&self, context: &Context, connection: &str, database: &str, collection: &str) -> Hook {
        Hook {
            context: Context {
                target: Target::Collection {
                    connection: ConnectionId::from(connection),
                    database: database.to_owned(),
                    collection: collection.to_owned(),
                },
                state: self.ports().state.get(),
                ..context.clone()
            },
            cancel: CancellationToken::new(),
            answered: None,
        }
    }
}

/// What a copy has read of what it replaces.
struct Images {
    read: BeforeRead,
    ids: Vec<Json>,
    stopped: Option<String>,
}

/// The documents a copy replaces, read before each batch while the undo history keeps them; `stopped` once they
/// passed its limits and the user chose to go on without undo.
pub struct ReplacedImages {
    context: Context,
    /// The collection, `<database>.<collection>`, whose steps it reads for; none for every fed step of the plan.
    on: Option<String>,
    keeps: JsonObject,
    button: String,
    images: Mutex<Images>,
}

impl ReplacedImages {
    /// Kept for the plan's write, in its collection.
    #[must_use]
    pub fn new(context: Context, keeps: JsonObject, button: String) -> Self {
        let images = Images { read: BeforeRead::Documents { docs: vec![] }, ids: vec![], stopped: None };
        Self { context, on: None, keeps, button, images: Mutex::new(images) }
    }

    /// Kept for one collection of a plan that writes several, `<database>.<collection>`.
    #[must_use]
    pub fn on(self, namespace: String) -> Self {
        Self { on: Some(namespace), ..self }
    }

    /// Whether it reads for a fed step.
    #[must_use]
    pub fn reads_for(&self, step: &EngineStep) -> bool {
        self.on.as_ref().is_none_or(|on| *on == namespace_of(step))
    }

    /// Why it stopped keeping, once it did.
    #[must_use]
    pub fn stopped(&self) -> Option<String> {
        lock(&self.images).stopped.clone()
    }

    fn args(&self, ids: Vec<Json>) -> RecordArgs {
        #[allow(clippy::cast_precision_loss)]
        let count = ids.len() as f64;
        let keeps = Keeps::Ids {
            database: text_of(&self.keeps, "database"),
            collection: text_of(&self.keeps, "collection"),
            ids,
        };
        RecordArgs {
            title: text_of(&self.keeps, "title"),
            keeps,
            count,
            action: Some(self.button.clone()),
            undo_of: None,
            id: None,
        }
    }

    /// Before a batch: reads what it replaces, and asks when that passes the limits; closing the question cancels.
    ///
    /// # Errors
    /// The read that failed, a setting that is not declared, or the cancel when the question is closed.
    pub async fn before_batch(&self, runner: &Runner, step: &EngineStep, documents: &[Json]) -> Result<(), Thrown> {
        let (kept, kept_ids) = {
            let images = lock(&self.images);
            if images.stopped.is_some() {
                return Ok(());
            }
            (images.read.clone(), images.ids.clone())
        };
        let ids: Vec<Json> = documents.iter().filter_map(|document| document.get("_id").cloned()).collect();
        let (database, collection) = match &step.request {
            EngineRequest::Mongodb(request) => {
                (request.database.clone(), request.collection.clone().unwrap_or_default())
            }
            EngineRequest::Redis(_) => (String::new(), String::new()),
        };
        let keeps = Keeps::Ids { database, collection, ids: ids.clone() };
        let reply = match runner.ports().app_actions.get(KEEP_READ) {
            None => Json::Null,
            Some(action) => {
                let args = json!({
                    "phase": "before",
                    "connection": step.connection,
                    "keeps": keeps_json(&keeps),
                    "limit": ids.len() + 1,
                });
                action(args, CancellationToken::new(), None).await?
            }
        };
        let batch = before_read_of(&reply).unwrap_or(BeforeRead::Failed { error: String::new() });
        let read = match batch {
            failed @ BeforeRead::Failed { .. } => failed,
            batch => with_images(kept, batch),
        };
        let settings = undo_settings(&runner.ports().state.get().settings)?;
        let reason = over_limit_reason(&read, &settings);
        if let BeforeRead::Failed { error } = &read {
            return self.stop(runner, &read, kept_ids, None, error.clone()).await;
        }
        if let Some(reason) = reason {
            return self.stop(runner, &read, kept_ids, Some(&reason), reason.clone()).await;
        }
        let mut images = lock(&self.images);
        images.read = read;
        images.ids.extend(ids);
        Ok(())
    }

    /// Asks whether to go on without undo; closed, the copy is cancelled, answered, it stops keeping.
    async fn stop(
        &self,
        runner: &Runner,
        read: &BeforeRead,
        ids: Vec<Json>,
        reason: Option<&str>,
        stopped: String,
    ) -> Result<(), Thrown> {
        if let Outcome::Ask { question } = without_undo_question(&self.args(ids), read, reason)
            && runner.ports().dialogs.ask(&RECORD_FEATURE.into(), question).await.is_none()
        {
            return Err(Thrown::cancelled());
        }
        lock(&self.images).stopped = Some(stopped);
        Ok(())
    }

    /// Saves the operation, once the steps ran; nothing when it stopped keeping.
    async fn record(&self, runner: &Runner) -> Option<Recorded> {
        let (read, ids) = {
            let images = lock(&self.images);
            if images.stopped.is_some() || images.ids.is_empty() {
                return None;
            }
            (images.read.clone(), images.ids.clone())
        };
        let args = RecordArgs { id: Some(operation_id(&new_id(runner.now()))), ..self.args(ids) };
        let (database, collection) = match &args.keeps {
            Keeps::Ids { database, collection, .. } => (database.clone(), collection.clone()),
            _ => (String::new(), String::new()),
        };
        let hook = runner.hook_on(&self.context, &text_of(&self.keeps, "connection"), &database, &collection);
        let mut answers = Answers::new();
        answers.insert("args".to_owned(), record_args_json(&args));
        answers.insert("before".to_owned(), to_json(&read));
        let recording = Recording::On { hook: Box::new(hook), answers };
        Some(runner.record_after(&recording, vec![], vec![]).await)
    }
}

/// The collection of a fed step, as `<database>.<collection>`.
fn namespace_of(step: &EngineStep) -> String {
    match &step.request {
        EngineRequest::Mongodb(request) => {
            format!("{}.{}", request.database, request.collection.as_deref().unwrap_or_default())
        }
        EngineRequest::Redis(_) => ".".to_owned(),
    }
}

/// The `<database>.<collection>` of what an operation keeps; none for keys or images.
fn kept_namespace(keeps: &Keeps) -> Option<String> {
    match keeps {
        Keeps::Filter { database, collection, .. }
        | Keeps::Ids { database, collection, .. }
        | Keeps::Inserted { database, collection, .. } => Some(format!("{database}.{collection}")),
        Keeps::Keys { .. } | Keeps::Images { .. } => None,
    }
}

/// What the runner keeps while a plan with fed steps runs: what counts it, and what reads what it replaces.
pub struct FedRun {
    /// What counts it.
    pub tally: FedTally,
    /// What reads what a copy replaces, when the undo history keeps it: one for a copy, one per collection written
    /// with **Replace matching** for a paste.
    pub replaced: Vec<ReplacedImages>,
}

/// What reads, for a fed step, what it replaces; none when nothing is kept of it.
#[must_use]
pub fn replaced_for<'a>(replaced: &'a [ReplacedImages], step: &EngineStep) -> Option<&'a ReplacedImages> {
    replaced.iter().find(|each| each.reads_for(step))
}

/// For a plan recorded per collection, what reads what its operations of the kind `replaced` replace.
fn replaced_per_collection(context: &Context, plan: &Plan, fields: &JsonObject) -> Vec<ReplacedImages> {
    let operations = fields.get("operations").and_then(Json::as_array).cloned().unwrap_or_default();
    operations
        .iter()
        .filter_map(Json::as_object)
        .filter(|operation| operation.get("kind").and_then(Json::as_str) == Some("replaced"))
        .map(|operation| {
            let namespace = format!("{}.{}", text_of(operation, "database"), text_of(operation, "collection"));
            ReplacedImages::new(context.clone(), operation.clone(), button_of(plan).unwrap_or_default()).on(namespace)
        })
        .collect()
}

impl Runner {
    /// The fed run of a plan; none for a plan without fed steps.
    ///
    /// # Errors
    /// A `datardo.undo` setting that is not declared.
    pub fn fed_run_of(&self, plan: &Plan, context: &Context) -> Result<Option<FedRun>, Thrown> {
        // A plan of groups is counted too (`transfer.paste`, `transfer.move`), for the groups that failed.
        if !plan.steps.iter().any(|step| is_fed_step(step) || step.group().is_some()) {
            return Ok(None);
        }
        let tally = FedTally::new(self.now());
        let recording = undo_settings(&self.ports().state.get().settings)?.enabled;
        let replaced = match fed_keeps(plan) {
            Some((FedKeepsKind::Replaced, fields)) if recording => {
                vec![ReplacedImages::new(context.clone(), fields.clone(), button_of(plan).unwrap_or_default())]
            }
            Some((FedKeepsKind::PerCollection, fields)) if recording => replaced_per_collection(context, plan, fields),
            _ => vec![],
        };
        Ok(Some(FedRun { tally, replaced }))
    }

    /// A restore that adds documents: one operation per collection, each with the `_id`s its step inserted; a
    /// collection whose step inserted nothing records nothing.
    async fn record_per_collection(
        &self,
        context: &Context,
        plan: &Plan,
        tally: &FedTally,
    ) -> Result<Vec<Recorded>, Thrown> {
        let operations = fed_keeps(plan).and_then(|(_, fields)| fields.get("operations")).and_then(Json::as_array);
        let kept = operations.cloned().unwrap_or_default();
        let most = undo_settings(&self.ports().state.get().settings)?.max_documents_per_operation;
        let mut recorded = Vec::new();
        for (index, step) in plan.steps.iter().enumerate() {
            let Some((step, _)) = datardo_shared::feed::fed_step(step) else {
                continue;
            };
            let namespace = namespace_of(step);
            let operation = kept
                .iter()
                .find(|each| keeps_of(each).and_then(|keeps| kept_namespace(&keeps)).as_ref() == Some(&namespace));
            let ids = tally.inserted_ids_of(index);
            // A collection of more documents than an operation keeps is not recorded, and nothing is asked about it.
            #[allow(clippy::cast_precision_loss)]
            let too_many = ids.len() as f64 > most;
            let Some(operation) = operation else {
                continue;
            };
            let Some(Keeps::Inserted { database, collection, .. }) = keeps_of(operation) else {
                continue;
            };
            if ids.is_empty() || too_many {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let count = ids.len() as f64;
            let args = RecordArgs {
                title: operation.get("title").and_then(Json::as_str).unwrap_or_default().to_owned(),
                keeps: Keeps::Inserted { database: database.clone(), collection: collection.clone(), ids },
                count,
                id: Some(operation_id(&new_id(self.now()))),
                action: button_of(plan),
                undo_of: None,
            };
            let hook = self.hook_on(context, step.connection.as_str(), &database, &collection);
            let mut answers = Answers::new();
            answers.insert("args".to_owned(), record_args_json(&args));
            let recording = Recording::On { hook: Box::new(hook), answers };
            recorded.push(self.record_after(&recording, vec![], vec![]).await);
        }
        Ok(recorded)
    }

    /// Records what the runner records itself of a fed run, once its steps ran.
    pub async fn record_fed_run(&self, context: &Context, plan: &Plan, fed: Option<&FedRun>) -> Vec<Recorded> {
        let Some(fed) = fed else {
            return vec![];
        };
        let mut replaced = Vec::new();
        for each in &fed.replaced {
            replaced.extend(each.record(self).await);
        }
        if !matches!(fed_keeps(plan), Some((FedKeepsKind::PerCollection, _))) {
            return replaced;
        }
        match self.record_per_collection(context, plan, &fed.tally).await {
            Ok(recorded) => recorded.into_iter().chain(replaced).collect(),
            Err(error) => {
                // record_after warns of its own failures; anything else is written in the Log, and the write stays
                // done (R4.5).
                self.log(vec![LogEntry::new(RECORD_FEATURE, LogKind::Error, format!("failed: {}", error.text()))]);
                replaced
            }
        }
    }

    /// The message that ends a fed run, from its feature's card; none when the core gives none.
    #[must_use]
    pub fn fed_summary_of(
        &self,
        context: &Context,
        plan: &Plan,
        fed: Option<&FedRun>,
        outcome: &StepsOutcome,
        recorded: u64,
    ) -> Option<Vec<After>> {
        let (Some(fed), Some(summary)) = (fed, &self.ports().fed_summary) else {
            return None;
        };
        let failed = outcome.failed.as_ref();
        let ended = if outcome.cancelled_after.is_some() {
            FedEnd::Cancelled
        } else if failed.is_none() {
            FedEnd::Done
        } else {
            FedEnd::Failed
        };
        let error = failed.map(|failed| failed.failure.thrown().text());
        let not = fed.replaced.iter().find_map(ReplacedImages::stopped);
        let mut totals = fed.tally.totals(self.now(), ended, error, recorded, not);
        totals.failed_groups.clone_from(&outcome.failed_groups);
        summary(context, plan, &totals)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "what a test does not expect fails it")]

    use super::*;
    use datardo_shared::engine_request::MongoRequest;
    use datardo_shared::feature::{Platform, StartedBy};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::state::initial_state;
    use std::sync::Arc;

    fn context() -> Context {
        Context {
            feature: FeatureId::from("transfer.paste"),
            now: 0.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(initial_state()),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    fn step_on(collection: &str) -> EngineStep {
        EngineStep {
            text: format!("db.{collection}.bulkWrite(…)"),
            on_failure: None,
            group: None,
            connection: ConnectionId::from("c-staging"),
            request: EngineRequest::Mongodb(MongoRequest {
                database: "crm".to_owned(),
                collection: Some(collection.to_owned()),
                method: "bulkWrite".to_owned(),
                arguments: vec![],
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
            writes: true,
            fed: None,
        }
    }

    mod transfer_paste {
        use super::*;

        #[test]
        fn a_collection_pasted_with_replace_matching_reads_what_its_own_steps_replace_and_no_other() {
            let operation = |kind: &str, collection: &str| {
                json!({ "kind": kind, "connection": "c-staging", "database": "crm", "collection": collection,
                    "title": format!("Paste Local › shop.{collection}") })
            };
            let plan = Plan {
                title: "Paste".to_owned(),
                steps: vec![],
                danger: Danger::Confirm { text: String::new(), button: "Paste".to_owned() },
                touches: None,
                undo: Undo::Keeps {
                    keeps: json!({ "kind": "per-collection", "operations": [
                        operation("replaced", "orders"), operation("inserted", "people"),
                    ] }),
                },
                publishes: true,
                after: vec![],
            };
            let (kind, fields) = fed_keeps(&plan).unwrap();
            assert_eq!(kind, FedKeepsKind::PerCollection);
            let replaced = replaced_per_collection(&context(), &plan, fields);
            assert_eq!(replaced.len(), 1);
            assert!(replaced_for(&replaced, &step_on("orders")).is_some());
            assert!(replaced_for(&replaced, &step_on("people")).is_none());
            assert_eq!(replaced[0].args(vec![json!(1)]).title, "Paste Local › shop.orders");
        }

        #[test]
        fn a_copy_that_replaces_reads_for_every_fed_step_of_its_plan() {
            let images = ReplacedImages::new(context(), JsonObject::new(), "Copy".to_owned());
            assert!(images.reads_for(&step_on("orders")));
            assert!(images.reads_for(&step_on("people")));
        }
    }
}
