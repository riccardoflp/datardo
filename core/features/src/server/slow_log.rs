//! Ported from `src/features/server/slow-log.ts`
//! Feature: server.slow-log
//!
//! The Slow log section of the Server page: the threshold of the server, the commands that took longer, the newest
//! first, with a filter, **Slower than** and **Clear…**. The commands hold no password: `server.read-slow-log` masked
//! them in the core.

use super::show::open_plan;
use super::types::ServerSection;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::js::{js_number_text, string_to_number, to_fixed};
use serde::{Deserialize, Serialize};

/// A duration in microseconds: `12.345 ms`; from one second, `1.24 s`.
#[must_use]
pub fn duration_text(microseconds: f64) -> String {
    if microseconds >= 1_000_000.0 {
        format!("{} s", to_fixed(microseconds / 1_000_000.0, 2))
    } else {
        format!("{} ms", to_fixed(microseconds / 1000.0, 3))
    }
}

fn trimmed(value: f64) -> String {
    js_number_text(string_to_number(&to_fixed(value, 3)))
}

/// The threshold as a time: `10 ms`, `1.5 ms`, `2 s`.
#[must_use]
pub fn threshold_time(microseconds: f64) -> String {
    if microseconds >= 1_000_000.0 {
        format!("{} s", trimmed(microseconds / 1_000_000.0))
    } else {
        format!("{} ms", trimmed(microseconds / 1000.0))
    }
}

/// The order of the table: the server's (the newest first), or by **Duration**, the slowest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlowLogOrder {
    /// The server's.
    Server,
    /// By **Duration**.
    Duration,
}

/// Feature: server.slow-log — Go to's **Server: Slow log**: the Server page of the connection, on this section.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    open_plan(context, Some(ServerSection::SlowLog), None)
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "server.slow-log", plan };

#[cfg(test)]
mod tests {
    mod server_slow_log {
        use super::super::*;
        use crate::server::testing::{context_on_local, json_of, plan_of};
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::Json;

        #[test]
        fn microseconds_show_12_345_ms_1_240_000_show_1_24_s() {
            assert_eq!(duration_text(12_345.0), "12.345 ms");
            assert_eq!(duration_text(1_240_000.0), "1.24 s");
        }

        #[test]
        fn go_to_s_server_slow_log_opens_the_server_page_on_the_slow_log_section() {
            let outcome = plan(&context_on_local("server.slow-log"), &first_answers(Json::Null));
            assert!(json_of(plan_of(&outcome)).to_string().contains("slow-log"));
        }
    }
}
