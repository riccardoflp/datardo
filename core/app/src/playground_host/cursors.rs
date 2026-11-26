//! Ported from `src/main/playground/cursors.ts`
//!
//! The reads of a script's cursors, as the core answers them (`playground.runtime`): the driver's cursor is opened at
//! the first read with the cursor's shape and kept between reads (`next`, `hasNext`, `forEach`), and closed once read
//! to its end, or when the run ends. `count` of a `find` counts on the server the documents that match its filter;
//! `itcount` reads what is left and counts it.

use super::run_context::{CallError, RunContext, database_request, send, send_with, session_of};
use crate::stores::lock;
use datardo_features::playground::runtime::calls::{CursorCall, CursorOf, PlaygroundCall, find_arguments};
use datardo_runner::ports::CancellationToken;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// How many documents one read takes at most, as the engine gives them.
const BATCH: u64 = 1000;

/// What one read of a cursor gave.
struct Read {
    documents: Vec<Json>,
    exhausted: bool,
}

impl Read {
    /// The read as the script is given it: `{ documents, exhausted }`.
    fn to_json(&self) -> Json {
        json!({ "documents": self.documents, "exhausted": self.exhausted })
    }
}

/// A request on the cursor's collection (or database), in the session of the call.
fn request_on(
    context: &RunContext,
    cursor: &CursorCall,
    call: &PlaygroundCall,
    method: &str,
    arguments: Vec<Json>,
) -> Result<MongoRequest, CallError> {
    Ok(MongoRequest {
        database: cursor.database.clone(),
        collection: cursor.collection.clone(),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: session_of(context, call.session)?,
    })
}

/// `value ?? fallback`: nothing and null are the fallback.
fn or(value: Option<&Json>, fallback: Json) -> Json {
    match value {
        None | Some(Json::Null) => fallback,
        Some(value) => value.clone(),
    }
}

/// The arguments the engine opens the cursor with: `[filter, options]` or `[pipeline, options]`.
pub(crate) fn engine_arguments(cursor: &CursorCall) -> [Json; 2] {
    let empty = || Json::Object(JsonObject::new());
    match cursor.of {
        CursorOf::Find => {
            let given = find_arguments(&cursor.arguments);
            [or(given.first(), empty()), or(given.get(1), empty())]
        }
        CursorOf::Aggregate => {
            [or(cursor.arguments.first(), Json::Array(Vec::new())), or(cursor.arguments.get(1), empty())]
        }
    }
}

/// The engine's cursor of the script's cursor, opened at its first read.
async fn opened(context: &RunContext, cursor: &CursorCall, call: &PlaygroundCall) -> Result<String, CallError> {
    if let Some(kept) = lock(&context.cursors).get(&cursor.id).cloned() {
        return Ok(kept);
    }
    let of = match cursor.of {
        CursorOf::Find => "find",
        CursorOf::Aggregate => "aggregate",
    };
    let shape: Vec<Json> =
        cursor.shape.iter().map(|step| json!({ "method": step.method, "arguments": step.arguments })).collect();
    let arguments = vec![Json::from(of), Json::Array(engine_arguments(cursor).to_vec()), Json::Array(shape)];
    let reply = send(context, request_on(context, cursor, call, "openCursor", arguments)?).await?;
    let Some(id) = reply.get("cursor").and_then(Json::as_str).map(str::to_owned) else {
        return Err(CallError::new("The cursor could not be opened."));
    };
    lock(&context.cursors).insert(cursor.id, id.clone());
    Ok(id)
}

/// Closes a cursor of the run and forgets it; a cursor already gone on the server is gone all the same.
pub(crate) async fn close_cursor(
    context: &RunContext,
    number: u64,
    cancel: &CancellationToken,
) -> Result<(), CallError> {
    let id = lock(&context.cursors).remove(&number);
    if let Some(id) = id {
        let request = database_request(&context.run.database, "closeCursor", vec![Json::from(id)]);
        send_with(context, request, cancel).await?;
    }
    Ok(())
}

/// Reads at most `count` documents of the cursor; one read to its end closes it.
async fn next(
    context: &RunContext,
    call: &PlaygroundCall,
    cursor: &CursorCall,
    count: Json,
) -> Result<Read, CallError> {
    let id = opened(context, cursor, call).await?;
    let reply = send(context, request_on(context, cursor, call, "cursorNext", vec![Json::from(id), count])?).await?;
    let documents = reply.get("documents").and_then(Json::as_array).cloned().unwrap_or_default();
    let read = Read { documents, exhausted: reply.get("exhausted") != Some(&Json::Bool(false)) };
    if read.exhausted {
        close_cursor(context, cursor.id, &context.cancel).await?;
    }
    Ok(read)
}

/// Every document left in the cursor.
async fn all(context: &RunContext, call: &PlaygroundCall, cursor: &CursorCall) -> Result<Vec<Json>, CallError> {
    let mut documents = Vec::new();
    loop {
        let read = next(context, call, cursor, Json::from(BATCH)).await?;
        documents.extend(read.documents);
        if read.exhausted {
            return Ok(documents);
        }
    }
}

/// `count()`: the documents that match a `find`'s filter, or those its pipeline gives, counted on the server.
async fn counted(context: &RunContext, call: &PlaygroundCall, cursor: &CursorCall) -> Result<Json, CallError> {
    let [first, options] = engine_arguments(cursor);
    if cursor.of == CursorOf::Find {
        return send(context, request_on(context, cursor, call, "countDocuments", vec![first])?).await;
    }
    let mut stages = match first {
        Json::Array(stages) => stages,
        _ => Vec::new(),
    };
    stages.push(json!({ "$count": "n" }));
    let reply =
        send(context, request_on(context, cursor, call, "aggregate", vec![Json::Array(stages), options])?).await?;
    let first = reply.as_array().and_then(|all| all.first()).and_then(|first| first.get("n")).cloned();
    Ok(first.unwrap_or_else(|| json!({ "$numberInt": "0" })))
}

/// The number given to `toArray(n)` or `next(n)`, when it is a number above 0.
fn number_argument(call: &PlaygroundCall) -> Option<Json> {
    call.arguments.first().filter(|first| first.as_f64().is_some_and(|number| number > 0.0)).cloned()
}

/// Answers a read of a cursor: `toArray` (all, or the first `n` for the result of a run), `next`, a count, explain.
pub(crate) async fn cursor_call(context: &RunContext, call: &PlaygroundCall) -> Result<Json, CallError> {
    let Some(cursor) = &call.cursor else {
        return Err(CallError::new(format!("cursor.{}() needs a cursor.", call.method)));
    };
    match call.method.as_str() {
        "toArray" => {
            let Some(most) = number_argument(call) else {
                return Ok(Json::Array(all(context, call, cursor).await?));
            };
            let read = next(context, call, cursor, most).await?;
            close_cursor(context, cursor.id, &context.cancel).await?;
            Ok(Json::Array(read.documents))
        }
        "next" => {
            let count = number_argument(call).unwrap_or_else(|| Json::from(1));
            Ok(next(context, call, cursor, count).await?.to_json())
        }
        "count" => counted(context, call, cursor).await,
        "itcount" => Ok(Json::from(all(context, call, cursor).await?.len())),
        "explain" => {
            let id = opened(context, cursor, call).await?;
            let verbosity = call.arguments.first().and_then(Json::as_str).unwrap_or("queryPlanner").to_owned();
            let arguments = vec![Json::from(id), Json::from(verbosity)];
            send(context, request_on(context, cursor, call, "cursorExplain", arguments)?).await
        }
        _ => Err(CallError::new(format!("cursor.{}() is not available on this cursor", call.method))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_features::playground::runtime::calls::CursorShape;

    fn cursor(of: CursorOf, arguments: Vec<Json>) -> CursorCall {
        CursorCall {
            id: 1,
            of,
            database: "shop".into(),
            collection: Some("orders".into()),
            arguments,
            shape: vec![CursorShape { method: "sort".into(), arguments: vec![json!({ "total": -1 })] }],
        }
    }

    mod the_cursors {
        use super::*;

        #[test]
        fn open_a_find_with_its_filter_and_its_projection_among_the_options() {
            let found = cursor(CursorOf::Find, vec![json!({ "status": "paid" }), json!({ "total": 1 })]);
            assert_eq!(
                engine_arguments(&found),
                [json!({ "status": "paid" }), json!({ "projection": { "total": 1 } })]
            );
            let bare = cursor(CursorOf::Find, vec![]);
            assert_eq!(engine_arguments(&bare), [json!({}), json!({})]);
        }

        #[test]
        fn open_an_aggregate_with_its_pipeline_and_its_options() {
            let aggregated = cursor(CursorOf::Aggregate, vec![json!([{ "$match": {} }])]);
            assert_eq!(engine_arguments(&aggregated), [json!([{ "$match": {} }]), json!({})]);
            let bare = cursor(CursorOf::Aggregate, vec![Json::Null]);
            assert_eq!(engine_arguments(&bare), [json!([]), json!({})]);
        }
    }
}
