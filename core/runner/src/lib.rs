//! The runner of Datardo (architecture, "From an action to its effect"; feature-contract.md, "How a feature runs"):
//! builds the context of an intent, calls the feature round after round, asks through the window's dialogs, sends
//! the reads, runs the plans behind the guard and the confirmation, carries out what follows, notifies, and cancels
//! work in progress. Ported from `src/runner`.
//!
//! The runner knows no feature by name and no driver: everything it reaches goes through its [`ports`], which
//! `core/app` wires to the engines, the storage and the window, and the tests to fakes. Its entry points are
//! [`Runner::start`], [`Runner::cancel`], [`Runner::cancel_latest`] and, for the window's dialogs,
//! [`WindowDialogs::answer`].

pub mod after;
pub mod cancel;
pub mod continuing;
pub mod decide;
pub mod dialogs;
pub mod fed;
pub mod fed_record;
pub mod kill;
pub mod log;
pub mod notify;
pub mod oplog_queue;
pub mod ports;
pub mod publish;
pub mod queue;
pub mod read;
pub mod record;
pub mod revert;
pub mod run;
pub mod runtime;
pub mod start;
pub mod steps;
pub mod thrown;
pub mod watch;
pub mod work;
pub mod workers;

#[cfg(test)]
mod testing;

pub use continuing::ReadHandle;
pub use dialogs::WindowDialogs;
pub use ports::{CancellationToken, RunnerPorts};
pub use runtime::Runner;
pub use start::StartOptions;
pub use thrown::Thrown;
