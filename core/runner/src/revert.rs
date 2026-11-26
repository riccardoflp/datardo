//! Ported from `src/runner/revert.ts`
//! What the runner does around the plan of an undo (`undo.revert`, `undo.last`): the row's **Undo** reads
//! **Undoing…** while it runs, and an undo that stopped at a step says how many documents or keys failed, in the
//! page's message line when it was started from the page and in a notification otherwise (`revert_report`). The
//! operation then stays in the history, to try again; what was undone is recorded as its own operation by the usual
//! record.

use crate::notify::Notice;
use crate::runtime::Runner;
use crate::steps::FailedStep;
use datardo_features::runner::error::{ErrorContext, ErrorFacts, error_message};
use datardo_features::undo::plans::record_args::undone_operation;
use datardo_features::undo::state::history::entry_by_id;
use datardo_features::undo::text::revert_text;
use datardo_features::undo::types::{UndoEntry, entry_engine, unit_of, where_text};
use datardo_shared::bridge::IntentResult;
use datardo_shared::engine_request::EngineRequest;
use datardo_shared::feature::{Context, Level, Plan, Step};
use datardo_shared::ids::Place;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::undo::{OperationId, PageMessage, UndoEvent};

/// How many documents or keys a step of an undo puts back: the operations of a `bulkWrite`, or one key.
fn size_of(step: &Step) -> usize {
    let Step::Engine(step) = step else {
        return 0;
    };
    match &step.request {
        EngineRequest::Redis(_) => 1,
        EngineRequest::Mongodb(request) => request.arguments.first().and_then(Json::as_array).map_or(1, Vec::len),
    }
}

/// How many failed: those of the step that failed (the operations the server refused, else all), and all after it.
fn failed_count(plan: &Plan, failed: &FailedStep) -> usize {
    let refused = failed.failure.thrown().failed_operations().unwrap_or_default();
    let here =
        plan.steps.get(failed.index).map_or(0, |step| if refused.is_empty() { size_of(step) } else { refused.len() });
    here + plan.steps.iter().skip(failed.index + 1).map(size_of).sum::<usize>()
}

/// The result of an undo as its card says it: *Undid …*, or *Undo of … incomplete: …* when some failed.
#[allow(clippy::cast_precision_loss)]
fn revert_report(entry: &UndoEntry, connection_name: &str, taken: usize, failed: usize, error: &str) -> PageMessage {
    let unit = unit_of(entry_engine(entry));
    if failed > 0 {
        return PageMessage {
            text: revert_text::incomplete(&entry.title, failed as f64, taken as f64, unit, error),
            failed: true,
        };
    }
    PageMessage {
        text: revert_text::undid(&entry.title, taken as f64, unit, &where_text(connection_name, entry)),
        failed: false,
    }
}

impl Runner {
    /// The operation a plan undoes, marked as being undone until [`Runner::end_undoing`]; none for any other plan.
    pub fn start_undoing(&self, plan: &Plan) -> Option<OperationId> {
        let operation = undone_operation(plan)?;
        self.ports().state.dispatch(AppEvent::Undo(UndoEvent::Undoing { operation: operation.clone(), running: true }));
        Some(operation)
    }

    /// The undo has ended: its row's **Undo** is back.
    pub fn end_undoing(&self, operation: Option<&OperationId>) {
        if let Some(operation) = operation {
            self.ports()
                .state
                .dispatch(AppEvent::Undo(UndoEvent::Undoing { operation: operation.clone(), running: false }));
        }
    }

    /// The result of an undo that stopped at a step: *Undo of "<title>" incomplete: 2 documents of 5 failed:
    /// <error>*, in the page's message line or a notification. None when the plan is not an undo of an operation
    /// still listed.
    pub fn revert_stopped(
        &self,
        context: &Context,
        plan: &Plan,
        operation: Option<&OperationId>,
        failed: &FailedStep,
    ) -> Option<IntentResult> {
        let state = self.ports().state.get();
        let entry = entry_by_id(&state.undo, operation?)?;
        let error = failed.failure.thrown().to_json();
        let shown = error_message(&ErrorFacts::of_json(&error), &ErrorContext::default());
        let taken = plan.steps.iter().map(size_of).sum();
        let report = revert_report(
            entry,
            &self.connection_name(&entry.connection),
            taken,
            failed_count(plan, failed),
            &shown.message,
        );
        if context.place == Some(Place::Table) {
            self.ports().state.dispatch(AppEvent::Undo(UndoEvent::Message { message: Some(report.clone()) }));
        } else {
            self.notify(
                Notice::new(context.feature.as_str(), Level::Error, report.text.clone())
                    .with_details(shown.details.clone()),
            );
        }
        Some(IntentResult::Failed { message: report.text, details: Some(shown.details) })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::AppAction;
    use crate::start::StartOptions;
    use crate::testing::{Harness, Options, Server, harness, plan_feature, plan_intent, plan_of};
    use crate::thrown::Thrown;
    use datardo_features::undo::plans::record_args::MARK_UNDONE_ACTION;
    use datardo_shared::bridge::Intent;
    use datardo_shared::engine_request::MongoRequest;
    use datardo_shared::feature::{AppStep, Danger, EngineStep};
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::state::initial_state;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// An undo of `op-1`: three documents put back by one `bulkWrite`, then the operation marked undone.
    fn undo_plan() -> Plan {
        let put_back = EngineStep {
            text: "db.orders.bulkWrite(…)".into(),
            on_failure: None,
            group: None,
            connection: ConnectionId::from("local"),
            request: EngineRequest::Mongodb(MongoRequest {
                database: "shop".into(),
                collection: Some("orders".into()),
                method: "bulkWrite".into(),
                arguments: vec![json!([{ "replaceOne": {} }, { "replaceOne": {} }, { "replaceOne": {} }])],
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
            writes: true,
            fed: None,
        };
        let mark = AppStep {
            text: "Mark the operation undone".into(),
            on_failure: None,
            group: None,
            action: MARK_UNDONE_ACTION.into(),
            args: json!({ "operation": "op-1" }),
        };
        Plan {
            steps: vec![Step::Engine(put_back), Step::App(mark)],
            ..plan_of("Undo: Update 3 documents", vec![], Danger::None)
        }
    }

    /// The runner with the operation `op-1` in the history, a server that refuses the second document, and what the
    /// undo's row read while the step ran.
    fn undoing() -> (Harness, Arc<Mutex<Vec<Vec<OperationId>>>>) {
        let mut state = initial_state();
        state.undo.entries = vec![
            serde_json::from_value(json!({
                "id": "op-1", "time": 0, "connection": "local", "connectionName": "Local",
                "title": "Update 3 documents", "inserted": 0, "updated": 3, "deleted": 0, "size": 2048,
                "engine": "mongodb", "database": "shop", "collection": "orders",
            }))
            .unwrap(),
        ];
        let seen = Arc::new(Mutex::new(Vec::new()));
        let holder = Arc::new(crate::ports::MemoryState::new(state));
        let (rows, read) = (Arc::clone(&seen), Arc::clone(&holder));
        let server: Server = Arc::new(move |_request, _cancel| {
            rows.lock().unwrap().push(crate::ports::StateHolder::get(read.as_ref()).undo.undoing.clone());
            Box::pin(async { Err(Thrown::Error(json!({ "message": "it failed", "failedOperations": [1] }))) })
        });
        let mut app_actions: HashMap<String, AppAction> = HashMap::new();
        app_actions.insert(
            MARK_UNDONE_ACTION.into(),
            Arc::new(|_args, _cancel, _progress| Box::pin(async { Ok(Json::Null) })),
        );
        let test = harness(Options {
            features: vec![plan_feature("undo.revert")],
            server: Some(server),
            app_actions,
            holder: Some(holder),
            ..Options::default()
        });
        (test, seen)
    }

    mod undo_revert {
        use super::*;

        #[tokio::test]
        async fn says_in_the_page_s_message_line_how_many_failed_when_an_undo_started_from_the_page_stops_at_a_step() {
            let (test, rows) = undoing();
            let intent = Intent { place: Some(Place::Table), ..plan_intent("undo.revert", &undo_plan()) };
            let result = test.runner.start(intent, StartOptions::default()).await;
            let text = "Undo of \"Update 3 documents\" incomplete: 1 document of 3 failed: it failed";
            assert!(matches!(&result, IntentResult::Failed { message, .. } if message == text));
            let state = test.state();
            assert_eq!(state.undo.message, Some(PageMessage { text: text.into(), failed: true }));
            assert!(state.runner.notifications.is_empty());
            assert_eq!(*rows.lock().unwrap(), vec![vec![OperationId::from("op-1")]]);
            assert!(state.undo.undoing.is_empty());
        }

        #[tokio::test]
        async fn says_it_in_a_notification_when_the_undo_was_started_elsewhere() {
            let (test, _rows) = undoing();
            test.runner.start(plan_intent("undo.revert", &undo_plan()), StartOptions::default()).await;
            let state = test.state();
            assert_eq!(state.undo.message, None);
            let last = state.runner.notifications.last().unwrap();
            assert_eq!(last.level, Level::Error);
            assert_eq!(last.text, "Undo of \"Update 3 documents\" incomplete: 1 document of 3 failed: it failed");
        }
    }
}
