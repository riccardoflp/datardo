//! Ported from `src/main/playground/drops.ts`
//!
//! A drop the script reached (`playground.writes`, D40): a collection that does not exist is sent unasked; otherwise
//! the run waits at that call while the destructive confirmation is open, with what the drop deletes read first.
//! **Drop** sends it; **Cancel** throws in the script; **Stop** closes the confirmation and sends nothing. Each answer
//! is written in the Log under **Playground**.

use super::LOG_SOURCE;
use super::run_context::{CallError, RunContext, database_request, send};
use datardo_features::playground::writes::{
    Drop, DropAnswer, DropFacts, DropPlace, answer_line, cancelled_message, drop_plan, exists_request,
};
use datardo_runner::log::LogEntry;
use datardo_runner::run::confirmation_of;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{Context, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::playgrounds::PlaygroundsEvent;
use datardo_shared::state::runner::{ConfirmStep, LogKind};
use datardo_shared::target::Target;
use serde_json::json;

/// The feature whose confirmation a drop is.
pub(crate) const WRITES_FEATURE: &str = "playground.writes";

/// What a drop of a collection finds first: the collection is not there, or what it deletes.
enum Found {
    Absent,
    Facts(DropFacts),
}

/// A count as the engine gives it: a number, or the text of `$numberInt` or `$numberLong` as `Number` reads it.
pub(crate) fn count_of(value: &Json) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    let text = value.get("$numberInt").or_else(|| value.get("$numberLong"))?.as_str()?;
    text.trim().parse::<u64>().ok()
}

/// A read for the confirmation; what could not be read is left out of it, which then says only *This cannot be
/// undone.*
async fn read(context: &RunContext, request: MongoRequest) -> Option<Json> {
    send(context, request).await.ok()
}

async fn collection_facts(context: &RunContext, database: &str, collection: &str) -> Found {
    let listed = read(context, exists_request(database, collection)).await;
    let listed = listed.as_ref().and_then(Json::as_array);
    if listed.is_some_and(Vec::is_empty) {
        return Found::Absent;
    }
    if listed.and_then(|all| all.first()).and_then(|info| info.get("type")) == Some(&Json::from("view")) {
        return Found::Facts(DropFacts::View);
    }
    let on = |method: &str| MongoRequest {
        collection: Some(collection.to_owned()),
        ..database_request(database, method, Vec::new())
    };
    let documents = read(context, on("estimatedDocumentCount")).await;
    let indexes = read(context, on("getIndexes")).await;
    Found::Facts(DropFacts::Collection {
        documents: documents.as_ref().and_then(count_of),
        indexes: indexes.as_ref().and_then(Json::as_array).map(|all| all.len() as u64),
    })
}

async fn database_facts(context: &RunContext, database: &str) -> DropFacts {
    let listed = read(context, database_request(database, "getCollectionNames", Vec::new())).await;
    DropFacts::Database { collections: listed.as_ref().and_then(Json::as_array).map(|all| all.len() as u64) }
}

/// The context the confirmation is shown in: the run's connection, on the script's database.
fn confirm_context(context: &RunContext, script_database: &str) -> Context {
    let ports = context.runner.ports();
    Context {
        feature: FeatureId::from(WRITES_FEATURE),
        now: ports.now(),
        platform: ports.platform,
        started_by: StartedBy::User,
        place: None,
        target: Target::Database { connection: context.run.connection.clone(), database: script_database.to_owned() },
        state: ports.state.get(),
        zone: ports.zone,
    }
}

/// Shows the playground's tab, when it is still open.
async fn activate_tab(context: &RunContext) {
    let ports = context.runner.ports();
    if ports.state.get().tabs.tabs.iter().any(|tab| tab.id == context.run.tab)
        && let Some(activate) = ports.app_actions.get("tab.activate")
    {
        let _ = activate(json!({ "tab": context.run.tab }), context.cancel.clone(), None).await;
    }
}

/// Says in the playground that the run waits for the answer to a drop; says it no more once dropped, whatever ends
/// the wait (an answer, or the run stopped).
struct Waiting<'a>(&'a RunContext);

impl<'a> Waiting<'a> {
    fn start(context: &'a RunContext) -> Self {
        waiting(context, true);
        Self(context)
    }
}

impl std::ops::Drop for Waiting<'_> {
    fn drop(&mut self) {
        waiting(self.0, false);
    }
}

fn waiting(context: &RunContext, waiting: bool) {
    let event = PlaygroundsEvent::RunWaiting { tab: context.run.tab.clone(), waiting };
    context.runner.ports().state.dispatch(AppEvent::Playgrounds(event));
}

/// Asks about a drop, and sends it once confirmed; a cancelled drop throws in the script.
pub(crate) async fn drop_call(
    context: &RunContext,
    drop: &Drop,
    request: MongoRequest,
    script_database: &str,
) -> Result<Json, CallError> {
    let facts = match drop {
        Drop::Collection { database, collection, .. } => collection_facts(context, database, collection).await,
        Drop::Database { database, .. } => Found::Facts(database_facts(context, database).await),
    };
    let facts = match facts {
        Found::Absent => return send(context, request).await,
        Found::Facts(facts) => facts,
    };
    let place = DropPlace { playground: context.run.title.clone(), connection: context.run.connection.clone() };
    let plan = drop_plan(drop, &facts, &place, request.clone());
    let mut confirmation = confirmation_of(&plan, &confirm_context(context, script_database))
        .map_err(|failure| CallError::new(failure.message))?;
    confirmation.steps = vec![ConfirmStep { text: drop.step().to_owned(), group: None, instead: None, go_on: None }];
    activate_tab(context).await;
    let feature = FeatureId::from(WRITES_FEATURE);
    let dialogs = &context.runner.ports().dialogs;
    let confirmed = {
        let _waiting = Waiting::start(context);
        tokio::select! {
            confirmed = dialogs.confirm(&feature, confirmation) => Some(confirmed),
            () = context.cancel.cancelled() => {
                // Stopped: the confirmation closes, and nothing is sent.
                dialogs.dismiss(&feature);
                None
            }
        }
    };
    let Some(confirmed) = confirmed.filter(|_| !context.cancel.is_cancelled()) else {
        return Err(CallError::new(cancelled_message(drop)));
    };
    let answer = if confirmed { DropAnswer::Confirmed } else { DropAnswer::Cancelled };
    context.runner.log(vec![
        LogEntry::new(LOG_SOURCE, LogKind::Info, answer_line(drop, answer))
            .on(Some(context.run.connection.to_string())),
    ]);
    if !confirmed {
        return Err(CallError::new(cancelled_message(drop)));
    }
    send(context, request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_counts {
        use super::*;

        #[test]
        fn are_read_from_numbers_and_from_their_extended_json() {
            assert_eq!(count_of(&json!(3)), Some(3));
            assert_eq!(count_of(&json!({ "$numberInt": "12" })), Some(12));
            assert_eq!(count_of(&json!({ "$numberLong": "9007199254740993" })), Some(9_007_199_254_740_993));
            assert_eq!(count_of(&json!({ "$numberDouble": "1.5" })), None);
            assert_eq!(count_of(&json!("3")), None);
        }
    }
}
