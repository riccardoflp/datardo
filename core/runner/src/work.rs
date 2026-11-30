//! Work in progress (`runner.progress`): a read or a plan that runs longer than 400 ms becomes an item of the list,
//! with what cancels it (`runner.cancel`). One that ends sooner never shows; one that failed stays until dismissed.
//! Ported from `src/runner/work.ts`.

use crate::ports::{CancellationToken, Clock, Progress, StateHolder};
use datardo_shared::ids::{ConnectionId, FeatureId, WorkId};
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{RunnerEvent, Work, WorkChange};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::task::JoinHandle;

/// Work shows as in progress after 400 ms (Datardo's choice).
pub const SHOW_AFTER_MS: u64 = 400;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a piece of work is when it starts.
#[derive(Clone, Debug)]
pub struct WorkStart {
    /// The feature it runs.
    pub feature: FeatureId,
    /// Its title.
    pub title: String,
    /// The connection it works on.
    pub connection: Option<ConnectionId>,
    /// What else cancels it: the token of the intent, when there is one.
    pub cancel: Option<CancellationToken>,
}

impl WorkStart {
    /// The work of a feature, with its title.
    #[must_use]
    pub fn new(feature: FeatureId, title: impl Into<String>) -> Self {
        Self { feature, title: title.into(), connection: None, cancel: None }
    }
}

/// The item as it is now, and what has happened to it.
struct Item {
    work: Work,
    shown: bool,
    ended: bool,
    timer: Option<JoinHandle<()>>,
}

/// One read or plan being run, and what cancels it.
pub struct RunningWork {
    id: WorkId,
    token: CancellationToken,
    item: Mutex<Item>,
    state: Arc<dyn StateHolder>,
    running: Arc<Mutex<Vec<Arc<RunningWork>>>>,
}

/// What `change` sets in an item: what the change gives, the rest as it was.
fn changed(work: &Work, change: &WorkChange) -> Work {
    let change = change.clone();
    let work = work.clone();
    Work {
        id: change.id.unwrap_or(work.id),
        feature: change.feature.unwrap_or(work.feature),
        title: change.title.unwrap_or(work.title),
        started: change.started.unwrap_or(work.started),
        connection: change.connection.or(work.connection),
        done: change.done.or(work.done),
        total: change.total.or(work.total),
        unit: change.unit.or(work.unit),
        detail: change.detail.or(work.detail),
        cannot_cancel: change.cannot_cancel.or(work.cannot_cancel),
        cancelled: change.cancelled.or(work.cancelled),
        error: change.error.or(work.error),
    }
}

impl RunningWork {
    /// Its identifier.
    #[must_use]
    pub fn id(&self) -> &WorkId {
        &self.id
    }

    /// What is cancelled when it is.
    #[must_use]
    pub fn token(&self) -> &CancellationToken {
        &self.token
    }

    /// Whether it was cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// The feature it runs.
    #[must_use]
    pub fn feature(&self) -> FeatureId {
        lock(&self.item).work.feature.clone()
    }

    /// Why it cannot be cancelled, when it cannot.
    #[must_use]
    pub fn cannot_cancel(&self) -> Option<String> {
        lock(&self.item).work.cannot_cancel.clone()
    }

    /// The item as it is now.
    #[must_use]
    pub fn item(&self) -> Work {
        lock(&self.item).work.clone()
    }

    /// Changes what the item says: its title, its progress, why it cannot be cancelled.
    pub fn change(&self, change: WorkChange) {
        let shown = {
            let mut item = lock(&self.item);
            item.work = changed(&item.work, &change);
            item.shown
        };
        if shown {
            self.state.dispatch(AppEvent::Runner(RunnerEvent::WorkChanged { id: self.id.clone(), work: change }));
        }
    }

    /// What a step says of how far it is, made into changes of this item.
    #[must_use]
    pub fn progress(self: &Arc<Self>) -> Progress {
        let work = Arc::clone(self);
        Arc::new(move |change| work.change(change))
    }

    /// Cancels it: the token is cancelled and the item says *Cancelled*. False when it cannot be cancelled.
    pub fn cancel(&self) -> bool {
        {
            let item = lock(&self.item);
            if item.ended || item.work.cannot_cancel.is_some() {
                return false;
            }
        }
        self.change(WorkChange { cancelled: Some(true), ..WorkChange::default() });
        self.token.cancel();
        true
    }

    /// It ended: it leaves the list, or stays with its error until dismissed when it failed.
    pub fn end(&self, error: Option<String>) {
        let (shown, cancelled) = {
            let mut item = lock(&self.item);
            if item.ended {
                return;
            }
            item.ended = true;
            if let Some(timer) = item.timer.take() {
                timer.abort();
            }
            (item.shown, item.work.cancelled == Some(true))
        };
        lock(&self.running).retain(|work| work.id != self.id);
        if !shown {
            return;
        }
        match error {
            Some(error) if !cancelled => self.change(WorkChange { error: Some(error), ..WorkChange::default() }),
            _ => self.state.dispatch(AppEvent::Runner(RunnerEvent::WorkEnded { id: self.id.clone() })),
        }
    }

    fn show(&self) {
        let work = {
            let mut item = lock(&self.item);
            if item.ended || item.shown {
                return;
            }
            item.shown = true;
            item.work.clone()
        };
        self.state.dispatch(AppEvent::Runner(RunnerEvent::WorkStarted { work }));
    }
}

/// Ends its work when it is dropped, if nothing ended it before: a future of the runner that is dropped (its caller
/// stopped waiting) leaves no item behind, as the `finally` of the TypeScript did.
pub struct EndOnDrop(pub Arc<RunningWork>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.end(None);
    }
}

/// The work running now, by identifier.
pub struct WorkRegistry {
    next: Mutex<u64>,
    running: Arc<Mutex<Vec<Arc<RunningWork>>>>,
    state: Arc<dyn StateHolder>,
    clock: Arc<dyn Clock>,
}

impl WorkRegistry {
    /// Keeps the work of the runner given this state and clock.
    #[must_use]
    pub fn new(state: Arc<dyn StateHolder>, clock: Arc<dyn Clock>) -> Self {
        Self { next: Mutex::new(1), running: Arc::new(Mutex::new(Vec::new())), state, clock }
    }

    /// Starts a piece of work; it shows after 400 ms if it has not ended.
    #[must_use]
    pub fn begin(&self, start: WorkStart) -> Arc<RunningWork> {
        let id = {
            let mut next = lock(&self.next);
            let id = WorkId::from(format!("work-{next}"));
            *next += 1;
            id
        };
        // What cancels the intent cancels the work; cancelling the work leaves the intent's token as it is.
        let token = start.cancel.as_ref().map_or_else(CancellationToken::new, CancellationToken::child_token);
        let work = Work {
            id: id.clone(),
            feature: start.feature,
            title: start.title,
            started: self.clock.now(),
            connection: start.connection,
            done: None,
            total: None,
            unit: None,
            detail: None,
            cannot_cancel: None,
            cancelled: None,
            error: None,
        };
        let running = Arc::new(RunningWork {
            id,
            token,
            item: Mutex::new(Item { work, shown: false, ended: false, timer: None }),
            state: Arc::clone(&self.state),
            running: Arc::clone(&self.running),
        });
        lock(&self.running).push(Arc::clone(&running));
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let shown = Arc::clone(&running);
            let timer = runtime.spawn(async move {
                tokio::time::sleep(Duration::from_millis(SHOW_AFTER_MS)).await;
                shown.show();
            });
            lock(&running.item).timer = Some(timer);
        }
        running
    }

    /// The work with this identifier, while it runs.
    #[must_use]
    pub fn get(&self, id: &WorkId) -> Option<Arc<RunningWork>> {
        lock(&self.running).iter().find(|work| &work.id == id).cloned()
    }

    /// The work started last, for the command `runner.cancel`.
    #[must_use]
    pub fn latest(&self) -> Option<Arc<RunningWork>> {
        lock(&self.running).last().cloned()
    }
}

/// The parts of `test/unit/runner/work.test.ts` the runner does; what the window draws of them stays in TypeScript.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::{AppAction, EngineReply};
    use crate::runtime::Runner;
    use crate::start::StartOptions;
    use crate::testing::{
        Options, Server, del_step, harness, intent, json_of, key_of, plan_feature, plan_intent, plan_of, settle,
    };
    use crate::thrown::Thrown;
    use datardo_features::runner::text::ALREADY_SENT;
    use datardo_shared::bridge::{Intent, IntentResult};
    use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command};
    use datardo_shared::feature::{
        AppStep, Context, Danger, Decided, Plan, ReadFeature, ReadRequest, ReadStart, Reply, RunnableFeature, Step,
    };
    use datardo_shared::json::Json;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use tokio::sync::Notify;

    fn slow_request(_context: &Context, _args: &Json) -> Decided<ReadStart> {
        Ok(ReadStart::Request(ReadRequest::Engine {
            requests: vec![ConnectionRequest {
                connection: ConnectionId::from("local"),
                request: EngineRequest::Redis(redis_command(0, &["DBSIZE"])),
            }],
            failed_requests: None,
        }))
    }

    fn first_reply(replies: &[Reply], _args: &Json) -> Decided<Json> {
        Ok(replies.first().map_or(Json::Null, Reply::to_json))
    }

    const SLOW_READ: RunnableFeature =
        RunnableFeature::Read(ReadFeature { id: "test.read", request: slow_request, parse: first_reply, after: None });

    /// A server that answers once told to, with this number.
    fn waiting_server() -> (Server, Arc<Mutex<Option<f64>>>, Arc<Notify>) {
        let answer = Arc::new(Mutex::new(None));
        let told = Arc::new(Notify::new());
        let (value, notified) = (Arc::clone(&answer), Arc::clone(&told));
        let server: Server = Arc::new(move |_request, _cancel| {
            let (value, notified) = (Arc::clone(&value), Arc::clone(&notified));
            Box::pin(async move {
                notified.notified().await;
                let number = value.lock().unwrap_or_else(PoisonError::into_inner).unwrap_or(0.0);
                Ok(EngineReply::Redis(RedisReply::Number(number)))
            })
        });
        (server, answer, told)
    }

    mod runner_progress {
        use super::*;

        #[tokio::test(start_paused = true)]
        async fn makes_a_read_that_runs_longer_than_400_ms_an_item_of_work_in_progress() {
            let (server, answer, told) = waiting_server();
            let test = harness(Options { features: vec![SLOW_READ], server: Some(server), ..Options::default() });
            let reading = tokio::spawn(test.runner.start(intent("test.read"), StartOptions::default()));
            settle().await;
            tokio::time::advance(Duration::from_millis(SHOW_AFTER_MS)).await;
            settle().await;
            assert_eq!(test.state().runner.work.len(), 1);
            *answer.lock().unwrap() = Some(12.0);
            told.notify_one();
            assert_eq!(reading.await.unwrap(), IntentResult::Read { result: json!(12) });
            assert!(test.state().runner.work.is_empty());
        }
    }

    fn three() -> Plan {
        plan_of("Delete three keys", vec![del_step("a"), del_step("b"), del_step("c")], Danger::None)
    }

    mod runner_cancel {
        use super::*;

        #[tokio::test]
        async fn stops_waiting_for_a_read_at_once() {
            let (server, _answer, _told) = waiting_server();
            let test = harness(Options { features: vec![SLOW_READ], server: Some(server), ..Options::default() });
            let reading = tokio::spawn(test.runner.start(intent("test.read"), StartOptions::default()));
            settle().await;
            assert!(test.runner.cancel_latest());
            assert_eq!(reading.await.unwrap(), IntentResult::Cancelled);
        }

        fn read_as(read: &str) -> StartOptions {
            StartOptions {
                read: crate::continuing::ReadHandle { read: Some(read.to_owned()), resume: false },
                ..StartOptions::default()
            }
        }

        #[tokio::test]
        async fn stops_a_read_started_with_an_identifier_by_that_identifier_and_by_a_newer_read_of_it_alone() {
            let (server, _answer, _told) = waiting_server();
            let test = harness(Options { features: vec![SLOW_READ], server: Some(server), ..Options::default() });
            let schema = tokio::spawn(test.runner.start(intent("test.read"), read_as("t-1:schema")));
            let chart = tokio::spawn(test.runner.start(intent("test.read"), read_as("t-1:chart")));
            settle().await;
            // The Schema section's Cancel stops its sample, and leaves the chart of the same tab running.
            test.runner.reads().stop("t-1:schema", false);
            assert_eq!(schema.await.unwrap(), IntentResult::Cancelled);
            assert!(!chart.is_finished());
            // A newer draw stops the older one.
            let newer = tokio::spawn(test.runner.start(intent("test.read"), read_as("t-1:chart")));
            assert_eq!(chart.await.unwrap(), IntentResult::Cancelled);
            test.runner.reads().stop("t-1:chart", false);
            assert_eq!(newer.await.unwrap(), IntentResult::Cancelled);
            assert!(!test.runner.reads().has("t-1:schema") && !test.runner.reads().has("t-1:chart"));
        }

        #[tokio::test]
        async fn stops_a_plan_before_its_next_step_and_writes_how_far_it_went_in_the_log() {
            let holder: Arc<OnceLock<Arc<Runner>>> = Arc::new(OnceLock::new());
            let reach = Arc::clone(&holder);
            let server: Server = Arc::new(move |request, _cancel| {
                if key_of(&request) == "a"
                    && let Some(runner) = reach.get()
                {
                    runner.cancel_latest();
                }
                Box::pin(async { Ok(EngineReply::Redis(RedisReply::Number(1.0))) })
            });
            let test = harness(Options {
                features: vec![plan_feature("test.delete")],
                server: Some(server),
                ..Options::default()
            });
            holder.set(Arc::clone(&test.runner)).ok();
            let result = test.runner.start(plan_intent("test.delete", &three()), StartOptions::default()).await;
            assert_eq!(result, IntentResult::Cancelled);
            assert_eq!(test.sent_keys(), vec!["a"]);
            assert!(test.log().contains(&"[test.delete] cancelled: Stopped after step 1 of 3.".to_owned()));
        }

        #[tokio::test(start_paused = true)]
        async fn cancels_a_plan_of_one_app_step_while_it_runs_the_step_says_what_it_left_and_the_item_what_it_said() {
            let said: Arc<Mutex<Option<crate::ports::Progress>>> = Arc::new(Mutex::new(None));
            let kept = Arc::clone(&said);
            let copy: AppAction = Arc::new(move |_args, cancel, progress| {
                *kept.lock().unwrap() = progress;
                Box::pin(async move {
                    cancel.cancelled().await;
                    Err(Thrown::cancelled_saying("Download cancelled: nothing was written."))
                })
            });
            let plan = Plan {
                steps: vec![Step::App(AppStep {
                    text: "copy the file".into(),
                    on_failure: None,
                    group: None,
                    action: "test.copy".into(),
                    args: Json::Null,
                })],
                ..plan_of("Copy a file", vec![], Danger::None)
            };
            let test = harness(Options {
                features: vec![plan_feature("test.copy")],
                app_actions: HashMap::from([("test.copy".to_owned(), copy)]),
                ..Options::default()
            });
            let running = tokio::spawn(test.runner.start(plan_intent("test.copy", &plan), StartOptions::default()));
            settle().await;
            tokio::time::advance(Duration::from_millis(SHOW_AFTER_MS)).await;
            settle().await;
            let progress = said.lock().unwrap().clone().unwrap();
            progress(WorkChange { detail: Some("1.2 MB of 4.0 MB".into()), ..WorkChange::default() });
            let work = json_of(&test.state().runner.work[0]);
            assert_eq!(work["title"], "Copy a file");
            assert_eq!(work["detail"], "1.2 MB of 4.0 MB");
            assert!(work.get("cannotCancel").is_none());
            assert!(test.runner.cancel_latest());
            assert_eq!(running.await.unwrap(), IntentResult::Cancelled);
            let texts: Vec<String> = test.state().runner.notifications.iter().map(|each| each.text.clone()).collect();
            assert!(texts.contains(&"Download cancelled: nothing was written.".to_owned()));
        }

        #[tokio::test]
        async fn cannot_cancel_a_plan_of_one_step_that_has_been_sent_and_says_why() {
            let (server, answer, told) = waiting_server();
            let test = harness(Options {
                features: vec![plan_feature("test.delete")],
                server: Some(server),
                ..Options::default()
            });
            let plan = plan_of("Delete a key", vec![del_step("a")], Danger::None);
            let running = tokio::spawn(test.runner.start(plan_intent("test.delete", &plan), StartOptions::default()));
            settle().await;
            let item = test.runner.work().latest().unwrap();
            assert_eq!(item.cannot_cancel().as_deref(), Some(ALREADY_SENT));
            assert!(!test.runner.cancel(item.id()));
            *answer.lock().unwrap() = Some(1.0);
            told.notify_one();
            assert_eq!(running.await.unwrap(), IntentResult::Done);
        }
    }

    mod runner_log {
        use super::*;

        #[tokio::test]
        async fn opens_at_a_line_for_show_in_log_and_filtered_to_a_source_for_the_mcp_state() {
            let open = RunnableFeature::Operation(datardo_features::runner::log::OPEN);
            let test = harness(Options { features: vec![open], ..Options::default() });
            let at = |args: Json| Intent { args: Some(args), target: Target::App, ..intent("runner.log") };
            test.runner.start(at(json!({ "line": 42 })), StartOptions::default()).await;
            let opened = test.state().runner.opened.clone().unwrap();
            assert_eq!((opened.page.as_str(), opened.at.as_deref()), ("log", Some("line:42")));
            test.runner.start(at(json!({ "source": "MCP" })), StartOptions::default()).await;
            let opened = test.state().runner.opened.clone().unwrap();
            assert_eq!((opened.page.as_str(), opened.at.as_deref(), opened.times), ("log", Some("source:MCP"), 2));
            assert!(test.log().is_empty());
        }
    }
}
