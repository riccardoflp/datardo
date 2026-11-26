//! What the parts of the core share once Datardo has started: the state, the data folder, the window, the stores, the
//! engines and the runner. Each area that carries out app steps receives these in `actions/<area>.rs`. Ported from
//! `src/main/services.ts`, with what TypeScript kept in the modules' own variables (the stores, the engines).

use crate::playground_host::PlaygroundHost;
use crate::secrets_kept::SecretsKept;
use crate::shell::Shell;
use crate::state::AppStateHolder;
use crate::stored::{PinsFile, SettingsFile, WindowFile};
use crate::stores::{Kept, Stores, lock};
use crate::tabs::{SessionFile, SessionKeeper};
use datardo_engines::Engines;
use datardo_runner::Runner;
use datardo_runner::StartOptions;
use datardo_runner::WindowDialogs;
use datardo_runner::log::{LogEntry, write_log};
use datardo_runner::notify::{Notice, notify};
use datardo_runner::ports::{Clock, StateHolder};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{Level, Platform};
use datardo_shared::json::Json;
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use datardo_shared::zone::LocalZone;
use datardo_storage::connections::ConnectionsFileKind;
use datardo_storage::formatting::FormattingFile;
use datardo_storage::known_hosts::KnownHostsFile;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

/// Runs a future on the core's runtime (tokio) without waiting for it: what a session does by itself (a timer, a
/// stream asking again). Nothing runs when there is no runtime, as on a test's own thread.
pub fn spawn<F>(future: F) -> Option<tokio::task::JoinHandle<()>>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::runtime::Handle::try_current().ok().map(|runtime| runtime.spawn(future))
}

/// The pieces of the core an area's actions may use.
pub struct Services {
    /// The app's state.
    pub state: Arc<AppStateHolder>,
    /// The data folder in use (data.md).
    pub data_folder: PathBuf,
    /// The system Datardo runs on.
    pub platform: Platform,
    /// The system's local time zone.
    pub zone: LocalZone,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The window and the system around it.
    pub shell: Arc<dyn Shell>,
    /// Every store, written a moment after each change and at quit.
    pub stores: Stores,
    /// The clients of the connections.
    pub engines: Arc<Engines>,
    /// The runner's questions and confirmations in the window, also for what asks outside a plan (the SSH host keys).
    pub dialogs: Arc<WindowDialogs>,
    /// `settings.json`.
    pub settings: Arc<Kept<SettingsFile>>,
    /// `window.json`.
    pub window_file: Arc<Kept<WindowFile>>,
    /// `pins.json`.
    pub pins: Arc<Kept<PinsFile>>,
    /// `known-hosts.json`.
    pub known_hosts: Arc<Kept<KnownHostsFile>>,
    /// `connections.json`.
    pub connections: Arc<Kept<ConnectionsFileKind>>,
    /// `secrets.json` and the keychain's cipher.
    pub secrets: Arc<SecretsKept>,
    /// `session.json`, the open tabs.
    pub session: Arc<SessionKeeper>,
    /// `formatting.json`.
    pub formatting: Arc<Kept<FormattingFile>>,
    /// The program a playground's run is started with: this Datardo.
    pub playground_program: PathBuf,
    /// `state/<connection id>.json` of each connection, opened when an area first needs it.
    pub connection_states: crate::connection_states::ConnectionStates,
    /// The runs of the playgrounds.
    pub playgrounds: PlaygroundHost,
    /// The files the file steps of this session wrote, by path, with their writer (`src/main/opened-files.ts`).
    pub written: Mutex<Vec<(PathBuf, String)>>,
    /// The MCP server, once its area has started (`src/main/mcp/index.ts`).
    pub mcp: OnceLock<Arc<crate::mcp::McpHost>>,
    /// The scheduled tasks, once their area has started (`src/main/tasks.ts`).
    pub tasks: OnceLock<Arc<crate::task_host::TaskHost>>,
    /// The folder last chosen in each area (`backup`, `transfer`), until Datardo quits
    /// (`src/main/actions/transfer.ts`).
    pub last_folders: Mutex<std::collections::HashMap<String, PathBuf>>,
    /// The folder of this run's copies of `gridfs.open`, once made (`src/main/gridfs.ts`).
    pub gridfs_copies: Mutex<Option<PathBuf>>,
    quit_hooks: Mutex<Vec<QuitHook>>,
    /// What the core keeps of each console beside the app's state (`src/main/consoles.ts`).
    pub consoles: crate::consoles::Consoles,
    /// What the core keeps of each Pub/Sub page beside the app's state (`src/main/pubsub.ts`).
    pub pubsub: crate::pubsub::PubSubLives,
    /// The change streams of the Watch changes pages (`src/main/watch-streams.ts`).
    pub watch: crate::watch_streams::WatchStreams,
    /// The searches of the Search documents tabs (`src/main/search.ts`).
    pub searches: crate::search::Searches,
    /// The references kept per connection and database (`src/main/relations.ts`).
    pub relations: crate::relations::Relations,
    /// `undo/index.json`, and how it was found (`src/main/undo.ts`).
    pub undo: crate::undo::UndoHistory,
    /// `home.json`, the recent places and the choices of Home (`src/main/palette.ts`).
    pub home: Arc<Kept<crate::palette::HomeFile>>,
    /// The queries saved for me of each connection (`src/main/saved-queries.ts`).
    pub saved_queries: crate::saved_queries::SavedQueries,
    runner: OnceLock<Weak<Runner>>,
    quitting: AtomicBool,
}

/// What an area does when Datardo quits, before the stores are written for the last time (`services.onQuit`).
pub type QuitHook = Box<dyn FnOnce() + Send>;

/// What [`Services::new`] is made of.
pub struct ServicesParts {
    /// The app's state.
    pub state: Arc<AppStateHolder>,
    /// The data folder.
    pub data_folder: PathBuf,
    /// The system.
    pub platform: Platform,
    /// The system's local time zone.
    pub zone: LocalZone,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The window and the system around it.
    pub shell: Arc<dyn Shell>,
    /// The engines.
    pub engines: Arc<Engines>,
    /// The secret storage.
    pub secrets: SecretsKept,
    /// The program a playground's run is started with.
    pub playground_program: PathBuf,
}

impl Services {
    /// The services, with their stores opened but not read yet.
    #[must_use]
    pub fn new(parts: ServicesParts) -> Arc<Self> {
        Arc::new_cyclic(|myself: &Weak<Services>| {
            let folder = parts.data_folder.clone();
            let said = |what: &'static str, feature: &'static str, notified: bool| {
                let services = myself.clone();
                Box::new(move |error: &std::io::Error| {
                    let Some(services) = services.upgrade() else { return };
                    let text = format!("{what} could not be saved: {error}");
                    if notified {
                        services.notify(Notice::new(feature, Level::Error, text));
                    } else {
                        services.log(feature, LogKind::Info, text);
                    }
                }) as crate::stores::WriteFailed
            };
            let secrets_said = said("The passwords", "connection.save", true);
            Services {
                dialogs: Arc::new(WindowDialogs::new(Arc::clone(&parts.state) as Arc<dyn StateHolder>)),
                settings: Arc::new(Kept::new(&folder, SettingsFile, said("The settings", "settings.change", true))),
                window_file: Arc::new(Kept::new(
                    &folder,
                    WindowFile,
                    said("The size and place of the window", "window.remember", false),
                )),
                pins: Arc::new(Kept::new(&folder, PinsFile, said("The pins", "nav.pin", false))),
                known_hosts: Arc::new(Kept::new(
                    &folder,
                    KnownHostsFile,
                    said("The known hosts", "connection.trust-host-key", true),
                )),
                connections: Arc::new(Kept::new(
                    &folder,
                    ConnectionsFileKind,
                    said("The connections", "connection.save", true),
                )),
                secrets: Arc::new(parts.secrets.with_failure(secrets_said)),
                formatting: Arc::new(Kept::new(
                    &folder,
                    FormattingFile,
                    said("The formatting rules", "table.formatting", false),
                )),
                session: Arc::new(SessionKeeper::new(
                    Kept::new(&folder, SessionFile, said("The open tabs", "tab.restore", true)),
                    myself.clone(),
                )),
                connection_states: crate::connection_states::ConnectionStates::default(),
                playgrounds: PlaygroundHost::default(),
                written: Mutex::new(Vec::new()),
                mcp: OnceLock::new(),
                tasks: OnceLock::new(),
                last_folders: Mutex::new(std::collections::HashMap::new()),
                gridfs_copies: Mutex::new(None),
                quit_hooks: Mutex::new(Vec::new()),
                consoles: crate::consoles::Consoles::default(),
                pubsub: crate::pubsub::PubSubLives::default(),
                watch: crate::watch_streams::WatchStreams::default(),
                searches: crate::search::Searches::default(),
                relations: crate::relations::Relations::default(),
                undo: crate::undo::UndoHistory::new(Kept::new(
                    &folder,
                    datardo_storage::undo::UndoIndexFile,
                    said("The undo history", "undo.record", true),
                )),
                home: Arc::new(crate::palette::home_store(&folder, said("The recent places", "palette.recent", false))),
                saved_queries: crate::saved_queries::SavedQueries::default(),
                state: parts.state,
                data_folder: parts.data_folder,
                platform: parts.platform,
                zone: parts.zone,
                clock: parts.clock,
                shell: parts.shell,
                stores: Stores::new(),
                engines: parts.engines,
                playground_program: parts.playground_program,
                runner: OnceLock::new(),
                quitting: AtomicBool::new(false),
            }
        })
    }

    /// Gives the services the runner, once it is made with its ports (which hold the services).
    pub fn set_runner(&self, runner: &Arc<Runner>) {
        let _ = self.runner.set(Arc::downgrade(runner));
    }

    /// The runner, once it is made.
    #[must_use]
    pub fn runner(&self) -> Option<Arc<Runner>> {
        self.runner.get().and_then(Weak::upgrade)
    }

    /// Starts a feature as the window does: for what starts by itself (the check for a newer version), or an app step
    /// that is the save of a page (`tab.save`).
    pub async fn start(&self, intent: Intent) -> IntentResult {
        match self.runner() {
            Some(runner) => runner.start(intent, StartOptions::default()).await,
            None => IntentResult::Failed { message: "Datardo is not ready yet.".to_owned(), details: None },
        }
    }

    /// An intent of the app, with its arguments.
    #[must_use]
    pub fn app_intent(feature: &str, args: Option<Json>) -> Intent {
        Intent { feature: feature.into(), target: Target::App, place: None, args }
    }

    /// Writes a line in the Log, as `[<feature>] <text>`.
    pub fn log(&self, feature: &str, kind: LogKind, text: impl Into<String>) {
        write_log(self.state.as_ref(), self.clock.as_ref(), vec![LogEntry::new(feature, kind, text)]);
    }

    /// Writes a line in the Log on a connection.
    pub fn log_on(&self, feature: &str, kind: LogKind, text: impl Into<String>, connection: Option<String>) {
        write_log(self.state.as_ref(), self.clock.as_ref(), vec![LogEntry::new(feature, kind, text).on(connection)]);
    }

    /// Writes a notice in the Log and shows it.
    pub fn notify(&self, notice: Notice) {
        notify(self.state.as_ref(), self.clock.as_ref(), notice);
    }

    /// The time now, in milliseconds since 1970.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.clock.now()
    }

    /// Whether Datardo is quitting: the window then closes without asking.
    #[must_use]
    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// Datardo is quitting from now on.
    pub fn set_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    /// Does `hook` when Datardo quits, before the stores are written for the last time.
    pub fn on_quit(&self, hook: QuitHook) {
        lock(&self.quit_hooks).push(hook);
    }

    /// Does what the areas asked to do at quit, once.
    pub fn run_quit_hooks(&self) {
        let hooks = std::mem::take(&mut *lock(&self.quit_hooks));
        for hook in hooks {
            hook();
        }
    }

    /// Records a file a step of this session wrote, with its writer: only such a file may be opened with the system's
    /// program (R14.10, `src/main/opened-files.ts`).
    pub fn record_written(&self, path: PathBuf, writer: &str) {
        if !path.as_os_str().is_empty() {
            lock(&self.written).push((path, writer.to_owned()));
        }
    }
}
