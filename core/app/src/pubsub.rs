//! Ported from `src/main/pubsub.ts`
//!
//! The Pub/Sub pages of Redis connections in the core (`pubsub.show`): one page per Pub/Sub tab, made when the tab
//! opens (from what the tab kept, `tab.restore`) and forgotten when it closes, with the page's own client closed. The
//! messages the client receives are added to the page's list at most 10 times a second (`pubsub.keep`); a client lost
//! by itself is opened again after 1, 2, 4, 8 and 16 seconds, then every 30 (`pubsub.reconnect`); a connection the
//! user disconnects leaves its pages **Not connected** until it is connected again.
//!
//! Every change of a page is decided by the functions of `datardo_features::pubsub` and goes through [`set_page`],
//! which sends the window only what changed and keeps with the tab what the tab restores.

use crate::services::{Services, spawn};
use crate::stores::lock;
use datardo_engines::PubSubPush;
use datardo_features::pubsub::follow_oplog::oplog_link_of;
use datardo_features::pubsub::keep::messages_after;
use datardo_features::pubsub::messages::ADDITIONS_PER_SECOND;
use datardo_features::pubsub::reconnect::{disconnected_page, not_connected_page, reconnected_page, retry_failed_page};
use datardo_features::pubsub::show::{page_choices, restored_page};
use datardo_features::pubsub::subscriptions::subscriptions_after;
use datardo_features::pubsub::types::{Arrival, Arrived, pubsub_client, pubsub_owner};
use datardo_runner::StartOptions;
use datardo_runner::ports::{PortFuture, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::{ConnectionsEvent, connection_state, saved_connection};
use datardo_shared::state::pubsub::{OplogLink, PageConnection, PubSubEvent, PubSubPage, kept_change};
use datardo_shared::state::tabs::{Tab, TabMemory, TabShows, TabsEvent};
use datardo_shared::state::{AppEvent, AppState, Record};
use datardo_shared::target::Target;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

/// The list is changed at most this often (`pubsub.messages`).
const FLUSH_EVERY: Duration = Duration::from_millis(1000 / ADDITIONS_PER_SECOND as u64);

/// What the core keeps of each page beside the app's state.
#[derive(Default)]
struct Live {
    /// The messages received since the list was last changed.
    arrived: Vec<Arrival>,
    flush: Option<JoinHandle<()>>,
    retry: Option<JoinHandle<()>>,
    /// The page's client is being closed on purpose: its closing is no drop.
    closing: bool,
    /// A try of `pubsub.reconnect` is running.
    trying: bool,
}

/// The Pub/Sub pages of the run: what each keeps beside the state, and the Pub/Sub tabs known.
#[derive(Default)]
pub struct PubSubLives {
    lives: Mutex<HashMap<ConnectionId, Live>>,
    known: Mutex<BTreeSet<ConnectionId>>,
    started: AtomicBool,
    /// The connections a publish was started on from the window, with the clients its `PUBLISH` reached once its
    /// reply came (`src/main/pubsub-commands.ts`).
    pub(crate) publishing: Mutex<HashMap<ConnectionId, Option<f64>>>,
}

impl PubSubLives {
    /// Whether the pages started.
    #[must_use]
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

    fn live<R>(&self, connection: &ConnectionId, with: impl FnOnce(&mut Live) -> R) -> R {
        with(lock(&self.lives).entry(connection.clone()).or_default())
    }

    /// The connections of the Pub/Sub tabs known now.
    #[must_use]
    pub fn known(&self) -> Vec<ConnectionId> {
        lock(&self.known).iter().cloned().collect()
    }
}

/// The page of a connection in the app's state, when its tab is open.
#[must_use]
pub fn page_now(services: &Services, connection: &ConnectionId) -> Option<PubSubPage> {
    services.state.get().pubsub_pages.get(connection.as_str()).cloned()
}

/// The computer's time zone now, in minutes east of UTC.
fn offset_now(services: &Services) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let now = services.now() as i64;
    services.zone.offset_ms(now) / 60_000
}

fn pubsub_tab_of(state: &AppState, connection: &ConnectionId) -> Option<Tab> {
    state
        .tabs
        .tabs
        .iter()
        .find(|tab| matches!(&tab.shows, TabShows::Page { page, connection: shown, .. } if page == "pubsub" && shown == connection))
        .cloned()
}

/// What a tab kept, as the object of texts the page reads.
fn choices_object(choices: Option<&Record<String>>) -> JsonObject {
    choices
        .map(|choices| choices.iter().map(|(key, value)| (key.to_owned(), Json::from(value.as_str()))).collect())
        .unwrap_or_default()
}

/// Keeps with the tab what it restores, when that changed.
fn keep_with_tab(services: &Services, page: &PubSubPage) {
    let Some(tab) = pubsub_tab_of(&services.state.get(), &page.fields.connection) else { return };
    let choices: Record<String> = page_choices(page)
        .into_iter()
        .filter_map(|(key, value)| value.as_str().map(|text| (key, text.to_owned())))
        .collect();
    let memory = tab.memory.clone().unwrap_or_default();
    let before = memory.choices.clone().unwrap_or_default();
    let same = choices.len() == before.len() && choices.iter().all(|(key, value)| before.get(key) == Some(value));
    if !same {
        services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
            tab: tab.id,
            section: None,
            memory: Some(TabMemory { choices: Some(choices), ..memory }),
            unsaved: None,
            draft: None,
        }));
    }
}

/// Changes the page of a connection: the window is sent only what changed.
pub fn set_page(services: &Services, connection: &ConnectionId, next: &PubSubPage) {
    let Some(before) = page_now(services, connection) else { return };
    if before.kept != next.kept {
        services.state.dispatch(AppEvent::PubSub(PubSubEvent::Kept {
            connection: connection.clone(),
            change: kept_change(&before.kept, &next.kept),
        }));
    }
    if before.fields != next.fields {
        services.state.dispatch(AppEvent::PubSub(PubSubEvent::Changed {
            connection: connection.clone(),
            page: next.fields.clone(),
        }));
    }
    keep_with_tab(services, next);
}

/// Changes the page of a connection, when its tab is open.
pub fn change_page(services: &Services, connection: &ConnectionId, change: impl FnOnce(PubSubPage) -> PubSubPage) {
    if let Some(page) = page_now(services, connection) {
        set_page(services, connection, &change(page));
    }
}

/// Adds the messages received since the last time to the list, and counts them on their subscriptions.
pub fn flush_messages(services: &Services, connection: &ConnectionId) {
    let arrived = services.pubsub.live(connection, |live| {
        if let Some(flush) = live.flush.take() {
            flush.abort();
        }
        std::mem::take(&mut live.arrived)
    });
    flush_arrived(services, connection, arrived);
}

fn flush_arrived(services: &Services, connection: &ConnectionId, arrived: Vec<Arrival>) {
    if arrived.is_empty() {
        return;
    }
    change_page(services, connection, |mut page| {
        let messages: Vec<Arrived> = arrived.iter().cloned().map(Arrived::Message).collect();
        page.kept = messages_after(&page.kept, &messages);
        page.fields.subscriptions = subscriptions_after(&page.fields.subscriptions, &arrived);
        page
    });
}

/// A message the page's client received: it joins the list with the next change.
pub fn received(services: &Arc<Services>, connection: &ConnectionId, push: PubSubPush) {
    let arrival =
        Arrival { received_at: services.now(), channel: push.channel, pattern: push.pattern, message: push.message };
    let weak = Arc::downgrade(services);
    let flushed = connection.clone();
    services.pubsub.live(connection, |live| {
        live.arrived.push(arrival);
        if live.flush.is_none() {
            live.flush = spawn(async move {
                tokio::time::sleep(FLUSH_EVERY).await;
                let Some(services) = weak.upgrade() else { return };
                let arrived = services.pubsub.live(&flushed, |live| {
                    live.flush = None;
                    std::mem::take(&mut live.arrived)
                });
                flush_arrived(&services, &flushed, arrived);
            });
        }
    });
}

/// Closes the page's client on purpose: its closing is no drop.
pub async fn close_client(services: &Services, connection: &ConnectionId) {
    services.pubsub.live(connection, |live| live.closing = true);
    flush_messages(services, connection);
    services.engines.disconnect(&pubsub_client(connection)).await;
}

/// The page's client is being opened: its closing is a drop again.
pub fn opening(services: &Services, connection: &ConnectionId) {
    services.pubsub.live(connection, |live| live.closing = false);
}

fn stop_retry(services: &Services, connection: &ConnectionId) {
    services.pubsub.live(connection, |live| {
        if let Some(retry) = live.retry.take() {
            retry.abort();
        }
    });
}

fn is_connected(services: &Services, connection: &ConnectionId) -> bool {
    connection_state(&services.state.get().connections, connection) == ConnectionStateName::Connected
}

fn schedule_retry(services: &Arc<Services>, connection: &ConnectionId) {
    stop_retry(services, connection);
    let Some(page) = page_now(services, connection) else { return };
    let Some(retry_at) = page.fields.retry_at.filter(|_| page.fields.page_connection == PageConnection::Disconnected)
    else {
        return;
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wait = Duration::from_millis((retry_at - services.now()).max(0.0) as u64);
    let weak = Arc::downgrade(services);
    let retried = connection.clone();
    let retry = spawn(async move {
        tokio::time::sleep(wait).await;
        let Some(services) = weak.upgrade() else { return };
        services.pubsub.live(&retried, |live| live.retry = None);
        subscribe_again(services, retried).await;
    });
    services.pubsub.live(connection, |live| live.retry = retry);
}

/// The result of a try that failed: the next one later, with the error in the banner.
fn try_failed(services: &Arc<Services>, connection: &ConnectionId, message: &str) {
    let now = services.now();
    change_page(services, connection, |page| {
        if matches!(page.fields.page_connection, PageConnection::Connecting | PageConnection::Disconnected) {
            let mut disconnected = page;
            disconnected.fields.page_connection = PageConnection::Disconnected;
            retry_failed_page(&disconnected, now, message)
        } else {
            page
        }
    });
    schedule_retry(services, connection);
}

/// What failed in a result, or `None` when it ran.
#[must_use]
pub fn failure_of(result: &IntentResult) -> Option<String> {
    match result {
        IntentResult::Done | IntentResult::Read { .. } => None,
        IntentResult::Cancelled => Some("Cancelled.".to_owned()),
        IntentResult::Refused { message, .. } | IntentResult::Failed { message, .. } => Some(message.clone()),
    }
}

/// Opens the page's client again and subscribes again to every channel and pattern of its list (`pubsub.reconnect`):
/// after a drop, when the saved connection is connected again, for a restored tab, and with **Reconnect now**.
pub fn subscribe_again(services: Arc<Services>, connection: ConnectionId) -> PortFuture<'static, IntentResult> {
    Box::pin(async move {
        let page = page_now(&services, &connection);
        let trying = services.pubsub.live(&connection, |live| live.trying);
        let Some(runner) = services.runner() else { return IntentResult::Cancelled };
        if page.is_none_or(|page| page.fields.subscriptions.is_empty()) || trying {
            return IntentResult::Cancelled;
        }
        stop_retry(&services, &connection);
        if !is_connected(&services, &connection) {
            let state = services.state.get();
            let name = saved_connection(&state.connections, &connection).map_or("", |saved| saved.saved.name.as_str());
            try_failed(&services, &connection, &format!("{name} is not connected."));
            return IntentResult::Cancelled;
        }
        services.pubsub.live(&connection, |live| live.trying = true);
        let intent = Intent {
            feature: "pubsub.reconnect".into(),
            target: Target::Connection { connection: connection.clone() },
            place: None,
            args: None,
        };
        let result = runner.start(intent, StartOptions::default()).await;
        services.pubsub.live(&connection, |live| live.trying = false);
        let failure = failure_of(&result);
        if failure.is_none() && services.engines.is_connected(&pubsub_client(&connection)) {
            let now = services.now();
            change_page(&services, &connection, |page| reconnected_page(&page, now));
        } else {
            let message = failure.unwrap_or_else(|| "The Pub/Sub connection closed.".to_owned());
            try_failed(&services, &connection, &message);
        }
        result
    })
}

/// The page's client was lost by itself: the page says so and tries again (`pubsub.reconnect`).
fn dropped(services: &Arc<Services>, client: &ConnectionId) {
    let Some(connection) = pubsub_owner(client) else { return };
    let Some(page) = page_now(services, &connection) else { return };
    if services.pubsub.live(&connection, |live| live.closing) {
        return;
    }
    flush_messages(services, &connection);
    if page.fields.subscriptions.is_empty() {
        change_page(services, &connection, |mut page| {
            page.fields.page_connection = PageConnection::Closed;
            page
        });
        return;
    }
    let now = services.now();
    change_page(services, &connection, |page| disconnected_page(&page, now));
    schedule_retry(services, &connection);
}

fn link_of(state: &AppState, events_of: Option<&str>) -> Option<OplogLink> {
    let mongo = state.connections.saved.iter().find(|each| Some(each.saved.id.as_str()) == events_of)?;
    oplog_link_of(mongo)
}

/// A Pub/Sub tab was opened, or restored: its page, from what the tab kept, subscribes when it can.
fn opened(services: &Arc<Services>, connection: &ConnectionId, tab: &Tab) {
    let state = services.state.get();
    let choices = choices_object(tab.memory.as_ref().and_then(|memory| memory.choices.as_ref()));
    let link = link_of(&state, choices.get("eventsOf").and_then(Json::as_str));
    let mut page = restored_page(connection.clone(), &choices, offset_now(services), link.as_ref());
    let subscribed = !page.fields.subscriptions.is_empty();
    let connected = is_connected(services, connection);
    if subscribed && !connected {
        page.fields.page_connection = PageConnection::NotConnected;
    }
    services.state.dispatch(AppEvent::PubSub(PubSubEvent::Opened { page }));
    if subscribed && connected {
        let services = Arc::clone(services);
        let connection = connection.clone();
        spawn(async move {
            subscribe_again(services, connection).await;
        });
    }
}

/// The Pub/Sub tab was closed: its client closes, and the page is forgotten.
fn closed(services: &Arc<Services>, connection: &ConnectionId) {
    stop_retry(services, connection);
    services.pubsub.live(connection, |live| live.closing = true);
    flush_messages(services, connection);
    let closing = Arc::clone(services);
    let client = connection.clone();
    spawn(async move {
        closing.engines.disconnect(&pubsub_client(&client)).await;
        lock(&closing.pubsub.lives).remove(&client);
    });
    services.state.dispatch(AppEvent::PubSub(PubSubEvent::Forgotten { connection: connection.clone() }));
}

/// The saved connection was connected, or left: the page subscribes again, or waits without retrying.
fn connection_changed(services: &Arc<Services>, connection: &ConnectionId, connected: bool) {
    let Some(page) = page_now(services, connection) else { return };
    if connected {
        if matches!(page.fields.page_connection, PageConnection::NotConnected | PageConnection::Disconnected) {
            let services = Arc::clone(services);
            let connection = connection.clone();
            spawn(async move {
                subscribe_again(services, connection).await;
            });
        }
        return;
    }
    stop_retry(services, connection);
    services.pubsub.live(connection, |live| live.closing = true);
    flush_messages(services, connection);
    let closing = Arc::clone(services);
    let client = connection.clone();
    spawn(async move { closing.engines.disconnect(&pubsub_client(&client)).await });
    let now = services.now();
    change_page(services, connection, |mut page| {
        if page.fields.subscriptions.is_empty() {
            page.fields.page_connection = PageConnection::Closed;
            page
        } else {
            not_connected_page(&page, now)
        }
    });
}

fn pubsub_tabs(state: &AppState) -> BTreeMap<ConnectionId, Tab> {
    let mut tabs = BTreeMap::new();
    for tab in &state.tabs.tabs {
        if let TabShows::Page { page, connection, .. } = &tab.shows
            && page == "pubsub"
        {
            tabs.entry(connection.clone()).or_insert_with(|| tab.clone());
        }
    }
    tabs
}

fn follow(services: &Arc<Services>, event: &AppEvent, state: &AppState) {
    if let AppEvent::Tabs(_) = event {
        let now = pubsub_tabs(state);
        let (added, gone) = {
            let mut known = lock(&services.pubsub.known);
            let added: Vec<(ConnectionId, Tab)> = now
                .iter()
                .filter(|(each, _)| !known.contains(*each))
                .map(|(id, tab)| (id.clone(), tab.clone()))
                .collect();
            let gone: Vec<ConnectionId> = known.iter().filter(|each| !now.contains_key(*each)).cloned().collect();
            known.extend(added.iter().map(|(id, _)| id.clone()));
            for connection in &gone {
                known.remove(connection);
            }
            (added, gone)
        };
        for (connection, tab) in &added {
            opened(services, connection, tab);
        }
        for connection in &gone {
            closed(services, connection);
        }
    }
    if let AppEvent::Connections(ConnectionsEvent::State { connection, state: now, .. }) = event
        && state.pubsub_pages.contains_key(connection.as_str())
        && matches!(
            now,
            ConnectionStateName::Connected | ConnectionStateName::NotConnected | ConnectionStateName::Failed
        )
    {
        connection_changed(services, connection, *now == ConnectionStateName::Connected);
    }
}

/// Makes the pages of the tabs restored, and follows the tabs, the connections and the pages' clients from then on.
pub fn start(services: &Arc<Services>) {
    services.pubsub.started.store(true, Ordering::SeqCst);
    let restored = pubsub_tabs(&services.state.get());
    lock(&services.pubsub.known).extend(restored.keys().cloned());
    for (connection, tab) in &restored {
        opened(services, connection, tab);
    }
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, state| {
        if let Some(services) = weak.upgrade() {
            follow(&services, event, state);
        }
    }));
    let weak = Arc::downgrade(services);
    let subscription = services.engines.on_drop(Arc::new(move |client: &ConnectionId, _reason: &str| {
        if let Some(services) = weak.upgrade() {
            dropped(&services, client);
        }
    }));
    // The engines tell their drops for as long as Datardo runs.
    std::mem::forget(subscription);
}

/// Closes the client of every page: when Datardo quits.
pub async fn close_all(services: &Services) {
    let known = services.pubsub.known();
    for connection in &known {
        stop_retry(services, connection);
    }
    futures_util::future::join_all(known.iter().map(|connection| close_client(services, connection))).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_pages {
        use super::*;

        #[test]
        fn change_their_list_ten_times_a_second_at_most() {
            assert_eq!(FLUSH_EVERY, Duration::from_millis(100));
        }

        #[test]
        fn say_what_failed_in_a_result() {
            assert_eq!(failure_of(&IntentResult::Done), None);
            assert_eq!(failure_of(&IntentResult::Cancelled).as_deref(), Some("Cancelled."));
            assert_eq!(
                failure_of(&IntentResult::Failed { message: "lost".to_owned(), details: None }).as_deref(),
                Some("lost")
            );
        }

        #[test]
        fn read_what_a_tab_kept_as_texts() {
            let kept: Record<String> = [("nameKind", "pattern".to_owned())].into_iter().collect();
            let object = choices_object(Some(&kept));
            assert_eq!(object.get("nameKind"), Some(&Json::from("pattern")));
            assert!(choices_object(None).is_empty());
        }
    }
}
