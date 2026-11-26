//! The app action `monitor.sharding` the tool `sharding_status` asks (`mcp.deployment-tools`): the reads of the
//! Sharding section through a mongos, one after the other as the section sends them on **Refresh** (a full read,
//! `parts/sharding_reading.rs › next_sharding_read`), then the recent events (`monitor.read-sharding-events`), each
//! started by `read` as the MCP server starts a feature, and the reply the tool writes (`sharding_reply.rs`). Every read
//! only reads: the balancer is never started or stopped. Ported from `src/main/sharding.ts`.

use super::advisor::read_result;
use datardo_features::mcp::tool::sharding::ShardingReply;
use datardo_features::mcp::tool::sharding_reply::sharding_reply;
use datardo_features::monitor::parts::failure::PartRead;
use datardo_features::monitor::parts::sharding_reading::{
    ShardingInput, next_sharding_read, nothing_sharded, sharding_of, with_sharding_reply,
};
use datardo_features::monitor::read_sharding_events::ShardingEvent;
use datardo_runner::Thrown;
use datardo_runner::ports::PortFuture;
use datardo_shared::bridge::IntentResult;
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::Json;
use serde_json::json;

/// Starts a Read of the Monitor page on a connection, as the MCP server starts a feature.
pub type StartMonitorRead<'a> = &'a (dyn Fn(FeatureId, Json, ConnectionId) -> PortFuture<'static, IntentResult> + Sync);

/// The events read when the tool does not say how many: 20.
const DEFAULT_EVENTS: f64 = 20.0;

/// `monitor.sharding` `{ connection, events }`: the cluster read in full through a mongos, and its recent events.
///
/// # Errors
/// When the connection is missing, a read did not answer, or the server is not a mongos.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub async fn sharding_for_tool(args: &Json, read: StartMonitorRead<'_>, now: f64) -> Result<ShardingReply, Thrown> {
    let Some(named) = args.get("connection").and_then(Json::as_str).filter(|named| !named.is_empty()) else {
        return Err(Thrown::message("monitor.sharding needs { connection }."));
    };
    let connection = ConnectionId::from(named);
    let most = args.get("events").and_then(Json::as_f64).unwrap_or(DEFAULT_EVENTS);
    let input = ShardingInput { connection: connection.clone(), full: true, at: now };
    let mut progress = nothing_sharded();
    while let Some(step) = next_sharding_read(&input, &progress) {
        let result = read(FeatureId::from("monitor.read-sharding"), step, connection.clone()).await;
        progress = with_sharding_reply(progress, read_result(result)?);
    }
    let sharded = sharding_of(&progress);
    if let Some(PartRead::Failed { failure }) = sharded.server {
        return Err(Thrown::message(failure.message));
    }
    let Some(cluster) = sharded.cluster else {
        return Err(Thrown::message("the server is not a mongos"));
    };
    let events: Option<PartRead<Vec<ShardingEvent>>> = if most == 0.0 {
        None
    } else {
        let args = json!({ "connection": connection.as_str(), "text": "", "show": "balancer" });
        Some(read_result(read(FeatureId::from("monitor.read-sharding-events"), args, connection).await)?)
    };
    let most = if most.is_finite() && most > 0.0 { most as usize } else { 0 };
    sharding_reply(&cluster, events.as_ref(), most).map_err(|failure| Thrown::message(failure.message))
}
