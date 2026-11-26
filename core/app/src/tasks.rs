//! Ported from `src/main/tasks.ts`
//!
//! The scheduled tasks in the core: their files loaded into the app's state at start, the scheduler started, whether
//! closing the window keeps Datardo running in the tray worked out whenever the tasks or the settings change
//! (`task.tray`), and the [`TaskHost`] the actions, the file writer and the bridge use.

use crate::actions::transfer::last_folder_of;
use crate::services::Services;
use crate::task_host::{RunBook, TaskHost, TaskSystem};
use crate::task_runs::run_task;
use crate::task_scheduler::Scheduler;
use crate::task_store::TaskStore;
use datardo_features::task::text::plan_text;
use datardo_features::task::tray::keeps_running;
use datardo_runner::notify::Notice;
use datardo_runner::ports::{PortFuture, StateHolder};
use datardo_runner::{Runner, StartOptions};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{Level, NotificationAction, StartedBy};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::tasks::{RunTrigger, TasksEvent};
use datardo_shared::state::window::{WindowChange, WindowEvent};
use datardo_shared::state::{AppEvent, AppState, Record};
use datardo_shared::target::Target;
use datardo_storage::Found;
use std::io;
use std::sync::{Arc, Weak};

/// **Run now** (`task.run@list`), sent by the window: the run started as the scheduler starts one; `None` for any other
/// intent, which the runner starts.
#[must_use]
pub fn task_run_of(services: &Services, intent: &Intent) -> Option<PortFuture<'static, IntentResult>> {
    if intent.feature.as_str() != "task.run" {
        return None;
    }
    let host = services.tasks.get().cloned()?;
    let task = intent.args.as_ref()?.as_object()?.get("task")?.as_str()?.to_owned();
    Some(Box::pin(async move { run_task(&host, &task, RunTrigger::Manual).await }))
}

/// The rest of the core, as the tasks reach it.
struct ServicesSystem(Weak<Services>);

impl TaskSystem for ServicesSystem {
    fn runner(&self) -> Option<Arc<Runner>> {
        self.0.upgrade()?.runner()
    }

    /// `connection.connect`, asking nothing, for a run: the error when the connection cannot be reached.
    fn connect(&self, connection: ConnectionId) -> PortFuture<'static, Option<String>> {
        let services = self.0.clone();
        Box::pin(async move {
            let services = services.upgrade()?;
            let runner = services.runner()?;
            let intent = Intent {
                feature: "connection.connect".into(),
                target: Target::Connection { connection: connection.clone() },
                place: None,
                args: None,
            };
            match runner.start(intent, StartOptions::by(StartedBy::Task)).await {
                IntentResult::Failed { message, .. } | IntentResult::Refused { message, .. } => Some(message),
                _ if services.engines.is_connected(&connection) => None,
                _ => Some(plan_text::NOT_CONNECTED.to_owned()),
            }
        })
    }

    fn is_connected(&self, connection: &ConnectionId) -> bool {
        self.0.upgrade().is_some_and(|services| services.engines.is_connected(connection))
    }

    fn is_hidden(&self) -> bool {
        self.0.upgrade().is_none_or(|services| services.shell.is_hidden())
    }

    /// The system's notification, whose click shows the window with the page of the tasks.
    fn notify_system(&self, text: &str) {
        if let Some(services) = self.0.upgrade() {
            let click =
                vec![Services::app_intent("window.single-instance", None), Services::app_intent("task.show", None)];
            services.shell.notify_system(text, click);
        }
    }

    fn default_folder(&self) -> String {
        self.0
            .upgrade()
            .map(|services| last_folder_of(&services, "backup").to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

fn tell_how_found(services: &Services, found: &io::Result<Found>) {
    match found {
        Ok(Found::Newer { .. }) => services.notify(Notice::new("task.show", Level::Warning, plan_text::NEWER_TASKS)),
        Ok(Found::Damaged { set_aside_as }) => {
            let mut notice =
                Notice::new("task.show", Level::Warning, plan_text::damaged_tasks(&set_aside_as.to_string_lossy()));
            notice.actions = Some(vec![NotificationAction {
                label: plan_text::OPEN_DATA_FOLDER.to_owned(),
                element: None,
                feature: "window.open-data-folder".into(),
                target: Target::App,
                args: None,
            }]);
            services.notify(notice);
        }
        _ => {}
    }
}

/// `task.tray`: closing the window keeps Datardo running while the setting is on and a task is enabled.
fn follow_the_tray(services: &Arc<Services>) {
    let update = |state: &dyn StateHolder, now: &AppState| {
        let keeps = keeps_running(&now.settings, &now.tasks.tasks);
        if now.window.close_keeps_running != keeps {
            state.dispatch(AppEvent::Window(WindowEvent::Changed {
                window: WindowChange { close_keeps_running: Some(keeps), ..WindowChange::default() },
            }));
        }
    };
    update(services.state.as_ref(), &services.state.get());
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, now| {
        if matches!(event, AppEvent::Tasks(_) | AppEvent::Settings(_))
            && let Some(services) = weak.upgrade()
        {
            update(services.state.as_ref(), now);
        }
    }));
}

/// Loads the tasks and their states, then starts the scheduler; at quit it stops, and the files are written with the
/// other stores. Must be called on the runtime of tokio.
pub fn start(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    let store = Arc::new(TaskStore::new(
        &services.data_folder,
        Arc::new(move |error: &io::Error| {
            if let Some(services) = weak.upgrade() {
                services.notify(Notice::new("task.edit", Level::Error, plan_text::not_saved(&error.to_string())));
            }
        }),
    ));
    let loaded = store.load();
    let states: Record<_> = loaded.states.into_iter().collect();
    services.state.dispatch(AppEvent::Tasks(TasksEvent::Loaded {
        tasks: loaded.tasks,
        states,
        writable: crate::task_store::TaskFiles::is_writable(store.as_ref()),
    }));
    tell_how_found(services, &loaded.found);
    services.stores.add(Arc::clone(&store) as Arc<dyn crate::stores::Flushable>);
    let host = Arc::new(TaskHost {
        state: Arc::clone(&services.state) as Arc<dyn StateHolder>,
        files: store,
        clock: Arc::clone(&services.clock),
        platform: services.platform,
        zone: services.zone,
        system: Arc::new(ServicesSystem(Arc::downgrade(services))),
        engines: Arc::clone(&services.engines),
        book: RunBook::new(),
    });
    let _ = services.tasks.set(Arc::clone(&host));
    follow_the_tray(services);
    let scheduler = Scheduler::start(&host);
    services.on_quit(Box::new(move || scheduler.stop()));
}
