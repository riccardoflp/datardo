//! The runner: its ports, and what it keeps while Datardo runs: the work in progress, the queue of plans of each
//! connection and the events of redis-oplog waiting to be sent. Ported from `src/runner/runtime.ts`, where the same
//! memory was kept for each set of ports.

use crate::continuing::ContinuingReads;
use crate::log::{LogEntry, write_log};
use crate::notify::{Notice, notify, report_refusal};
use crate::oplog_queue::PublishQueue;
use crate::ports::RunnerPorts;
use crate::queue::ConnectionQueue;
use crate::work::WorkRegistry;
use datardo_shared::feature::StartedBy;
use datardo_shared::ids::{FeatureId, RefusalCode, WorkId};
use std::sync::Arc;

/// Carries out the features (architecture, "From an action to its effect"). Made once with its ports; every intent,
/// answer and cancel goes through it.
pub struct Runner {
    ports: RunnerPorts,
    work: WorkRegistry,
    queue: ConnectionQueue,
    publishing: PublishQueue,
    reads: ContinuingReads,
}

impl Runner {
    /// The runner of these ports.
    #[must_use]
    pub fn new(ports: RunnerPorts) -> Arc<Self> {
        // A query of a collection tab that is cancelled is stopped on the server too (`runner.cancel`).
        let engines = Arc::new(crate::kill::KillOnCancel { inner: ports.engines }) as Arc<dyn crate::ports::Engines>;
        let ports = RunnerPorts { engines, ..ports };
        let work = WorkRegistry::new(Arc::clone(&ports.state), Arc::clone(&ports.clock));
        let publishing = PublishQueue::new(ports.clone());
        Arc::new(Self { ports, work, queue: ConnectionQueue::new(), publishing, reads: ContinuingReads::default() })
    }

    /// Its ports.
    #[must_use]
    pub fn ports(&self) -> &RunnerPorts {
        &self.ports
    }

    /// The continuing reads the window started (D84).
    #[must_use]
    pub fn reads(&self) -> &ContinuingReads {
        &self.reads
    }

    /// The work in progress.
    #[must_use]
    pub fn work(&self) -> &WorkRegistry {
        &self.work
    }

    /// The queue of plans of each connection.
    #[must_use]
    pub fn queue(&self) -> &ConnectionQueue {
        &self.queue
    }

    /// The events of redis-oplog waiting to be sent, per MongoDB connection.
    #[must_use]
    pub fn publishing(&self) -> &PublishQueue {
        &self.publishing
    }

    /// Adds lines to the Log (`runner.log`).
    pub fn log(&self, entries: Vec<LogEntry>) {
        write_log(self.ports.state.as_ref(), self.ports.clock.as_ref(), entries);
    }

    /// Writes a notice in the Log and shows it (`runner.notify`).
    pub fn notify(&self, notice: Notice) {
        notify(self.ports.state.as_ref(), self.ports.clock.as_ref(), notice);
    }

    /// Reports a refusal (`runner.refuse`) to whom started what was refused.
    pub fn report_refusal(&self, feature: &FeatureId, code: &RefusalCode, message: &str, audience: StartedBy) {
        report_refusal(self.ports.state.as_ref(), self.ports.clock.as_ref(), feature, code, message, audience);
    }

    /// Cancels the work with this identifier; false when it has ended or cannot be cancelled (`runner.cancel`).
    pub fn cancel(&self, id: &WorkId) -> bool {
        self.work.get(id).is_some_and(|work| work.cancel())
    }

    /// Cancels the work started last: the command `runner.cancel` of Go to.
    pub fn cancel_latest(&self) -> bool {
        self.work.latest().is_some_and(|work| work.cancel())
    }

    /// The name of a connection, for the messages.
    pub(crate) fn connection_name(&self, connection: &datardo_shared::ids::ConnectionId) -> String {
        self.ports.connections.name(connection)
    }

    /// The time now.
    pub(crate) fn now(&self) -> f64 {
        self.ports.clock.now()
    }
}
