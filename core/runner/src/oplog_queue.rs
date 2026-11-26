//! Ported from `src/runner/oplog-queue.ts`
//! The events of redis-oplog, sent in the background after a write (`oplog.publish`): queued per MongoDB connection,
//! so that they go out in the order of the writes, in pipelines of at most 1,000 commands. A failure is a warning shown
//! at most every 30 seconds for each MongoDB connection (`oplog.publish-error`, R4.5); the write it follows stays done.

use crate::log::{LogEntry, write_log};
use crate::notify::{Notice, notify};
use crate::ports::RunnerPorts;
use crate::runtime::Runner;
use datardo_features::oplog::publish::PUBLISH_PIPELINE;
use datardo_features::oplog::publish_error::{PublishErrorState, view, without_secrets};
use datardo_shared::engine_request::RedisRequest;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::runner::LogKind;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

/// The feature that publishes.
const PUBLISH_FEATURE: &str = "oplog.publish";

/// The feature whose warning this is.
const ERROR_FEATURE: &str = "oplog.publish-error";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says that the events of a MongoDB connection could not be published: kept as its last error, written in the Log,
/// and shown as the warning of `oplog.publish-error` when none was shown for it in the last 30 seconds.
pub fn warn_publishing(ports: &RunnerPorts, mongo: &ConnectionId, error: &str, secrets: &[String]) {
    let state = ports.state.get();
    let shown = view(&PublishErrorState {
        oplog: &state.oplog,
        connection: mongo.clone(),
        name: ports.connections.name(mongo),
        error: error.to_owned(),
        secrets: secrets.to_vec(),
        now: ports.now(),
    });
    ports.state.dispatch(shown.event);
    match shown.warning {
        None => write_log(
            ports.state.as_ref(),
            ports.clock.as_ref(),
            vec![LogEntry::new(ERROR_FEATURE, LogKind::Error, without_secrets(error, secrets))],
        ),
        Some(warning) => {
            notify(ports.state.as_ref(), ports.clock.as_ref(), Notice::new(ERROR_FEATURE, warning.level, warning.text));
        }
    }
}

impl Runner {
    /// Says that the events of a MongoDB connection could not be published ([`warn_publishing`]).
    pub fn warn_publishing(&self, mongo: &ConnectionId, error: &str, secrets: &[String]) {
        warn_publishing(self.ports(), mongo, error, secrets);
    }
}

/// The events of one write: the MongoDB connection, the linked connection they go to, the commands.
struct Batch {
    linked: ConnectionId,
    requests: Vec<RedisRequest>,
}

/// The events waiting on one MongoDB connection, and whether a task is sending them.
#[derive(Default)]
struct Line {
    waiting: VecDeque<Batch>,
    sending: bool,
}

/// What the queues share with the tasks that send.
struct Lines {
    lines: Mutex<HashMap<ConnectionId, Line>>,
    /// How many batches are queued or being sent: `idle` waits for 0.
    pending: watch::Sender<usize>,
}

/// The queues of the events of each MongoDB connection.
pub struct PublishQueue {
    ports: RunnerPorts,
    shared: Arc<Lines>,
}

impl PublishQueue {
    /// Made with the runner's ports, whose `oplog` sends the events.
    #[must_use]
    pub fn new(ports: RunnerPorts) -> Self {
        let (pending, _) = watch::channel(0);
        Self { ports, shared: Arc::new(Lines { lines: Mutex::new(HashMap::new()), pending }) }
    }

    /// Sends the events of one write after those of the writes before it on the same MongoDB connection, on a task
    /// of its own; nothing for no command.
    pub fn enqueue(&self, mongo: &ConnectionId, linked: &ConnectionId, requests: Vec<RedisRequest>) {
        if requests.is_empty() {
            return;
        }
        self.shared.pending.send_modify(|pending| *pending += 1);
        let start = {
            let mut lines = lock(&self.shared.lines);
            let line = lines.entry(mongo.clone()).or_default();
            line.waiting.push_back(Batch { linked: linked.clone(), requests });
            !std::mem::replace(&mut line.sending, true)
        };
        if start {
            tokio::spawn(drain(self.ports.clone(), Arc::clone(&self.shared), mongo.clone()));
        }
    }

    /// Resolves once every event queued so far has been sent or has failed: for the tests and at quit.
    pub async fn idle(&self) {
        let mut pending = self.shared.pending.subscribe();
        // The sender lives as long as the queue, so the wait ends only at 0.
        let _ = pending.wait_for(|count| *count == 0).await;
    }
}

/// Sends the batches of a MongoDB connection one after the other until none waits.
async fn drain(ports: RunnerPorts, shared: Arc<Lines>, mongo: ConnectionId) {
    loop {
        let batch = {
            let mut lines = lock(&shared.lines);
            let Some(line) = lines.get_mut(&mongo) else {
                return;
            };
            match line.waiting.pop_front() {
                Some(batch) => batch,
                None => {
                    lines.remove(&mongo);
                    return;
                }
            }
        };
        send(&ports, &mongo, &batch).await;
        shared.pending.send_modify(|pending| *pending = pending.saturating_sub(1));
    }
}

async fn send(ports: &RunnerPorts, mongo: &ConnectionId, batch: &Batch) {
    let Some(clients) = &ports.oplog else {
        return;
    };
    for pipeline in batch.requests.chunks(PUBLISH_PIPELINE) {
        if let Err(error) = clients.send(mongo, &batch.linked, pipeline).await {
            // The events of the failed batch are not sent again (oplog.publish-error); the write they follow stays
            // done.
            warn_publishing(ports, mongo, &error.text(), &clients.secrets(&batch.linked));
            return;
        }
        let connections = &ports.connections;
        write_log(
            ports.state.as_ref(),
            ports.clock.as_ref(),
            vec![
                LogEntry::new(
                    PUBLISH_FEATURE,
                    LogKind::Info,
                    format!("sent {} PUBLISH to {}", pipeline.len(), connections.name(&batch.linked)),
                )
                .on(Some(connections.name(mongo))),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing::{Options, harness};
    use datardo_shared::feature::Level;

    mod oplog_publish_error {
        use super::*;

        #[test]
        fn warns_once_in_30_seconds_and_writes_the_others_in_the_log_without_secrets() {
            let test = harness(Options::default());
            let mongo = ConnectionId::from("local");
            let secrets = vec!["s3cret".to_owned()];
            test.runner.warn_publishing(&mongo, "NOAUTH s3cret refused", &secrets);
            test.runner.warn_publishing(&mongo, "NOAUTH s3cret refused", &secrets);
            let state = test.state();
            assert_eq!(state.runner.notifications.len(), 1);
            assert_eq!(state.runner.notifications[0].level, Level::Warning);
            assert!(!state.runner.notifications[0].text.contains("s3cret"));
            assert_eq!(test.log().last().unwrap(), "[oplog.publish-error] NOAUTH *** refused");
        }
    }
}
