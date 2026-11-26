//! The runner's ports as the application wires them (`runnerPorts` of `src/main/index.ts`): the engines of
//! `datardo-engines`, whose replies and errors map one to one onto the runner's, and the connections as the core holds
//! them, for the guard and the messages.

use crate::connections::{connection_name, is_read_only};
use crate::services::Services;
use datardo_runner::Thrown;
use datardo_runner::ports::{
    CancellationToken, Connections, EngineReply, Engines, FedBatch, FeedReader, Feeds, PortFuture,
};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feed::{DocumentsFeed, FeedBatches};
use datardo_shared::ids::ConnectionId;
use std::sync::{Arc, Weak};

/// The engines, for the runner.
pub struct EnginesPort(pub Arc<datardo_engines::Engines>);

/// A reply of the engines as the runner's.
#[must_use]
pub fn reply_of(reply: datardo_engines::EngineReply) -> EngineReply {
    match reply {
        datardo_engines::EngineReply::Mongo(json) => EngineReply::Mongo(json),
        datardo_engines::EngineReply::Redis(reply) => EngineReply::Redis(reply),
        datardo_engines::EngineReply::Console(answer) => EngineReply::Console(answer),
    }
}

impl Engines for EnginesPort {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        Box::pin(async move {
            match self.0.send(request, cancel).await {
                Ok(reply) => Ok(reply_of(reply)),
                // What a cancel stopped is a cancel, whatever the engine said of it (`runner.cancel`).
                Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
                Err(error) => Err(Thrown::Error(error.to_json())),
            }
        })
    }
}

/// The connections, for the guard (R5.2) and the messages.
pub struct ConnectionsPort(pub Weak<Services>);

impl Connections for ConnectionsPort {
    fn is_read_only(&self, connection: &ConnectionId) -> bool {
        self.0.upgrade().is_some_and(|services| is_read_only(&services, connection))
    }

    fn name(&self, connection: &ConnectionId) -> String {
        self.0.upgrade().map_or_else(|| connection.to_string(), |services| connection_name(&services, connection))
    }

    fn is_connected(&self, connection: &ConnectionId) -> bool {
        self.0.upgrade().is_some_and(|services| services.engines.is_connected(connection))
    }
}

/// The feeds of fed steps until the app's transfer feeds are ported (`src/main/transfer-feeds.ts`): every reading
/// fails at once, so a plan with fed steps stops at its first one with nothing written.
pub struct NotPortedFeeds;

/// A reading that fails with its one error.
struct FailedReading(Option<Thrown>);

impl FeedReader for FailedReading {
    fn next(&mut self) -> PortFuture<'_, Option<Result<FedBatch, Thrown>>> {
        let error = self.0.take();
        Box::pin(async move { error.map(Err) })
    }
}

impl Feeds for NotPortedFeeds {
    fn read(
        &self,
        _feeds: Vec<DocumentsFeed>,
        _batches: FeedBatches,
        _cancel: CancellationToken,
    ) -> Box<dyn FeedReader> {
        Box::new(FailedReading(Some(Thrown::message("Not yet ported: feeds"))))
    }
}
