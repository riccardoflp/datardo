//! Ported from `src/main/schema.ts`
//!
//! What the schema area does in the core. The read of a sample (`schema.sample`, the app action `schema.read-sample`):
//! the count, then the documents, as the work the feature made says, then their analysis on a blocking thread
//! (`datardo_runner::workers`); the tab's sample in the app's state says when it starts and how it ends, so that the
//! Schema section shows it however it was started. And the filter a feature puts in the query bar of a collection tab
//! (`query.set-filter`, for `schema.filter-from-value`), which the window then shows there.

use crate::app_reads::{message_of, send};
use crate::services::Services;
use datardo_features::schema::sample::{SampleReply, SampleWork, count_of_reply, documents_request, parse};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_runner::workers::analyze_sample;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::Reply;
use datardo_shared::ids::TabId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::schema::{SampleEnd, SchemaEvent};

fn dispatch(services: &Services, event: SchemaEvent) {
    services.state.dispatch(AppEvent::Schema(event));
}

/// The tab's sample starts: its number, to end it with. What the state kept for the tabs closed is dropped first.
fn started(services: &Services, tab: Option<&TabId>) -> Option<u64> {
    let tab = tab?;
    let tabs = services.state.get().tabs.tabs.iter().map(|each| each.id.clone()).collect();
    dispatch(services, SchemaEvent::KeptFor { tabs });
    dispatch(services, SchemaEvent::SampleStarted { tab: tab.clone() });
    services.state.get().schema.samples.get(tab.as_str()).map(|sample| sample.number)
}

fn ended(services: &Services, tab: Option<&TabId>, number: Option<u64>, end: SampleEnd) {
    if let (Some(tab), Some(number)) = (tab, number) {
        dispatch(services, SchemaEvent::SampleEnded { tab: tab.clone(), number, end });
    }
}

/// Ends the tab's sample as cancelled when the read is dropped before it ended: the runner stops waiting for a
/// cancelled read at once, and the future of the read is then dropped without reaching its end.
struct CancelledOnDrop<'a> {
    services: &'a Services,
    tab: Option<&'a TabId>,
    number: Option<u64>,
    ended: bool,
}

impl CancelledOnDrop<'_> {
    fn end(mut self, end: SampleEnd) {
        self.ended = true;
        ended(self.services, self.tab, self.number, end);
    }
}

impl Drop for CancelledOnDrop<'_> {
    fn drop(&mut self) {
        if !self.ended {
            ended(self.services, self.tab, self.number, SampleEnd::Cancelled);
        }
    }
}

async fn read_and_analyze(
    services: &Services,
    work: &SampleWork,
    cancel: &CancellationToken,
) -> Result<SampleReply, Thrown> {
    let begun = services.now();
    let on = |request: &datardo_shared::engine_request::MongoRequest| ConnectionRequest {
        connection: work.connection.clone(),
        request: EngineRequest::Mongodb(request.clone()),
    };
    let count = count_of_reply(&send(services, &on(&work.count), cancel).await?);
    let reply = send(services, &on(documents_request(work, count)), cancel).await?;
    let documents = match reply {
        Json::Array(documents) => documents,
        _ => Vec::new(),
    };
    let summary = analyze_sample(documents, cancel.clone(), None).await?;
    let milliseconds = datardo_shared::js::math_round(services.now() - begun).max(0.0);
    Ok(SampleReply { count, summary, milliseconds })
}

/// `schema.read-sample` with the work of `schema.sample`: its reply, and the tab's sample in the state.
///
/// # Errors
/// Work that is not that of `schema.sample`, [`Thrown::Cancelled`], or the error of the read, which the read itself
/// fails with as well, so that the runner says so and the Log keeps it.
pub async fn read_sample(services: &Services, args: &Json, cancel: &CancellationToken) -> Result<Json, Thrown> {
    let work: SampleWork = serde_json::from_value(args.clone())
        .map_err(|error| Thrown::message(format!("schema.read-sample needs the work of schema.sample: {error}")))?;
    let tab = work.tab.as_ref();
    let number = started(services, tab);
    let guard = CancelledOnDrop { services, tab, number, ended: false };
    match read_and_analyze(services, &work, cancel).await {
        Ok(reply) => {
            let json = to_json(&reply);
            let result = parse(&[Reply::App(json.clone())], &Json::Null).unwrap_or(Json::Null);
            guard.end(SampleEnd::Read { result });
            Ok(json)
        }
        Err(error) => {
            let cancelled = cancel.is_cancelled() || error.is_cancelled();
            let end = if cancelled { SampleEnd::Cancelled } else { SampleEnd::Failed { message: message_of(&error) } };
            guard.end(end);
            Err(if cancelled { Thrown::cancelled() } else { error })
        }
    }
}

/// `query.set-filter` `{ tab, filter }`: the window shows the filter in the query bar of the tab, and it blinks once.
pub fn set_filter(services: &Services, args: &Json) {
    let given = crate::actions::fields(args);
    if let (Some(tab), Some(filter)) =
        (given.get("tab").and_then(Json::as_str), given.get("filter").and_then(Json::as_str))
    {
        dispatch(services, SchemaEvent::FilterSet { tab: TabId::from(tab), filter: filter.to_owned() });
    }
}
