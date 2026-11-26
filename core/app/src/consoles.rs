//! Ported from `src/main/consoles.ts`
//!
//! The consoles of Redis connections in the core (`console.show`): the console's own client of each open console tab,
//! what it is in (`console.session`), its output (`console.output`) and its history of commands (`console.history`,
//! kept in `state/<connection id>.json`). It opens the console of each console tab, closes its client with the tab or
//! with the connection, and says in the output when the client was lost.
//!
//! The app steps of the console's plans are carried out in `actions/console.rs`; the command typed and its reply are
//! put in the output in `console_commands.rs`.

use crate::services::{Services, spawn};
use crate::stores::lock;
use datardo_features::console::connect::saved_database;
use datardo_features::console::session::{opened_session, reopened_session};
use datardo_features::console::text;
use datardo_features::console::types::{console_client, console_owner};
use datardo_runner::StartOptions;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::connections::{ConnectionsEvent, connection_state};
use datardo_shared::state::consoles::{
    CommandArguments, ConsoleChange, ConsoleState, ConsoleStatus, ConsolesEvent, OutputEntry, Protocol,
};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::state::{AppEvent, AppState};
use datardo_shared::target::Target;
use datardo_storage::connection_state::{console_history_in, with_console_history};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// A line of `console.run` about to be started: the line typed, its arguments, and how the output writes it.
#[derive(Clone, PartialEq, Debug)]
pub struct Pending {
    /// The line typed.
    pub line: String,
    /// Its arguments.
    pub command: CommandArguments,
    /// The line as the output writes it, each secret argument `***`.
    pub shown: String,
}

/// What the core keeps of each console beside the app's state.
#[derive(Clone, Debug)]
pub struct Live {
    /// The line `console.run` was started with, until its step goes to the console's client.
    pub pending: Option<Pending>,
    /// The protocol `HELLO` or `AUTH` left the console's client in, while it opens.
    pub protocol: Protocol,
    /// The console's client is being closed by `console.stop`: the command it waited for was stopped.
    pub stopping: bool,
    /// The console's client is being closed on purpose: its closing is no drop.
    pub closing: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self { pending: None, protocol: Protocol::Resp3, stopping: false, closing: false }
    }
}

/// The consoles of the run: what each keeps beside the state, the console tabs known, the ids of the entries.
#[derive(Default)]
pub struct Consoles {
    lives: Mutex<HashMap<ConnectionId, Live>>,
    known: Mutex<BTreeSet<ConnectionId>>,
    next_entry: AtomicU64,
    started: AtomicBool,
    changed: Notify,
}

impl Consoles {
    /// The id of a new entry of an output, from 1.
    pub fn new_entry_id(&self) -> u64 {
        self.next_entry.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether the consoles started: before, the window cannot have a console.
    #[must_use]
    pub fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

    /// Reads or changes what the core keeps of the console of a connection.
    pub fn live<R>(&self, connection: &ConnectionId, with: impl FnOnce(&mut Live) -> R) -> R {
        with(lock(&self.lives).entry(connection.clone()).or_default())
    }

    fn forget(&self, connection: &ConnectionId) {
        lock(&self.lives).remove(connection);
    }

    /// The connections of the console tabs known now.
    #[must_use]
    pub fn known(&self) -> Vec<ConnectionId> {
        lock(&self.known).iter().cloned().collect()
    }
}

/// The console of a connection in the app's state, when its tab is open.
#[must_use]
pub fn console_now(services: &Services, connection: &ConnectionId) -> Option<ConsoleState> {
    services.state.get().consoles.get(connection.as_str()).cloned()
}

/// Changes the console of a connection in the app's state.
pub fn change(services: &Services, connection: &ConnectionId, change: ConsoleChange) {
    services.state.dispatch(AppEvent::Consoles(ConsolesEvent::Changed { connection: connection.clone(), change }));
    services.consoles.changed.notify_waiters();
}

/// Adds an entry to the output of a console, or replaces the one of the same id.
pub fn add_entry(services: &Services, connection: &ConnectionId, entry: OutputEntry) {
    services.state.dispatch(AppEvent::Consoles(ConsolesEvent::Entry { connection: connection.clone(), entry }));
}

/// A line of notes that follows no command: the connection closed, or was opened again.
fn notes_entry(
    services: &Services,
    console: &ConsoleState,
    notes: Vec<String>,
    failure: Option<String>,
) -> OutputEntry {
    OutputEntry {
        id: services.consoles.new_entry_id(),
        prompt: String::new(),
        line: String::new(),
        sent_at: services.now(),
        took_ms: None,
        reply: None,
        protocol: console.session.protocol,
        refusal: None,
        failure,
        notes,
    }
}

/// Closes the console's client on purpose: no line *The console's connection closed.* follows.
pub async fn close_client(services: &Services, connection: &ConnectionId) {
    services.consoles.live(connection, |live| live.closing = true);
    services.engines.disconnect(&console_client(connection)).await;
}

/// Writes the history of a connection's console to its file.
pub fn save_history(services: &Arc<Services>, connection: &ConnectionId, history: &[String]) {
    // An id that cannot name a file keeps its history in the open console only.
    if let Ok(store) = services.connection_states.of(services, connection) {
        store.change(|file| with_console_history(file, history));
    }
}

/// The history the file of a connection keeps.
#[must_use]
pub fn saved_history(services: &Arc<Services>, connection: &ConnectionId) -> Vec<String> {
    services.connection_states.of(services, connection).map(|store| store.read(console_history_in)).unwrap_or_default()
}

/// The console's client opened, or did not: the console is ready, with the notes of a connection opened again.
pub fn after_connect(services: &Services, connection: &ConnectionId, result: &IntentResult) {
    let Some(console) = console_now(services, connection) else { return };
    if !matches!(result, IntentResult::Done) {
        change(
            services,
            connection,
            ConsoleChange { status: Some(ConsoleStatus::Closed), running: Some(None), ..ConsoleChange::default() },
        );
        let failure = match result {
            IntentResult::Failed { message, .. } | IntentResult::Refused { message, .. } => Some(message.clone()),
            _ => None,
        };
        if failure.is_some() {
            add_entry(services, connection, notes_entry(services, &console, Vec::new(), failure));
        }
        return;
    }
    let protocol = services.consoles.live(connection, |live| live.protocol);
    if console.opened == 0 {
        change(
            services,
            connection,
            ConsoleChange {
                status: Some(ConsoleStatus::Ready),
                running: Some(None),
                session: Some(opened_session(console.session.database, protocol)),
                opened: Some(1),
                ..ConsoleChange::default()
            },
        );
        return;
    }
    let reopened = reopened_session(&console.session, protocol);
    change(
        services,
        connection,
        ConsoleChange {
            status: Some(ConsoleStatus::Ready),
            running: Some(None),
            session: Some(reopened.session.clone()),
            opened: Some(console.opened + 1),
            ..ConsoleChange::default()
        },
    );
    let mut reopened_console = console;
    reopened_console.session = reopened.session;
    add_entry(services, connection, notes_entry(services, &reopened_console, reopened.notes, None));
}

fn connect_intent(connection: &ConnectionId) -> Intent {
    Intent {
        feature: "console.connect".into(),
        target: Target::Connection { connection: connection.clone() },
        place: None,
        args: None,
    }
}

/// Opens the console's client with the plan of `console.connect`, once the runner is there.
pub async fn connect_console(services: &Arc<Services>, connection: &ConnectionId) -> IntentResult {
    let Some(runner) = services.runner() else { return IntentResult::Cancelled };
    change(services, connection, ConsoleChange { status: Some(ConsoleStatus::Connecting), ..ConsoleChange::default() });
    let result = runner.start(connect_intent(connection), StartOptions::default()).await;
    after_connect(services, connection, &result);
    result
}

/// Whether the connection is connected.
#[must_use]
pub fn is_connected(state: &AppState, connection: &ConnectionId) -> bool {
    connection_state(&state.connections, connection) == ConnectionStateName::Connected
}

/// Waits until the console's client is no longer being opened.
pub async fn until_opened(services: &Services, connection: &ConnectionId) {
    loop {
        let changed = services.consoles.changed.notified();
        if console_now(services, connection).is_none_or(|console| console.status != ConsoleStatus::Connecting) {
            return;
        }
        // The console may also be forgotten, which tells no change: looked at again a moment later.
        let _ = tokio::time::timeout(Duration::from_millis(100), changed).await;
    }
}

/// The connections whose console tab is open.
fn console_tabs(state: &AppState) -> BTreeSet<ConnectionId> {
    state
        .tabs
        .tabs
        .iter()
        .filter_map(|tab| match &tab.shows {
            TabShows::Console { connection } => Some(connection.clone()),
            _ => None,
        })
        .collect()
}

fn open_if_connected(services: &Arc<Services>, connection: &ConnectionId) {
    let state = services.state.get();
    let closed = state.consoles.get(connection.as_str()).is_some_and(|console| console.status == ConsoleStatus::Closed);
    if services.runner().is_some() && closed && is_connected(&state, connection) {
        let services = Arc::clone(services);
        let connection = connection.clone();
        spawn(async move {
            connect_console(&services, &connection).await;
        });
    }
}

/// A console tab was opened: the console starts on the connection's database, with the history of its file.
fn opened(services: &Arc<Services>, connection: &ConnectionId) {
    let state = services.state.get();
    let saved = state.connections.saved.iter().find(|each| &each.saved.id == connection);
    services.state.dispatch(AppEvent::Consoles(ConsolesEvent::Opened {
        console: ConsoleState {
            connection: connection.clone(),
            status: ConsoleStatus::Closed,
            running: None,
            session: opened_session(saved.map_or(0, saved_database), Protocol::Resp3),
            opened: 0,
            entries: Vec::new(),
            history: Vec::new(),
            last_reply_ms: None,
        },
    }));
    let history = saved_history(services, connection);
    if console_now(services, connection).is_some() {
        change(services, connection, ConsoleChange { history: Some(history), ..ConsoleChange::default() });
    }
    open_if_connected(services, connection);
}

/// The console tab was closed: its client closes, and the console is forgotten.
fn closed(services: &Arc<Services>, connection: &ConnectionId) {
    let closing = Arc::clone(services);
    let client = connection.clone();
    services.consoles.live(connection, |live| live.closing = true);
    spawn(async move { closing.engines.disconnect(&console_client(&client)).await });
    services.consoles.forget(connection);
    services.state.dispatch(AppEvent::Consoles(ConsolesEvent::Forgotten { connection: connection.clone() }));
    services.consoles.changed.notify_waiters();
}

/// The connection was disconnected or lost: the console's client closes too, and the tab keeps its output.
fn connection_left(services: &Arc<Services>, connection: &ConnectionId) {
    let Some(console) = console_now(services, connection) else { return };
    if console.status == ConsoleStatus::Closed {
        return;
    }
    services.consoles.live(connection, |live| live.closing = true);
    let closing = Arc::clone(services);
    let client = connection.clone();
    spawn(async move { closing.engines.disconnect(&console_client(&client)).await });
    change(
        services,
        connection,
        ConsoleChange { status: Some(ConsoleStatus::Closed), running: Some(None), ..ConsoleChange::default() },
    );
}

fn follow(services: &Arc<Services>, event: &AppEvent, state: &AppState) {
    if let AppEvent::Tabs(_) = event {
        let now = console_tabs(state);
        let (added, gone) = {
            let mut known = lock(&services.consoles.known);
            let added: Vec<ConnectionId> = now.iter().filter(|each| !known.contains(*each)).cloned().collect();
            let gone: Vec<ConnectionId> = known.iter().filter(|each| !now.contains(*each)).cloned().collect();
            known.extend(added.iter().cloned());
            for connection in &gone {
                known.remove(connection);
            }
            (added, gone)
        };
        for connection in &added {
            opened(services, connection);
        }
        for connection in &gone {
            closed(services, connection);
        }
    }
    if let AppEvent::Connections(ConnectionsEvent::State { connection, state: now, .. }) = event
        && state.consoles.contains_key(connection.as_str())
    {
        if *now == ConnectionStateName::Connected {
            open_if_connected(services, connection);
        } else {
            connection_left(services, connection);
        }
    }
}

/// The console's client was lost by itself: the output says so, and the next command opens it again.
fn dropped(services: &Services, client: &ConnectionId) {
    let Some(connection) = console_owner(client) else { return };
    let Some(console) = console_now(services, &connection) else { return };
    if services.consoles.live(&connection, |live| live.closing) {
        return;
    }
    change(
        services,
        &connection,
        ConsoleChange { status: Some(ConsoleStatus::Closed), running: Some(None), ..ConsoleChange::default() },
    );
    add_entry(services, &connection, notes_entry(services, &console, vec![text::session::CLOSED.to_owned()], None));
}

/// Opens the consoles of the tabs restored, and follows the tabs, the connections and the consoles' clients from then
/// on. The runner is there already: a console of a connection connected opens its client at once.
pub fn start(services: &Arc<Services>) {
    services.consoles.started.store(true, Ordering::SeqCst);
    let restored = console_tabs(&services.state.get());
    lock(&services.consoles.known).extend(restored.iter().cloned());
    for connection in &restored {
        opened(services, connection);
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

/// Closes the client of every console: when Datardo quits.
pub async fn close_all(services: &Services) {
    let known = services.consoles.known();
    futures_util::future::join_all(known.iter().map(|connection| close_client(services, connection))).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_consoles {
        use super::*;

        #[test]
        fn number_the_entries_from_one() {
            let consoles = Consoles::default();
            assert_eq!(consoles.new_entry_id(), 1);
            assert_eq!(consoles.new_entry_id(), 2);
        }

        #[test]
        fn keep_a_console_opening_in_resp3_until_told() {
            let consoles = Consoles::default();
            let connection = ConnectionId::from("c-1");
            assert_eq!(consoles.live(&connection, |live| live.protocol), Protocol::Resp3);
            consoles.live(&connection, |live| live.protocol = Protocol::Resp2);
            assert_eq!(consoles.live(&connection, |live| live.protocol), Protocol::Resp2);
            consoles.forget(&connection);
            assert_eq!(consoles.live(&connection, |live| live.protocol), Protocol::Resp3);
        }

        #[test]
        fn know_the_console_tabs_of_the_state() {
            let mut state = datardo_shared::state::initial_state();
            state.tabs.tabs.push(datardo_shared::state::tabs::Tab {
                id: "t-1".into(),
                shows: TabShows::Console { connection: "c-1".into() },
                section: None,
                memory: None,
                last_active: 0.0,
                loaded: true,
                unsaved: None,
                draft: None,
            });
            assert_eq!(console_tabs(&state).into_iter().collect::<Vec<_>>(), [ConnectionId::from("c-1")]);
        }
    }
}
