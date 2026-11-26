//! Ported from `src/main/structure-reads.ts`
//!
//! The read of the two structures the page starts (`structure.read`, the app action `structure.read-both`): each side
//! read phase after phase as the feature says ([`request`], then [`next_requests`] with every reply so far, then
//! [`parse`]), both sides at the same time, the requests of one phase sent together (the indexes 8 at a time). A
//! request that fails is a reply of its own, which the feature reads as a failure; nothing is written and no document
//! is read. The work in progress says *Reading the structures… left 3 of 12 collections, right 5 of 9 collections*.

use crate::app_reads::{context, send};
use crate::search_run::SendRequest;
use crate::services::Services;
use crate::stores::lock;
use datardo_features::structure::read::{
    ReadProgress, StructureRead, next_requests, parse, read_json, read_progress, request,
};
use datardo_features::structure::text::show as show_text;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, ReadRequest};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::WorkChange;
use datardo_shared::target::Target;
use futures_util::future::join_all;
use std::sync::{Arc, Mutex};

/// The reply of a request, or its failure as `{ kind: "error", message, code? }`, which the feature reads.
async fn reply_of(send: &SendRequest, sent: ConnectionRequest, cancel: &CancellationToken) -> Result<Json, Thrown> {
    match send(sent, cancel.clone()).await {
        Ok(reply) => Ok(reply),
        Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
        // The read takes its failures as replies: `parse` says what each means (no search, no shard keys, an error).
        Err(error) => {
            let mut failure = JsonObject::new();
            failure.insert("kind".to_owned(), Json::from("error"));
            failure.insert("message".to_owned(), Json::from(error.text()));
            if let Some(code @ Json::Number(_)) = error.code() {
                failure.insert("code".to_owned(), code.clone());
            }
            Ok(Json::Object(failure))
        }
    }
}

/// Reads the structure of one side to its end, saying how far it is after each phase.
///
/// # Errors
/// [`Thrown::Cancelled`] when cancelled: every other failure is a reply the feature reads.
pub async fn read_structure(
    context: &Context,
    send: &SendRequest,
    side: &Json,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(Option<ReadProgress>) + Send + Sync),
) -> Result<StructureRead, Thrown> {
    let mut next = match request(context, side) {
        ReadRequest::Engine { requests, .. } => requests,
        _ => Vec::new(),
    };
    let mut replies = Vec::new();
    while !next.is_empty() {
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let sent = join_all(next.into_iter().map(|each| reply_of(send, each, cancel))).await;
        for reply in sent {
            replies.push(reply?);
        }
        on_progress(read_progress(&replies));
        next = next_requests(side, &replies);
    }
    Ok(parse(&replies, side))
}

fn side_text(progress: Option<ReadProgress>) -> String {
    progress.map_or_else(
        || show_text::UNKNOWN_PROGRESS.to_owned(),
        |known| show_text::progress(known.done as u64, known.total as u64),
    )
}

/// How far each side is.
#[derive(Default)]
struct Known {
    left: Option<ReadProgress>,
    right: Option<ReadProgress>,
}

fn say(progress: Option<&Progress>, known: &Known) {
    if let Some(progress) = progress {
        let detail = show_text::reading(&side_text(known.left), &side_text(known.right));
        progress(WorkChange { detail: Some(detail), ..WorkChange::default() });
    }
}

/// Reads both sides at the same time: `{ left, right }`, each a structure or the message of its failure.
///
/// # Errors
/// [`Thrown::Cancelled`] when cancelled.
pub async fn read_both(
    context: &Context,
    send: &SendRequest,
    args: &Json,
    cancel: &CancellationToken,
    progress: Option<Progress>,
) -> Result<Json, Thrown> {
    let known = Mutex::new(Known::default());
    say(progress.as_ref(), &lock(&known));
    let side = |name: &str| crate::actions::fields(args).get(name).cloned().unwrap_or(Json::Null);
    let (left_side, right_side) = (side("left"), side("right"));
    let told = |left: bool| {
        let known = &known;
        let progress = progress.clone();
        move |read: Option<ReadProgress>| {
            let mut known = lock(known);
            if left {
                known.left = read
            } else {
                known.right = read
            }
            say(progress.as_ref(), &known);
        }
    };
    let (on_left, on_right) = (told(true), told(false));
    let (left, right) = tokio::join!(
        read_structure(context, send, &left_side, cancel, &on_left),
        read_structure(context, send, &right_side, cancel, &on_right),
    );
    let (left, right) = (left?, right?);
    let mut both = JsonObject::new();
    both.insert("left".to_owned(), read_json(&left));
    both.insert("right".to_owned(), read_json(&right));
    Ok(Json::Object(both))
}

/// `structure.read-both` `{ left, right }`, through the connections' clients.
///
/// # Errors
/// [`Thrown::Cancelled`] when cancelled.
pub async fn read_both_sides(
    services: Arc<Services>,
    args: Json,
    cancel: CancellationToken,
    progress: Option<Progress>,
) -> Result<Json, Thrown> {
    let context = context(&services, "structure.read", Target::App);
    let sending = Arc::downgrade(&services);
    let send: SendRequest = Arc::new(move |request, cancel| {
        let services = sending.upgrade();
        Box::pin(async move {
            let Some(services) = services else { return Err(Thrown::cancelled()) };
            send(&services, &request, &cancel).await
        })
    });
    read_both(&context, &send, &args, &cancel, progress).await
}
