//! What the reads the core makes for the app actions of the pages share (`history.read`, `compare.compare`,
//! `schema.read-sample`, the searches): a request sent through the connections' clients, its reply as the JSON the
//! TypeScript engine gave and its error as the fields the TypeScript error carried; the context of a feature as the
//! core makes it outside the runner; and the requests of a Read's start sent one after the other.

use crate::connections::thrown;
use crate::ports::{EnginesPort, reply_of};
use crate::services::Services;
use datardo_features::runner::kill::carries_run_comment;
use datardo_runner::Thrown;
use datardo_runner::kill::send_killing;
use datardo_runner::ports::{CancellationToken, Engines, StateHolder};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, Outcome, ReadRequest, ReadStart, StartedBy};
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use std::sync::Arc;
use std::time::Duration;

/// How long a cursor is given to close once its read no longer needs it.
pub const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// Sends a request on its connection: the reply as the JSON the TypeScript engine gave, or the error's fields; what a
/// cancel stopped is a cancel, whatever the engine said of it (`runner.cancel`).
///
/// # Errors
/// [`Thrown::Cancelled`], or the engine's error without secrets.
pub async fn send(
    services: &Services,
    request: &ConnectionRequest,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    if cancel.is_cancelled() {
        return Err(Thrown::cancelled());
    }
    if carries_run_comment(&request.request) {
        // The read of a sample: sent with the comment of its run, and its operations killed when it is cancelled.
        let engines: Arc<dyn Engines> = Arc::new(EnginesPort(Arc::clone(&services.engines)));
        return send_killing(&engines, request, cancel).await.map(|reply| reply.to_json());
    }
    match services.engines.send(request, cancel).await {
        Ok(reply) => Ok(reply_of(reply).to_json()),
        Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
        Err(error) => Err(thrown(&error)),
    }
}

/// Sends a request that ends a read (`closeCursor`) with a cancel of its own, given at most [`CLOSE_WAIT`]; what it
/// answers changes nothing.
pub async fn send_to_close(services: &Services, request: &ConnectionRequest) {
    let cancel = CancellationToken::new();
    let _ = tokio::time::timeout(CLOSE_WAIT, services.engines.send(request, &cancel)).await;
}

/// The context of a feature the core calls itself, started by the user, on `target`.
#[must_use]
pub fn context(services: &Services, feature: &str, target: Target) -> Context {
    Context {
        feature: feature.into(),
        now: services.now(),
        platform: services.platform,
        started_by: StartedBy::User,
        place: None,
        target,
        state: services.state.get(),
        zone: services.zone,
    }
}

/// What the requests of a Read's start gave: their replies in order, or the refusal the feature gave instead.
#[derive(Clone, PartialEq, Debug)]
pub enum Sent {
    /// The replies.
    Replies(Vec<Json>),
    /// The refusal.
    Refused {
        /// Its code.
        code: String,
        /// Its message.
        message: String,
    },
}

/// Sends the requests of a Read's start one after the other.
///
/// # Errors
/// The first request that fails, or a start that asks for something other than requests to engines.
pub async fn send_all(services: &Services, start: ReadStart, cancel: &CancellationToken) -> Result<Sent, Thrown> {
    let requests = match start {
        ReadStart::Outcome(Outcome::Refuse { code, message }) => {
            return Ok(Sent::Refused { code: code.to_string(), message });
        }
        ReadStart::Request(ReadRequest::Engine { requests, .. }) => requests,
        _ => return Err(Thrown::message("The read asked for something it cannot send.")),
    };
    let mut replies = Vec::with_capacity(requests.len());
    for request in &requests {
        replies.push(send(services, request, cancel).await?);
    }
    Ok(Sent::Replies(replies))
}

/// The message of an error as a page shows it: without the secrets a server could have repeated (`withoutSecrets`).
#[must_use]
pub fn message_of(error: &Thrown) -> String {
    datardo_features::runner::error::without_secrets(&error.text())
}

/// A text field the action needs, not empty.
///
/// # Errors
/// *The action needs `name`.* when it is missing or empty.
pub fn needed_text<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    match crate::actions::text(args, name) {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(Thrown::message(format!("The action needs {name}."))),
    }
}
