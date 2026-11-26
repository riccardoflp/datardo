//! Ported from `src/features/mcp/tool/program.ts`
//! How a tool of the MCP server is written as a pure function that reads in rounds.
//!
//! A tool is written as straight code: it calls `session.send(requests)?` and gets the replies, `session.app(action,
//! args)?` and gets the main process's reply. It is run again from the start for each round, with the replies of the
//! rounds before: a round whose replies are in is answered at once, and the first round whose replies are not yet in
//! stops the run and becomes the step returned. The code reads no clock and draws nothing at random, so each run takes
//! the same path up to where the last one stopped. A sentence for the model is returned as [`Stop::Problem`] (a
//! `ToolProblem` thrown in TypeScript), with `?` carrying it up to [`step_of`].

use crate::mcp::output_limits::{MAX_OUTPUT, truncated};
use crate::mcp::read_data::{error_text, mcp_settings};
use crate::mcp::types::{ToolArguments, ToolCall, ToolStep, failed_reply};
use crate::runner::error::without_secrets;
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::json::Json;

/// Why a tool's run stops before its answer: the round it waits for, the sentence it gives the model, or a failure
/// that is not the tool's (what TypeScript threw as any other error).
#[derive(Clone, PartialEq, Debug)]
pub enum Stop {
    /// The run stopped at a round whose replies are not in yet: the step to return.
    Waiting(ToolStep),
    /// A sentence the model gets with `isError: true` (`ToolProblem`).
    Problem(String),
    /// Any other error: the call fails.
    Failure(Failure),
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

/// A sentence for the model, as a [`Stop`]: `return Err(problem("…"))`.
#[must_use]
pub fn problem(sentence: impl Into<String>) -> Stop {
    Stop::Problem(sentence.into())
}

/// What a part of a tool returns: its value, or why the run stops.
pub type ToolResult<T> = Result<T, Stop>;

/// How many rounds a tool may ask for, so that a mistake cannot loop forever.
pub const MOST_ROUNDS: usize = 60;

/// A reply that is not there (`undefined` in TypeScript), as `null`.
static MISSING: Json = Json::Null;

/// The reply at `index`, `null` when there is none.
#[must_use]
pub fn reply_at(replies: &[Json], index: usize) -> &Json {
    replies.get(index).unwrap_or(&MISSING)
}

/// What a tool is given: its context, its arguments, and the way to read.
#[derive(Debug)]
pub struct ToolSession<'a> {
    /// The context of the call.
    pub context: &'a Context,
    /// The arguments of the call.
    pub args: &'a ToolArguments,
    rounds: &'a [Vec<Json>],
    round: usize,
    read_data: bool,
}

impl<'a> ToolSession<'a> {
    /// The session of a call, at its first round.
    #[must_use]
    pub fn new(context: &'a Context, call: &'a ToolCall) -> Self {
        let read_data = mcp_settings(&context.state.settings).read_data;
        Self { context, args: &call.arguments, rounds: &call.rounds, round: 0, read_data }
    }

    fn next(&mut self, step: ToolStep) -> ToolResult<&'a [Json]> {
        let replies = self.rounds.get(self.round);
        self.round += 1;
        if self.round > MOST_ROUNDS {
            return Err(problem(format!("The tool asked more than {MOST_ROUNDS} times.")));
        }
        replies.map(Vec::as_slice).ok_or(Stop::Waiting(step))
    }

    /// The replies of the requests, in their order, once they are in; a failed request gives a `FailedReply`. A
    /// server's error quotes the values it failed on: with `datardo.mcp.readData` off, every tool reads only its code.
    ///
    /// # Errors
    /// [`Stop::Waiting`] when the replies are not in yet; [`Stop::Problem`] past [`MOST_ROUNDS`].
    pub fn send(&mut self, requests: Vec<ConnectionRequest>) -> ToolResult<Vec<Json>> {
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        let read_data = self.read_data;
        let replies = self.next(ToolStep::Send { requests })?;
        Ok(replies.iter().map(|reply| told(reply, read_data)).collect())
    }

    /// The main process's reply to an app action (`MCP_ACTIONS`); `None` when the round has no reply.
    ///
    /// # Errors
    /// [`Stop::Waiting`] when the reply is not in yet; [`Stop::Problem`] past [`MOST_ROUNDS`].
    pub fn app(&mut self, action: &str, args: Json) -> ToolResult<Option<Json>> {
        let replies = self.next(ToolStep::App { action: action.to_owned(), args })?;
        Ok(replies.first().cloned())
    }
}

/// A reply as the tool reads it: a failure's message without the server's text when `read_data` is off.
fn told(reply: &Json, read_data: bool) -> Json {
    let (Some(failure), Json::Object(record)) = (failed_reply(reply), reply) else {
        return reply.clone();
    };
    let mut record = record.clone();
    record.insert("message".to_owned(), Json::String(error_text(&failure, read_data)));
    Json::Object(record)
}

/// The step of a tool's run: what it needs next, or its answer cut at `MAX_OUTPUT`, or its sentence of failure.
///
/// # Errors
/// The failure of a run that ended with [`Stop::Failure`].
pub fn step_of(
    run: impl FnOnce(&mut ToolSession<'_>) -> ToolResult<String>,
    context: &Context,
    call: &ToolCall,
) -> Result<ToolStep, Failure> {
    let mut session = ToolSession::new(context, call);
    match run(&mut session) {
        Ok(text) => Ok(ToolStep::Answer { text: truncated(&text, MAX_OUTPUT) }),
        // Both are how the tool ends a run on purpose: what it needs next, or the sentence it gives the model.
        Err(Stop::Waiting(step)) => Ok(step),
        Err(Stop::Problem(message)) => {
            Ok(ToolStep::Fail { message: truncated(&without_secrets(&message), MAX_OUTPUT) })
        }
        Err(Stop::Failure(failure)) => Err(failure),
    }
}

/// The reply, or the failure of its request as the tool's sentence: `<prefix><the server's message>`.
///
/// # Errors
/// [`Stop::Problem`] when the reply is a failure.
pub fn reply_or_problem<'a>(reply: &'a Json, prefix: &str) -> ToolResult<&'a Json> {
    match failed_reply(reply) {
        Some(failure) => Err(problem(format!("{prefix}{}", without_secrets(&failure.message)))),
        None => Ok(reply),
    }
}
