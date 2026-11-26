//! Ported from `src/main/watch-streams.ts`
//!
//! The change streams of the Watch changes pages (`watch.stream`), kept open in the core, one for each tab, and the
//! app steps of the page's controls. A stream asks the server again each time it answers; the change events it gives
//! go to the page's state (the part `watch` of the app's state), together, at most once every 150 milliseconds. The
//! window never holds a stream: it draws the pages from the state and starts the controls through the bridge.
//!
//! - `watch.open-stream` (the read `watch.stream`): closes the stream the page had, opens the new one and answers once
//!   the server answered for the first time;
//! - `watch.close-stream`, `watch.pause`, `watch.clear` and `watch.remember`: the app steps of `watch.stop`,
//!   `watch.pause`, `watch.clear` and the toggles, the search and the filter of the page.
//!
//! A page opens with its tab, and its stream opens by itself then (not for a tab restored at start: `tab.restore`);
//! closing the tab closes the stream and its cursor on the server. Nothing is written to a deployment.

use crate::actions::{action, at_once, fields};
use crate::connections::thrown;
use crate::ports::reply_of;
use crate::services::{Services, spawn};
use crate::stores::lock;
use crate::watch_facts::{failed_message, memory_of_tab, tab_of, watched_of_tab};
use datardo_features::watch::page::remember::memory_change;
use datardo_features::watch::show::{pre_images_request, records_pre_images};
use datardo_features::watch::stream::{
    FLUSH_MS, StreamArgs, StreamBatch, StreamFrom, batch_of, request, stream_args, stream_args_json, stream_args_of,
};
use datardo_features::watch::visible_events::MOST_EVENTS;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Outcome, ReadRequest, ReadStart, StartedBy};
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{Tab, TabMemory, TabsEvent};
use datardo_shared::state::watch::{PageMessage, WatchEvent, WatchMemoryChange, WatchPage, WatchPageEvent, Watched};
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

/// What changes of a stream kept open while it runs.
#[derive(Default)]
struct Moving {
    /// Set once the stream is being closed: no more asking.
    closing: bool,
    cursor: Option<String>,
    /// The number of the next change event.
    next: u64,
    /// The change events received and not yet handed to the page.
    pending: Vec<WatchEvent>,
    token: Option<Json>,
    /// The token last handed to the page.
    handed: Option<Json>,
    /// When the change events were last handed to the page, and the timer of the next time.
    flushed_at: f64,
    timer: Option<JoinHandle<()>>,
}

/// A stream kept open for a tab.
struct Kept {
    /// Which opening of the tab's stream this is: a stream closed and opened again is another.
    id: u64,
    tab: String,
    connection: ConnectionId,
    database: String,
    args: StreamArgs,
    /// Stops the opening of the stream when the read that opens it is cancelled, and every question to the server.
    cancel: CancellationToken,
    /// Held while a question is in flight to the server: the stream waits for it before closing its cursor.
    asking: tokio::sync::Mutex<()>,
    moving: Mutex<Moving>,
}

/// The streams of the pages, by tab.
#[derive(Default)]
pub struct WatchStreams {
    kept: Mutex<HashMap<String, Arc<Kept>>>,
    openings: AtomicU64,
}

impl WatchStreams {
    /// Whether a tab's stream is open.
    #[must_use]
    pub fn is_open(&self, tab: &str) -> bool {
        lock(&self.kept).contains_key(tab)
    }

    /// The tabs whose streams are open.
    #[must_use]
    pub fn open_tabs(&self) -> Vec<String> {
        lock(&self.kept).keys().cloned().collect()
    }

    fn current(&self, kept: &Kept) -> bool {
        lock(&self.kept).get(&kept.tab).is_some_and(|now| now.id == kept.id)
    }

    fn get(&self, tab: &str) -> Option<Arc<Kept>> {
        lock(&self.kept).get(tab).cloned()
    }

    /// Forgets a stream, when it is still the tab's.
    fn forget(&self, kept: &Kept) {
        let mut all = lock(&self.kept);
        if all.get(&kept.tab).is_some_and(|now| now.id == kept.id) {
            all.remove(&kept.tab);
        }
    }
}

/// What the read `watch.stream` answers: whether the stream is open.
fn opened_stream(open: bool, message: Option<String>) -> Json {
    let mut answer = JsonObject::new();
    answer.insert("open".to_owned(), Json::Bool(open));
    if let Some(message) = message {
        answer.insert("message".to_owned(), Json::from(message));
    }
    Json::Object(answer)
}

fn dispatch(services: &Services, event: WatchPageEvent) {
    services.state.dispatch(AppEvent::Watch(event));
}

fn page_of(services: &Services, tab: &str) -> Option<WatchPage> {
    services.state.get().watch.get(tab).cloned()
}

fn context(services: &Services, tab: &str) -> Context {
    Context {
        feature: "watch.stream".into(),
        now: services.now(),
        platform: services.platform,
        started_by: StartedBy::User,
        place: None,
        target: Target::Tab { tab: TabId::from(tab) },
        state: services.state.get(),
        zone: services.zone,
    }
}

/// Hands the change events received to the page, with the last resume token; with nothing new, only when `always`
/// (the first answer of the server, which makes the page say **Watching**).
fn flush(services: &Services, kept: &Kept, invalidated: bool, always: bool) {
    let handed = {
        let mut moving = lock(&kept.moving);
        if let Some(timer) = moving.timer.take() {
            timer.abort();
        }
        if moving.pending.is_empty() && moving.token == moving.handed && !invalidated && !always {
            return;
        }
        moving.flushed_at = services.now();
        let token = moving.token.clone();
        moving.handed = token;
        (std::mem::take(&mut moving.pending), moving.token.clone())
    };
    let (events, resume_token) = handed;
    dispatch(services, WatchPageEvent::Received { tab: kept.tab.clone(), events, resume_token, invalidated });
}

/// Hands the change events to the page now, or once 150 milliseconds have passed since the last time.
fn schedule(services: &Arc<Services>, kept: &Arc<Kept>) {
    let mut moving = lock(&kept.moving);
    if moving.timer.is_some() || moving.pending.is_empty() {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let since = moving.flushed_at + FLUSH_MS as f64 - services.now();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wait = Duration::from_millis(since.max(0.0) as u64);
    let weak = Arc::downgrade(services);
    let flushed = Arc::clone(kept);
    moving.timer = spawn(async move {
        tokio::time::sleep(wait).await;
        let Some(services) = weak.upgrade() else { return };
        lock(&flushed.moving).timer = None;
        if services.watch.current(&flushed) {
            flush(&services, &flushed, false, false);
        }
    });
}

/// Sends a request on a connection's own client, its reply as the JSON the TypeScript engine gave.
async fn send(
    services: &Services,
    connection: &ConnectionId,
    sent: MongoRequest,
    cancel: &CancellationToken,
) -> Result<Json, Thrown> {
    let request = ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(sent) };
    match services.engines.send(&request, cancel).await {
        Ok(reply) => Ok(reply_of(reply).to_json()),
        Err(error) => Err(thrown(&error)),
    }
}

/// A method of the database the stream is on: what the engine keeps of its stream.
fn method_of(database: &str, method: &str, arguments: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// Asks the server for the change events that came, and takes them; whether the stream was invalidated.
async fn take(services: &Services, kept: &Kept) -> Result<bool, Thrown> {
    let _asking = kept.asking.lock().await;
    let cursor = lock(&kept.moving).cursor.clone().unwrap_or_default();
    let sent = method_of(
        &kept.database,
        "changeStreamNext",
        vec![Json::from(cursor), json!({ "$numberInt": MOST_EVENTS.to_string() })],
    );
    let reply = send(services, &kept.connection, sent, &kept.cancel).await?;
    let mut moving = lock(&kept.moving);
    let StreamBatch::Events { events, resume_token, invalidated } = batch_of(Some(&reply), moving.next, services.now())
    else {
        return Ok(false);
    };
    moving.next += events.len() as u64;
    moving.pending.extend(events);
    if resume_token.is_some() {
        moving.token = resume_token;
    }
    Ok(invalidated)
}

/// Asks again each time the server answers, until the stream is closed, invalidated or fails.
async fn ask_again(services: Arc<Services>, kept: Arc<Kept>) {
    while !lock(&kept.moving).closing {
        match take(&services, &kept).await {
            Ok(invalidated) => {
                if !services.watch.current(&kept) {
                    return;
                }
                if invalidated {
                    end(&services, &kept).await;
                    flush(&services, &kept, true, false);
                    return;
                }
                schedule(&services, &kept);
            }
            Err(error) => {
                if lock(&kept.moving).closing || !services.watch.current(&kept) {
                    return;
                }
                end(&services, &kept).await;
                flush(&services, &kept, false, false);
                dispatch(&services, WatchPageEvent::Failed { tab: kept.tab.clone(), message: failed_message(&error) });
                return;
            }
        }
    }
}

/// Forgets a stream and closes its cursor once the question in flight is answered (at most 1,000 milliseconds): a
/// cursor closed while the server is still waiting on it would stay open there. A cursor already gone is gone all the
/// same.
async fn end(services: &Services, kept: &Kept) {
    services.watch.forget(kept);
    lock(&kept.moving).closing = true;
    let _asked = kept.asking.lock().await;
    let Some(cursor) = lock(&kept.moving).cursor.take() else { return };
    let sent = method_of(&kept.database, "closeCursor", vec![Json::from(cursor)]);
    let _ = send(services, &kept.connection, sent, &CancellationToken::new()).await;
}

/// Closes the stream of a tab, handing the page what it received; whether there was one.
pub async fn close(services: &Services, tab: &str) -> bool {
    let Some(kept) = services.watch.get(tab) else { return false };
    end(services, &kept).await;
    if page_of(services, tab).is_some() {
        flush(services, &kept, false, false);
    }
    true
}

/// Remembers the filter and the options of a page, in the page and in its tab.
pub fn remember(services: &Services, tab: &str, change: WatchMemoryChange) {
    if page_of(services, tab).is_none() || change == WatchMemoryChange::default() {
        return;
    }
    dispatch(services, WatchPageEvent::Remembered { tab: tab.to_owned(), memory: change });
    let state = services.state.get();
    let (Some(page), Some(open)) = (state.watch.get(tab), state.tabs.tabs.iter().find(|each| each.id.as_str() == tab))
    else {
        return;
    };
    let memory = TabMemory { watch: Some(page.memory()), ..open.memory.clone().unwrap_or_default() };
    services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
        tab: open.id.clone(),
        section: None,
        memory: Some(memory),
        unsaved: None,
        draft: None,
    }));
}

/// The stream to open as `watch.stream` asks it, asking the version of the server first when it is not known; or the
/// message the page shows in its place.
async fn asked(
    services: &Services,
    args: &StreamArgs,
    cancel: &CancellationToken,
) -> Result<Result<MongoRequest, PageMessage>, Thrown> {
    let mut given = args.clone();
    for _ in 0..2 {
        let outcome = request(&context(services, &args.tab), &stream_args_json(&given))?;
        let sent = match outcome {
            ReadStart::Outcome(Outcome::Refuse { code, message }) => {
                return Ok(Err(if code.as_str() == "watch.stream/standalone" {
                    PageMessage::Standalone { text: message }
                } else {
                    PageMessage::Error { text: message }
                }));
            }
            ReadStart::Request(ReadRequest::Engine { requests, .. }) => match requests.into_iter().next() {
                Some(ConnectionRequest { request: EngineRequest::Mongodb(sent), .. }) => sent,
                _ => break,
            },
            _ => break,
        };
        if sent.method != "runCommand" {
            return Ok(Ok(sent));
        }
        let reply = send(services, &ConnectionId::from(args.connection.as_str()), sent, cancel).await?;
        let StreamBatch::Version { version } = batch_of(Some(&reply), given.next_number, 0.0) else { break };
        dispatch(services, WatchPageEvent::ServerVersion { tab: args.tab.clone(), version: version.clone() });
        given.server_version = Some(version);
    }
    Err(Thrown::message("Datardo could not tell the version of the server."))
}

/// Opens a stream kept for its tab and takes the first answer of the server; then asks again and again.
async fn start(services: &Arc<Services>, kept: &Arc<Kept>) -> Result<Json, Thrown> {
    let sent = match asked(services, &kept.args, &kept.cancel).await? {
        Ok(sent) => sent,
        Err(message) => {
            services.watch.forget(kept);
            let text = match &message {
                PageMessage::Standalone { text } | PageMessage::Error { text } => Some(text.clone()),
                PageMessage::Invalidated => None,
            };
            dispatch(services, WatchPageEvent::Failed { tab: kept.tab.clone(), message });
            return Ok(opened_stream(false, text));
        }
    };
    let opening = MongoRequest { method: "openChangeStream".to_owned(), ..sent };
    let reply = send(services, &kept.connection, opening, &kept.cancel).await?;
    let Some(cursor) = reply.get("cursor").and_then(Json::as_str) else {
        return Err(Thrown::message("The change stream could not be opened."));
    };
    lock(&kept.moving).cursor = Some(cursor.to_owned());
    if !services.watch.current(kept) || kept.cancel.is_cancelled() {
        end(services, kept).await;
        return Ok(opened_stream(false, None));
    }
    if take(services, kept).await? {
        end(services, kept).await;
        flush(services, kept, true, false);
        return Ok(opened_stream(false, None));
    }
    flush(services, kept, false, true);
    spawn(ask_again(Arc::clone(services), Arc::clone(kept)));
    Ok(opened_stream(true, None))
}

/// `watch.open-stream`: closes the stream the page had and opens this one; answers once the server answered for the
/// first time, also with nothing. What goes wrong is said on the page.
///
/// # Errors
/// *watch.stream needs the arguments of a page.*
pub async fn open(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let Some(given) = stream_args_of(&args) else {
        return Err(Thrown::message("watch.stream needs the arguments of a page."));
    };
    let tab = given.tab.clone();
    close(&services, &tab).await;
    let Some(page) = page_of(&services, &tab) else { return Ok(opened_stream(false, None)) };
    remember(
        &services,
        &tab,
        WatchMemoryChange {
            filter: Some(given.filter.clone()),
            full_document: Some(given.full_document),
            ..WatchMemoryChange::default()
        },
    );
    dispatch(&services, WatchPageEvent::Starting { tab: tab.clone() });
    let next = given.next_number.max(page.next_number);
    let mut args = given;
    if page.server_version.is_some() {
        args.server_version = page.server_version.clone();
    }
    let kept = Arc::new(Kept {
        id: services.watch.openings.fetch_add(1, Ordering::SeqCst),
        tab: tab.clone(),
        connection: ConnectionId::from(args.connection.as_str()),
        database: args.database.clone().unwrap_or_else(|| "admin".to_owned()),
        args,
        cancel: CancellationToken::new(),
        asking: tokio::sync::Mutex::new(()),
        moving: Mutex::new(Moving { next, ..Moving::default() }),
    });
    lock(&services.watch.kept).insert(tab.clone(), Arc::clone(&kept));
    // A cancel of the read stops the opening only: once open, the stream is the page's.
    let stopping = kept.cancel.clone();
    let forward = spawn(async move {
        cancel.cancelled().await;
        stopping.cancel();
    });
    let started = start(&services, &kept).await;
    if let Some(forward) = forward {
        forward.abort();
    }
    match started {
        Ok(opened) => Ok(opened),
        Err(error) => {
            if !services.watch.current(&kept) {
                return Ok(opened_stream(false, None));
            }
            end(&services, &kept).await;
            let message = failed_message(&error);
            let text = match &message {
                PageMessage::Standalone { text } | PageMessage::Error { text } => Some(text.clone()),
                PageMessage::Invalidated => None,
            };
            dispatch(&services, WatchPageEvent::Failed { tab, message });
            Ok(opened_stream(false, text))
        }
    }
}

/// Reads whether the collection of a page records pre-images; nothing for a database or the deployment.
pub async fn read_pre_images(services: &Services, tab: &str) {
    let Some(watched) = page_of(services, tab).map(|page| page.watched) else { return };
    let (Some(database), Some(collection)) = (&watched.database, &watched.collection) else { return };
    let connection = ConnectionId::from(watched.connection.as_str());
    // Not known: the page shows nothing about pre-images.
    if let Ok(reply) =
        send(services, &connection, pre_images_request(database, collection), &CancellationToken::new()).await
        && page_of(services, tab).is_some()
    {
        dispatch(
            services,
            WatchPageEvent::PreImages { tab: tab.to_owned(), recorded: records_pre_images(Some(&reply)) },
        );
    }
}

/// The page of a tab just opened (or restored): stopped, with what its tab remembers.
pub fn opened(services: &Services, tab: &Tab) -> Option<Watched> {
    let watched = watched_of_tab(tab)?;
    if page_of(services, tab.id.as_str()).is_none() {
        dispatch(
            services,
            WatchPageEvent::Opened {
                tab: tab.id.to_string(),
                watched: watched.clone(),
                memory: Some(memory_of_tab(tab)),
            },
        );
    }
    Some(watched)
}

/// The arguments that open the stream of a page from now.
#[must_use]
pub fn stream_of(services: &Services, tab: &str) -> Option<Json> {
    page_of(services, tab).map(|page| stream_args_json(&stream_args(tab, &page, StreamFrom::Now)))
}

/// The tab is closed: its stream is closed and its page forgotten.
pub async fn closed(services: &Services, tab: &str) {
    close(services, tab).await;
    dispatch(services, WatchPageEvent::Closed { tab: tab.to_owned() });
}

/// Closes every stream: when Datardo quits.
pub async fn close_all(services: &Services) {
    let tabs = services.watch.open_tabs();
    futures_util::future::join_all(tabs.iter().map(|tab| close(services, tab))).await;
}

/// The app steps and the app read of the pages, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let opening = Arc::clone(services);
    let closing = Arc::clone(services);
    let pausing = Arc::clone(services);
    let clearing = Arc::clone(services);
    let remembering = Arc::clone(services);
    vec![
        ("watch.open-stream", action(move |args, cancel, _| open(Arc::clone(&opening), args, cancel))),
        (
            "watch.close-stream",
            action(move |args, _, _| {
                let services = Arc::clone(&closing);
                async move {
                    let tab = tab_of(&args)?;
                    close(&services, &tab).await;
                    if page_of(&services, &tab).is_some() {
                        dispatch(&services, WatchPageEvent::Stopped { tab });
                    }
                    Ok(Json::Null)
                }
            }),
        ),
        (
            "watch.pause",
            at_once(move |args| {
                let paused = fields(args).get("paused") == Some(&Json::Bool(true));
                dispatch(&pausing, WatchPageEvent::Paused { tab: tab_of(args)?, paused });
                Ok(Json::Null)
            }),
        ),
        (
            "watch.clear",
            at_once(move |args| {
                dispatch(&clearing, WatchPageEvent::Cleared { tab: tab_of(args)? });
                Ok(Json::Null)
            }),
        ),
        (
            "watch.remember",
            at_once(move |args| {
                remember(&remembering, &tab_of(args)?, memory_change(args));
                Ok(Json::Null)
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_answer_of_the_read {
        use super::*;

        #[test]
        fn says_whether_the_stream_is_open_with_the_message_of_the_page() {
            assert_eq!(opened_stream(true, None), json!({ "open": true }));
            assert_eq!(opened_stream(false, Some("lost".to_owned())), json!({ "open": false, "message": "lost" }));
        }
    }
}
