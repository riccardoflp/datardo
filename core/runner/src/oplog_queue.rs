//! The warning of events of redis-oplog that could not be published (`oplog.publish-error`, R4.5): shown at most
//! every 30 seconds for each MongoDB connection; the write it follows stays done. Ported from `warnPublishing` of
//! `src/runner/oplog-queue.ts`; its queue of events, which sends them in pipelines of `oplog.publish`, comes with the
//! port of `oplog/publish`.

use crate::log::LogEntry;
use crate::notify::Notice;
use crate::runtime::Runner;
use datardo_features::oplog::publish_error::{PublishErrorState, view, without_secrets};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::runner::LogKind;

/// The feature whose warning this is.
const ERROR_FEATURE: &str = "oplog.publish-error";

impl Runner {
    /// Says that the events of a MongoDB connection could not be published: kept as its last error, written in the
    /// Log, and shown as the warning of `oplog.publish-error` when none was shown for it in the last 30 seconds.
    pub fn warn_publishing(&self, mongo: &ConnectionId, error: &str, secrets: &[String]) {
        let state = self.ports().state.get();
        let shown = view(&PublishErrorState {
            oplog: &state.oplog,
            connection: mongo.clone(),
            name: self.connection_name(mongo),
            error: error.to_owned(),
            secrets: secrets.to_vec(),
            now: self.now(),
        });
        self.ports().state.dispatch(shown.event);
        match shown.warning {
            None => self.log(vec![LogEntry::new(ERROR_FEATURE, LogKind::Error, without_secrets(error, secrets))]),
            Some(warning) => self.notify(Notice::new(ERROR_FEATURE, warning.level, warning.text)),
        }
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
