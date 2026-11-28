//! The core the window talks to (`Core`): the app's state behind its lock, the runner with the real ports, the stored
//! files of the data folder, the secret storage and the engines. Ported from `src/main/index.ts` (`startDatardo`, the
//! runner's ports) and `src/main/bridge.ts` (what each command of the bridge does).
//!
//! It needs no window: the application gives it its [`Shell`], the tests [`crate::shell::NoWindow`].

use crate::actions::app_actions;
use crate::console_commands::WithConsoles;
use crate::core::{Core, CoreFuture, Events, platform};
use crate::files::Files;
use crate::ports::{ConnectionsPort, EnginesPort, FeedsPort};
use crate::pubsub_commands::{WithPubSub, start_with_pubsub};
use crate::secrets_kept::SecretsKept;
use crate::services::{Services, ServicesParts};
use crate::shell::{Choosing, FileDialog, Filter, Shell};
use crate::state::AppStateHolder;
use crate::stores::TICK;
use datardo_engines::Engines;
use datardo_features::runner::notify::{EndedWork, notifies_the_system};
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_runner::ports::{Features, RunnerPorts, StateHolder, SystemClock};
use datardo_runner::{ReadHandle, Runner, StartOptions};
use datardo_shared::bridge::{DialogAnswer, Dismissal, DismissalKind, ExportResult, Intent, IntentResult};
use datardo_shared::feature::{Failure, Platform};
use datardo_shared::ids::WorkId;
use datardo_shared::json::Json;
use datardo_shared::state::app::{AppInfoEvent, AppInfoState, Runtime};
use datardo_shared::state::runner::{LogKind, RunnerEvent};
use datardo_shared::state::tabs::TabsEvent;
use datardo_shared::state::{AppEvent, initial_state};
use datardo_shared::zone::LocalZone;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::SecretCipher;
use datardo_storage::write_atomically;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the core is started with.
pub struct CoreOptions {
    /// The data folder, already locked for this instance.
    pub data_folder: PathBuf,
    /// Datardo's version.
    pub version: String,
    /// What runs Datardo, as About shows it.
    pub runtime: Runtime,
    /// The window and the system around it.
    pub shell: Arc<dyn Shell>,
    /// The cipher of the secret storage: the keychain's.
    pub cipher: Box<dyn SecretCipher>,
    /// How the Electron application encrypted its secrets, asked once when `secrets.json` still has some.
    pub electron: Box<dyn FnOnce() -> ElectronScheme + Send>,
    /// The features the runner starts.
    pub features: Arc<dyn Features>,
    /// The program a playground's run is started with: this Datardo.
    pub playground_program: PathBuf,
    /// Where every event of the state goes: the window.
    pub events: Events,
    /// The system's local time zone, which every feature's context carries ([`crate::zone::system_zone`]).
    pub zone: LocalZone,
}

/// The core, started.
pub struct RealCore {
    services: Arc<Services>,
    runner: Arc<Runner>,
}

/// The system and its architecture as About shows them: `Windows 11 x64`, `macOS 15.1 arm64`, `Linux 6.8 x64`.
/// The identifiers of the features the runner can start, sorted and once each, for `app.features` of the state.
fn feature_ids(features: &dyn Features) -> Vec<String> {
    let mut ids = features.ids();
    ids.sort();
    ids.dedup();
    ids
}

fn system_name(platform: Platform) -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    };
    match platform {
        Platform::Linux => {
            let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
            let short: Vec<&str> = release.trim().split('.').take(2).collect();
            format!("Linux {} {arch}", short.join("."))
        }
        Platform::Macos => format!("macOS {arch}"),
        Platform::Windows => format!("Windows {arch}"),
    }
}

/// What the end of some work says in the system's notification when it did not fail.
const WORK_ENDED: &str = "The work you started has ended.";

/// Work that ran longer than 30 seconds and ended while the window was not in front notifies the system too
/// (`runner.notify`), with its error when it failed.
fn tell_the_system(services: &Services, ran: Duration, error: Option<&str>) {
    let state = services.state.get();
    let on = matches!(setting(&state.settings, "datardo.runner.systemNotifications"), Ok(SettingValue::Boolean(true)));
    #[allow(clippy::cast_precision_loss)]
    let work = EndedWork { duration_ms: ran.as_millis() as f64, window_in_front: state.window.focused, setting: on };
    if notifies_the_system(work) {
        services.shell.notify_system(error.unwrap_or(WORK_ENDED), Vec::new());
    }
}

/// What follows each feature the window starts, once it has ended (`followIntents` of `src/main/bridge.ts`): the query
/// and the pipeline a collection tab keeps, the choices of its chart, the references kept, and the system told of work
/// that ended while the window was not in front.
pub fn follow_intent(services: &Arc<Services>, intent: &Intent, result: &IntentResult, ran: Duration) {
    crate::query::keep_tab_query(services, intent, result);
    crate::aggregate::keep_tab_pipeline(services, intent, result);
    crate::chart::keep_chart_choices(services, intent, result);
    crate::relations::follow_intent(services, intent, result);
    let error = match result {
        IntentResult::Failed { message, .. } => Some(message.as_str()),
        _ => None,
    };
    tell_the_system(services, ran, error);
}

#[cfg(unix)]
fn change_mode(path: &std::path::Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn change_mode(_path: &std::path::Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

impl RealCore {
    /// Starts the core: the state says which Datardo runs, the data folder is closed to others (R14.11), each area
    /// loads its files, the runner is made with its ports, and the stores are written from now on. Must be called on
    /// the runtime of tokio.
    ///
    /// # Errors
    /// When two areas name an action alike.
    pub fn start(options: CoreOptions) -> Result<Arc<Self>, String> {
        Self::start_with(options, |ports| ports)
    }

    /// Starts the core as [`RealCore::start`] does, with the runner's ports changed by `ports` first: the test bridge
    /// adds the features and the connections of the UI tests there.
    ///
    /// # Errors
    /// When two areas name an action alike.
    pub fn start_with(
        options: CoreOptions,
        ports: impl FnOnce(RunnerPorts) -> RunnerPorts,
    ) -> Result<Arc<Self>, String> {
        let platform = platform();
        let state = AppStateHolder::new(initial_state(), options.events);
        state.dispatch(AppEvent::App(AppInfoEvent::Started {
            info: AppInfoState {
                version: options.version,
                platform,
                system: system_name(platform),
                runtime: options.runtime,
                data_folder: options.data_folder.to_string_lossy().into_owned(),
                features: feature_ids(options.features.as_ref()),
            },
        }));
        let services = Services::new(ServicesParts {
            state: Arc::clone(&state),
            data_folder: options.data_folder.clone(),
            platform,
            zone: options.zone,
            clock: Arc::new(SystemClock),
            shell: options.shell,
            engines: Engines::new(),
            secrets: SecretsKept::new(&options.data_folder, options.cipher),
            playground_program: options.playground_program,
        });
        // Before any store reads its file: what an older version wrote with the umask's modes is closed (R14.11).
        let mut said = |text: &str| services.log("window.open-data-folder", LogKind::Error, text);
        datardo_storage::modes::close_data_folder_with(&options.data_folder, &mut said, &mut change_mode);
        let registry = app_actions(&services)?;
        let oplog = crate::oplog::OplogClientsPort::new(Arc::downgrade(&services));
        let runner = Runner::new(ports(RunnerPorts {
            features: options.features,
            engines: Arc::new(WithPubSub {
                inner: Arc::new(WithConsoles {
                    inner: Arc::new(EnginesPort(Arc::clone(&services.engines))),
                    services: Arc::downgrade(&services),
                }),
                services: Arc::downgrade(&services),
            }),
            app_actions: Arc::new(registry),
            files: Arc::new(Files(Arc::downgrade(&services))),
            dialogs: Arc::clone(&services.dialogs) as _,
            state: Arc::clone(&state) as Arc<dyn StateHolder>,
            platform,
            zone: services.zone,
            connections: Arc::new(ConnectionsPort(Arc::downgrade(&services))),
            clock: Arc::new(SystemClock),
            oplog: Some(Arc::clone(&oplog) as _),
            feeds: Some(Arc::new(FeedsPort(Arc::clone(&services.engines)))),
            fed_summary: Some(Arc::new(datardo_features::transfer::ends::summary::fed_summary)),
            ends_with_own_message: Some(crate::transfer_steps::own_message_port()),
        }));
        services.set_runner(&runner);
        forget_reads_of_closed_tabs(&services, &runner);
        crate::areas::load_settings(&services);
        crate::connections::load(&services, options.electron);
        crate::undo::start(&services);
        crate::oplog::start(&services, &oplog);
        crate::areas::load_known_hosts(&services);
        crate::areas::load_pins(&services);
        // Before the tabs are restored, so that the playground of each restored tab is loaded.
        crate::actions::playground::start(&services);
        // Before the tabs are restored, so that each restored Watch changes tab gets its page.
        crate::watch::start(&services);
        crate::tabs::load(&services);
        crate::palette::start(&services);
        crate::table::start(&services);
        crate::areas::load_formatting(&services);
        crate::consoles::start(&services);
        crate::pubsub::start(&services);
        crate::search::start(&services);
        crate::relations::start(&services);
        crate::areas::load_window_file(&services);
        crate::tasks::start(&services);
        crate::gridfs::start(&services);
        crate::mcp::start(&services);
        let ticking = Arc::downgrade(&services);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(TICK);
            loop {
                every.tick().await;
                let Some(services) = ticking.upgrade() else { return };
                services.stores.tick(Instant::now());
            }
        });
        Ok(Arc::new(Self { services, runner }))
    }

    /// What the parts of the core share: for the window's events and the tests.
    #[must_use]
    pub fn services(&self) -> &Arc<Services> {
        &self.services
    }

    /// Starts an intent as the window does, without what follows the window's features: what the window's own events
    /// start and wait for (the close button).
    pub async fn start_intent(&self, intent: Intent) -> IntentResult {
        // **Run now** of the page runs as the scheduler's runs do (`task_runs.rs`).
        if let Some(run) = crate::tasks::task_run_of(&self.services, &intent) {
            return run.await;
        }
        start_with_pubsub(&self.services, &self.runner, intent).await
    }

    /// Starts intents one after the other, each once the one before it has ended: what the entries of the tray's menu
    /// and a click on a notification of the system start.
    pub async fn start_each(&self, intents: Vec<Intent>) {
        for intent in intents {
            self.runner.start(intent, StartOptions::default()).await;
        }
    }

    /// Starts an intent of the app, as the window would, without waiting for it: what the window's own events start
    /// (the close button, a move, a second instance).
    pub fn start_soon(self: &Arc<Self>, feature: &str, args: Option<Json>) {
        let core = Arc::clone(self);
        let intent = Services::app_intent(feature, args);
        tokio::spawn(async move { core.runner.start(intent, StartOptions::default()).await });
    }
}

/// A tab that closes takes its continuing reads with it (D84): their identifiers start with the tab's.
fn forget_reads_of_closed_tabs(services: &Services, runner: &Arc<Runner>) {
    let runner = Arc::downgrade(runner);
    services.state.listen(Arc::new(move |event, _| {
        if let (AppEvent::Tabs(TabsEvent::Closed { tab, .. }), Some(runner)) = (event, runner.upgrade()) {
            runner.reads().forget_tab(tab.as_str());
        }
    }));
}

impl Core for RealCore {
    fn state(&self) -> CoreFuture<'_, Json> {
        Box::pin(async move { self.services.state.json() })
    }

    /// What the window starts goes through what the Pub/Sub pages and the consoles add around their features; once it
    /// has ended, what follows the window's features is told ([`follow_intent`]).
    /// A continuing read goes to the runner as it is: nothing the Pub/Sub pages or the consoles add concerns it.
    fn start_read(&self, intent: Intent, read: ReadHandle) -> CoreFuture<'_, IntentResult> {
        Box::pin(async move {
            let started = Instant::now();
            let result = if read.read.is_some() {
                self.runner.start(intent.clone(), StartOptions { read, ..StartOptions::default() }).await
            } else {
                self.start_intent(intent.clone()).await
            };
            follow_intent(&self.services, &intent, &result, started.elapsed());
            result
        })
    }

    fn stop_read(&self, read: String, forget: bool) -> CoreFuture<'_, ()> {
        self.runner.reads().stop(&read, forget);
        Box::pin(async {})
    }

    fn answer(&self, answer: DialogAnswer) -> CoreFuture<'_, ()> {
        self.services.dialogs.answer(answer);
        Box::pin(async {})
    }

    fn cancel(&self, work: WorkId) -> CoreFuture<'_, ()> {
        self.runner.cancel(&work);
        Box::pin(async {})
    }

    fn dismiss(&self, dismissal: Dismissal) -> CoreFuture<'_, ()> {
        let event = match dismissal.kind {
            DismissalKind::Notification => RunnerEvent::NotificationClosed { id: dismissal.id },
            DismissalKind::Work => RunnerEvent::WorkEnded { id: WorkId::from(dismissal.id) },
        };
        self.services.state.dispatch(AppEvent::Runner(event));
        Box::pin(async {})
    }

    fn clear_log(&self) -> CoreFuture<'_, ()> {
        self.services.state.dispatch(AppEvent::Runner(RunnerEvent::LogCleared));
        Box::pin(async {})
    }

    /// **Export…** of the Log: the file the user chooses, written with the lines shown.
    fn export_log(&self, text: String) -> CoreFuture<'_, Result<ExportResult, Failure>> {
        Box::pin(async move {
            let mut dialog = FileDialog::new(Choosing::SaveFile, "Export the Log");
            dialog.default_path = Some(PathBuf::from("datardo-log.txt"));
            dialog.filters =
                vec![Filter { name: "Text".to_owned(), extensions: vec!["txt".to_owned(), "log".to_owned()] }];
            let Some(path) = self.services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty())
            else {
                return Ok(ExportResult::Cancelled);
            };
            write_atomically(&path, format!("{text}\n").as_bytes(), false)
                .map_err(|error| Failure::new(error.to_string()))?;
            Ok(ExportResult::Written { path: path.to_string_lossy().into_owned() })
        })
    }
}
