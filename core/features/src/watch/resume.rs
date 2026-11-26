//! Ported from `src/features/watch/resume.ts`
//! Feature: watch.resume
//!
//! Opens the stream right after the last change event the page received, with its resume token, so that what was
//! written while the stream was closed is not lost: `resumeAfter` after **Stop** or an error, `startAfter` after the
//! `invalidate` of a drop or a rename, which the server refuses to resume after. The token is kept with the tab while
//! Datardo runs; **Clear** does not forget it.

use super::page::plans::{page_plan, start_stream};
use super::page::state::{WatchPage, context_page};
use super::stop::is_open;
use super::stream::{StreamFrom, stream_args};
use super::text::control_text;
use crate::history::oplog_window::{Refusal, error_facts};
use datardo_shared::feature::{Answers, Context, Decided, Outcome};
use datardo_shared::json::Json;

/// Whether **Start from the last change** is offered: the stream is stopped or in error, and gave a resume token.
#[must_use]
pub fn is_offered(page: &WatchPage) -> bool {
    !is_open(page) && page.resume_token.is_some()
}

/// Feature: watch.resume — open the stream after the last resume token; nothing when the page has none.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some((tab, page)) = context_page(context).filter(|(_, page)| is_offered(page)) else {
        return Ok(page_plan(control_text::RESUME_FROM_LAST_TITLE, vec![], vec![]));
    };
    let args = stream_args(tab.as_str(), page, StreamFrom::Last);
    Ok(page_plan(control_text::RESUME_FROM_LAST_TITLE, vec![], vec![start_stream(tab, &args)]))
}

/// The refusal of an error of a stream resumed when the oplog no longer holds its point (286); `None` else. The error
/// is the JSON of what was thrown: `{ code, message }`.
#[must_use]
pub fn resume_error(error: &Json) -> Option<Refusal> {
    let facts = error_facts(error);
    let lost = facts.code == Some(286.0) || facts.text.contains("ChangeStreamHistoryLost");
    lost.then(|| Refusal::new("watch.resume/history-lost", control_text::HISTORY_LOST))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    mod watch_resume {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::watch::page::state::{WatchPageEvent, reduce_watch_pages};
        use crate::watch::testing::{TAB, on_page, outcome_json, page_with, typescript_outcome, watching};
        use datardo_shared::feature::{After, Plan};
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn after_of(page: &Json) -> Vec<After> {
            plan_of(plan(&on_page("watch.resume", page_with(page)), &Answers::new()).unwrap()).after
        }

        #[test]
        fn opens_the_stream_after_the_last_resume_token_and_only_when_there_is_one() {
            let resumed = after_of(&json!({ "status": "stopped", "resumeToken": { "_data": "last" } }));
            assert_match(
                &to_json(&resumed[0]),
                &json!({ "kind": "start", "feature": "watch.stream", "args": { "resumeAfter": { "_data": "last" } } }),
            );
            assert!(after_of(&json!({ "status": "stopped" })).is_empty());
            let outcome_of =
                |page: Json| outcome_json(&plan(&on_page("watch.resume", page_with(&page)), &Answers::new()).unwrap());
            let failed = json!({
                "status": "error",
                "filter": "{ a: 1 }",
                "fullDocument": false,
                "resumeToken": { "_data": "r" },
                "nextNumber": 9,
            });
            assert_eq!(outcome_of(failed), typescript_outcome("resume after"));
            let invalidated = json!({ "status": "stopped", "resumeToken": { "_data": "inv" }, "afterInvalidate": true, "nextNumber": 4 });
            assert_eq!(outcome_of(invalidated), typescript_outcome("resume invalidated"));
            assert_eq!(outcome_of(json!({ "status": "stopped" })), typescript_outcome("resume none"));
            assert!(after_of(&json!({ "status": "watching", "resumeToken": 1 })).is_empty());
        }

        #[test]
        fn refuses_when_the_oplog_no_longer_holds_the_point_of_the_token() {
            assert_eq!(
                to_json(&resume_error(&json!({ "code": 286, "message": "ChangeStreamHistoryLost" }))),
                json!({
                    "kind": "refuse",
                    "code": "watch.resume/history-lost",
                    "message": "The changes after the last change event are no longer in the oplog: the stream can only start from now.",
                })
            );
            assert_eq!(resume_error(&json!({ "code": 260, "message": "InvalidResumeToken" })), None);
        }

        #[test]
        fn is_not_forgotten_by_clear() {
            let cleared = reduce_watch_pages(watching(), &WatchPageEvent::Cleared { tab: TAB.to_owned() });
            assert_eq!(cleared.get(TAB).unwrap().resume_token, Some(json!({ "_data": "a" })));
        }
    }
}
