//! The app action `advisor.analyze` the tool `index_advice` asks (`mcp.performance-tools`): the reads of the Index
//! advisor for a database or one collection, one after the other as `advisor.show` sends them (`parts/reading.rs ›
//! next_read`), each started by `read` as the MCP server starts a feature, then the advice of what they gave
//! (`advice_reply.rs`). Every read only reads; nothing is changed. Ported from `src/main/advisor.ts`.

use datardo_features::advisor::parts::reading::{
    AnalysisInput, AnalysisProgress, AnalysisRead, NOTHING_READ, analysis_of, next_read, with_reply,
    with_slow_operations,
};
use datardo_features::advisor::types::Scope;
use datardo_features::mcp::tool::advice::AdvisorReply;
use datardo_features::mcp::tool::advice_reply::advisor_reply;
use datardo_runner::Thrown;
use datardo_runner::ports::PortFuture;
use datardo_shared::bridge::IntentResult;
use datardo_shared::feature::ReadNeed;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde::de::DeserializeOwned;

/// Starts a read of the analysis on a connection, as the MCP server starts a feature.
pub type StartRead<'a> = &'a (dyn Fn(ReadNeed, ConnectionId) -> PortFuture<'static, IntentResult> + Sync);

fn text_of<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Json::as_str).filter(|text| !text.is_empty())
}

/// The analysis input of `{ connection, database, collection? }`.
fn input_of(args: &Json) -> Result<AnalysisInput, Thrown> {
    let (Some(connection), Some(database)) = (text_of(args, "connection"), text_of(args, "database")) else {
        return Err(Thrown::message("advisor.analyze needs { connection, database }."));
    };
    let scope = match text_of(args, "collection") {
        None => Scope::Database { database: database.to_owned() },
        Some(collection) => Scope::Collection { database: database.to_owned(), collection: collection.to_owned() },
    };
    Ok(AnalysisInput { connection: ConnectionId::from(connection), scope, fallback: database.to_owned() })
}

/// The result of a read, or why there is none: its message when it failed or was refused.
pub fn read_result<T: DeserializeOwned>(result: IntentResult) -> Result<T, Thrown> {
    match result {
        IntentResult::Read { result } => {
            serde_json::from_value(result).map_err(|error| Thrown::message(error.to_string()))
        }
        IntentResult::Failed { message, .. } | IntentResult::Refused { message, .. } => Err(Thrown::message(message)),
        IntentResult::Done | IntentResult::Cancelled => Err(Thrown::message("nothing was read")),
    }
}

/// `advisor.analyze` `{ connection, database, collection? }`: the reads of the scope, then its advice.
///
/// # Errors
/// When the arguments are missing, a read did not answer, or the collections could not be listed.
pub async fn analyze_for_tool(args: &Json, read: StartRead<'_>, now: f64) -> Result<AdvisorReply, Thrown> {
    let input = input_of(args)?;
    let mut progress: AnalysisProgress = NOTHING_READ;
    while let Some(need) = next_read(&input, &progress) {
        let slow = need.key == "slow";
        let result = read(need, input.connection.clone()).await;
        progress = if slow {
            with_slow_operations(progress, read_result(result)?)
        } else {
            with_reply(progress, read_result(result)?)
        };
    }
    match analysis_of(&input, &progress) {
        None => Err(Thrown::message("the indexes and the slow operations could not all be read")),
        Some(AnalysisRead::Failed { message }) => Err(Thrown::message(message)),
        Some(AnalysisRead::Read { indexes, slow }) => Ok(advisor_reply(&indexes, &slow, now)),
    }
}
