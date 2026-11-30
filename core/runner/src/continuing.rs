//! Continuing reads (D84): a Read whose page takes several calls (a scan's cursor, the next page of a value), which the
//! runner carries from call to call. Each call's result, what is new since the call before, goes to the window as it
//! comes, under the identifier the window gave the read; what the next call needs stays in its arguments. A read that
//! paused, was stopped or failed is kept by its identifier, so that **Scan more** goes on from there.

use crate::cancel::unless_cancelled;
use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::start::{Followed, Session};
use crate::thrown::Thrown;
use crate::work::{EndOnDrop, WorkStart};
use datardo_shared::bridge::IntentResult;
use datardo_shared::feature::{ContinuingRead, ReadNext, ReadStart, ReadStep};
use datardo_shared::json::Json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How many calls one run of a continuing read may make, so that a mistake cannot loop forever.
const MOST_CALLS: usize = 10_000;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the runner keeps of a continuing read, by the identifier the window gave it.
struct Slot {
    /// Which start it is: a newer start with the same identifier takes the slot, and the older one leaves it as is.
    generation: u64,
    /// What stops the run in progress.
    cancel: CancellationToken,
    /// The arguments a resume goes on with, once the read paused or was stopped.
    resume: Option<Json>,
}

/// The continuing reads the window started, by their identifiers.
#[derive(Default)]
pub struct ContinuingReads {
    slots: Mutex<HashMap<String, Slot>>,
    generations: Mutex<u64>,
    onces: AtomicU64,
}

impl ContinuingReads {
    /// A number of its own for a read started without an identifier.
    fn once(&self) -> u64 {
        self.onces.fetch_add(1, Ordering::Relaxed)
    }

    /// Takes the slot for a new run: the run in progress under this identifier stops. Returns its generation, what
    /// stops it, and what a resume goes on with.
    pub(crate) fn take(
        &self,
        read: &str,
        parent: Option<&CancellationToken>,
    ) -> (u64, CancellationToken, Option<Json>) {
        let generation = {
            let mut generations = lock(&self.generations);
            *generations += 1;
            *generations
        };
        let cancel = parent.map_or_else(CancellationToken::new, CancellationToken::child_token);
        let mut slots = lock(&self.slots);
        let resume = slots.remove(read).and_then(|older| {
            older.cancel.cancel();
            older.resume
        });
        slots.insert(read.to_owned(), Slot { generation, cancel: cancel.clone(), resume: None });
        (generation, cancel, resume)
    }

    /// Keeps where a run is, for a resume, unless a newer run took the slot or the read was forgotten.
    fn keep(&self, read: &str, generation: u64, resume: Json) {
        if let Some(slot) = lock(&self.slots).get_mut(read)
            && slot.generation == generation
        {
            slot.resume = Some(resume);
        }
    }

    /// Drops the slot of an ended read, unless a newer run took it.
    pub(crate) fn end(&self, read: &str, generation: u64) {
        let mut slots = lock(&self.slots);
        if slots.get(read).is_some_and(|slot| slot.generation == generation) {
            slots.remove(read);
        }
    }

    /// **Cancel**: stops the run in progress; it is kept for a resume unless `forget` (its tab is closed).
    pub fn stop(&self, read: &str, forget: bool) {
        let mut slots = lock(&self.slots);
        if let Some(slot) = slots.get(read) {
            slot.cancel.cancel();
        }
        if forget {
            slots.remove(read);
        }
    }

    /// Stops and drops every read of a tab that closed: those whose identifier starts with the tab's and `:`.
    pub fn forget_tab(&self, tab: &str) {
        let prefix = format!("{tab}:");
        lock(&self.slots).retain(|read, slot| {
            let of_tab = read.starts_with(&prefix);
            if of_tab {
                slot.cancel.cancel();
            }
            !of_tab
        });
    }

    /// Whether a read is kept under this identifier, running or for a resume.
    #[must_use]
    pub fn has(&self, read: &str) -> bool {
        lock(&self.slots).contains_key(read)
    }
}

/// The arguments of a resume: those kept, with `resume: true`, which the Read reads to start a new run, and those the
/// resume was started with over them (which run of the page it is).
fn resumed(kept: Json, given: &Json) -> Json {
    match kept {
        Json::Object(mut object) => {
            object.insert("resume".to_owned(), Json::Bool(true));
            if let Json::Object(given) = given {
                for (name, value) in given {
                    object.insert(name.clone(), value.clone());
                }
            }
            Json::Object(object)
        }
        other => other,
    }
}

/// How a read was started: under which identifier its results go to the window, and whether it resumes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadHandle {
    /// The identifier the window gave it; without one, no result is sent before the last.
    pub read: Option<String>,
    /// Goes on from where the read under this identifier paused or was stopped.
    pub resume: bool,
}

impl Runner {
    /// Carries out a continuing read: a call, what it gave to the window, and the next call, until the Read pauses or
    /// ends, a newer read with the same identifier starts, or it is cancelled. Ends with the last delta sent.
    pub(crate) async fn start_continuing(
        self: &Arc<Self>,
        session: &Session,
        feature: ContinuingRead,
        args: Json,
        handle: &ReadHandle,
    ) -> Result<IntentResult, Thrown> {
        // A read without an identifier is its own: no other read stops it.
        let read = handle.read.clone().unwrap_or_else(|| format!("{}:once:{}", feature.read.id, self.reads().once()));
        let (generation, cancel, kept) = self.reads().take(&read, session.cancel.as_ref());
        let mut args = match kept {
            Some(kept) if handle.resume => resumed(kept, &args),
            _ => args,
        };
        let work = self.work().begin(WorkStart {
            cancel: Some(cancel),
            ..WorkStart::new(session.context.feature.clone(), session.context.feature.as_str())
        });
        let _ending = EndOnDrop(Arc::clone(&work));
        let mut last = Json::Null;
        let mut context = session.context.clone();
        for _ in 0..MOST_CALLS {
            // Each call has the time it is made, so that a Read can stop a run after so long.
            context.now = self.now();
            let request = match (feature.read.request)(&context, &args)? {
                ReadStart::Request(request) => request,
                ReadStart::Outcome(outcome) => {
                    self.reads().end(&read, generation);
                    return Ok(match self.follow(session, outcome).await? {
                        Followed::Result(result) => result,
                        Followed::Learned(_) => IntentResult::Failed {
                            message: format!("{} cannot ask here.", feature.read.id),
                            details: None,
                        },
                    });
                }
            };
            let replies =
                match unless_cancelled(self.send_read(&request, work.token(), Some(work.progress())), work.token())
                    .await
                {
                    Ok(replies) => replies,
                    Err(error) => {
                        // Stopped or failed, the read keeps the call it was at: a resume makes it again.
                        self.reads().keep(&read, generation, args);
                        return Err(error);
                    }
                };
            let result = match (feature.read.parse)(&replies, &args) {
                Ok(result) => result,
                Err(failure) => {
                    self.reads().keep(&read, generation, args);
                    return Err(failure.into());
                }
            };
            let ReadStep { delta, next } = (feature.next)(&context, &result, &args);
            if !delta.is_null() {
                if handle.read.is_some() {
                    self.ports().state.send_read(&read, &delta);
                }
                last = delta;
            }
            match next {
                ReadNext::Continue(next) => args = next,
                ReadNext::Pause(next) => {
                    self.reads().keep(&read, generation, next);
                    return Ok(IntentResult::Read { result: last });
                }
                ReadNext::End => {
                    self.reads().end(&read, generation);
                    return Ok(IntentResult::Read { result: last });
                }
            }
        }
        self.reads().end(&read, generation);
        Ok(IntentResult::Failed {
            message: format!("{} made more than {MOST_CALLS} calls.", feature.read.id),
            details: Some(last.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_start_stops_the_older_and_takes_what_it_kept_for_a_resume() {
        let reads = ContinuingReads::default();
        let (first, cancel, kept) = reads.take("tab-1:scan", None);
        assert!(kept.is_none());
        reads.keep("tab-1:scan", first, serde_json::json!({ "cursor": "7" }));
        let (second, _, kept) = reads.take("tab-1:scan", None);
        assert!(cancel.is_cancelled());
        assert_eq!(kept, Some(serde_json::json!({ "cursor": "7" })));
        // The older run, stopped, keeps nothing over the newer one.
        reads.keep("tab-1:scan", first, serde_json::json!({ "cursor": "1" }));
        reads.end("tab-1:scan", first);
        assert!(reads.has("tab-1:scan"));
        reads.end("tab-1:scan", second);
        assert!(!reads.has("tab-1:scan"));
    }

    #[test]
    fn stop_cancels_and_keeps_the_read_unless_it_is_forgotten() {
        let reads = ContinuingReads::default();
        let (_, cancel, _) = reads.take("tab-1:scan", None);
        reads.stop("tab-1:scan", false);
        assert!(cancel.is_cancelled());
        assert!(reads.has("tab-1:scan"));
        reads.stop("tab-1:scan", true);
        assert!(!reads.has("tab-1:scan"));
    }

    #[test]
    fn a_tab_closed_stops_and_drops_its_reads_and_no_other() {
        let reads = ContinuingReads::default();
        let (_, scan, _) = reads.take("tab-1:scan", None);
        let (_, other, _) = reads.take("tab-12:scan", None);
        reads.forget_tab("tab-1");
        assert!(scan.is_cancelled());
        assert!(!reads.has("tab-1:scan"));
        assert!(!other.is_cancelled());
        assert!(reads.has("tab-12:scan"));
    }

    mod a_feature_that_needs_a_continuing_read {
        use super::*;
        use crate::ports::EngineReply;
        use crate::start::StartOptions;
        use crate::testing::{Options, Server, harness, intent, key_of};
        use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, redis_command};
        use datardo_shared::feature::{
            Answers, Context, Decided, OperationFeature, Outcome, ReadFeature, ReadNeed, ReadRequest, Reply,
            RunnableFeature,
        };
        use datardo_shared::ids::{ConnectionId, FeatureId, RefusalCode};

        fn request(_context: &Context, _args: &Json) -> Decided<ReadStart> {
            let request = ConnectionRequest {
                connection: ConnectionId::from("local"),
                request: EngineRequest::Redis(redis_command(0, &["GET", "part"])),
            };
            Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![request], failed_requests: None }))
        }

        fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
            Ok(Json::Array(replies.iter().map(Reply::to_json).collect()))
        }

        fn next(_context: &Context, _result: &Json, args: &Json) -> ReadStep {
            ReadStep { delta: serde_json::json!("never sent"), next: ReadNext::Continue(args.clone()) }
        }

        /// Needs `test.pages`, then says what it was given as a refusal, which the result shows.
        fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
            Ok(match answers.get("page") {
                None => Outcome::Read {
                    need: ReadNeed {
                        key: "page".to_owned(),
                        read: FeatureId::from("test.pages"),
                        args: serde_json::json!({}),
                    },
                },
                Some(page) => {
                    Outcome::Refuse { code: RefusalCode::from("test.needs/given"), message: page.to_string() }
                }
            })
        }

        #[tokio::test]
        async fn gets_what_one_call_of_its_read_gives() {
            let server: Server = Arc::new(|request, _cancel| {
                let key = key_of(&request);
                Box::pin(async move { Ok(EngineReply::Mongo(serde_json::json!(key))) })
            });
            let test = harness(Options {
                features: vec![
                    RunnableFeature::Continuing(ContinuingRead {
                        read: ReadFeature { id: "test.pages", request, parse, after: None },
                        next,
                    }),
                    RunnableFeature::Operation(OperationFeature { id: "test.needs", plan }),
                ],
                server: Some(server),
                ..Options::default()
            });
            let result = test.runner.start(intent("test.needs"), StartOptions::default()).await;
            assert_eq!(test.sent_count(), 1);
            assert_eq!(
                result,
                IntentResult::Refused { code: RefusalCode::from("test.needs/given"), message: "[\"part\"]".to_owned() }
            );
        }
    }

    mod a_read_that_failed {
        use super::*;
        use crate::ports::EngineReply;
        use crate::start::StartOptions;
        use crate::testing::{Options, Server, harness, intent, key_of};
        use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply, redis_command};
        use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, Reply, RunnableFeature};
        use datardo_shared::ids::ConnectionId;
        use std::sync::atomic::AtomicBool;

        fn page_of(args: &Json) -> u64 {
            args.get("page").and_then(Json::as_u64).unwrap_or(1)
        }

        fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
            let key = format!("page-{}", page_of(args));
            let request = ConnectionRequest {
                connection: ConnectionId::from("local"),
                request: EngineRequest::Redis(redis_command(0, &["GET", &key])),
            };
            Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![request], failed_requests: None }))
        }

        fn parse(_replies: &[Reply], _args: &Json) -> Decided<Json> {
            Ok(Json::Null)
        }

        /// Three pages, each sent as its number.
        fn next(_context: &Context, _result: &Json, args: &Json) -> ReadStep {
            let page = page_of(args);
            ReadStep {
                delta: serde_json::json!(page),
                next: if page < 3 {
                    ReadNext::Continue(serde_json::json!({ "page": page + 1 }))
                } else {
                    ReadNext::End
                },
            }
        }

        #[tokio::test]
        async fn is_kept_at_the_call_that_failed_and_a_resume_makes_it_again() {
            let failed_once = Arc::new(AtomicBool::new(false));
            let server: Server = Arc::new(move |request, _cancel| {
                let key = key_of(&request);
                let fails = key == "page-2" && !failed_once.swap(true, Ordering::Relaxed);
                Box::pin(async move {
                    if fails {
                        Err(Thrown::message("the server went away"))
                    } else {
                        Ok(EngineReply::Redis(RedisReply::Null))
                    }
                })
            });
            let test = harness(Options {
                features: vec![RunnableFeature::Continuing(ContinuingRead {
                    read: ReadFeature { id: "test.pages", request, parse, after: None },
                    next,
                })],
                server: Some(server),
                ..Options::default()
            });
            let handle = |resume| StartOptions {
                read: ReadHandle { read: Some("tab-1:pages".to_owned()), resume },
                ..StartOptions::default()
            };
            let failed = test.runner.start(intent("test.pages"), handle(false)).await;
            assert!(matches!(failed, IntentResult::Failed { .. }), "{failed:?}");
            assert!(test.runner.reads().has("tab-1:pages"));
            let resumed = test.runner.start(intent("test.pages"), handle(true)).await;
            assert_eq!(resumed, IntentResult::Read { result: serde_json::json!(3) });
            assert_eq!(test.sent_keys(), ["page-1", "page-2", "page-2", "page-3"]);
            assert!(!test.runner.reads().has("tab-1:pages"));
        }
    }

    #[test]
    fn a_resume_has_resume_true_and_the_arguments_given_over_those_kept() {
        assert_eq!(
            resumed(serde_json::json!({ "cursor": "7", "scan": 1 }), &serde_json::json!({ "scan": 2 })),
            serde_json::json!({ "cursor": "7", "resume": true, "scan": 2 })
        );
    }
}
