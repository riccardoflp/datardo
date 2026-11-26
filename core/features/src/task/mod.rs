//! Ported from `src/features/task/index.ts`
//! The scheduled tasks area (task.md): backups and exports that run at their times while Datardo is open, their runs,
//! their outputs and retention. Ported from `src/features/task`, a module a file.
//!
//! [`features`] lists the Operations of the area, as the runner starts them, with the opening of its page and the
//! reads of the form (its default folder, **Browse…**). Derivations and views are not listed; the tasks and their
//! states are in the app's state, and what is on disk is given by the main process (`args.disk`).

use datardo_shared::feature::RunnableFeature;

pub mod cancel;
pub mod commands;
pub mod delete;
pub mod due;
pub mod edit;
pub mod editing;
pub mod enable;
pub mod file_names;
pub mod missed;
pub mod next_runs;
pub mod notify;
pub mod retention;
pub mod run;
pub mod show;
pub mod text;
pub mod tray;
pub mod types;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(edit::EDIT),
        RunnableFeature::Operation(run::RUN),
        RunnableFeature::Operation(missed::MISSED),
        RunnableFeature::Operation(cancel::CANCEL),
        RunnableFeature::Operation(retention::RETENTION),
        RunnableFeature::Operation(delete::DELETE),
        RunnableFeature::Operation(enable::ENABLE),
        RunnableFeature::Operation(show::OPEN),
        RunnableFeature::Read(editing::form_request::DEFAULT_FOLDER_READ),
        RunnableFeature::Read(editing::form_request::FOLDER_DIALOG),
    ]
}

/// What the unit tests of the area start from (`test/unit/task/harness.ts`): the time zone Europe/Rome (the cards'
/// worked examples are in it), times written as local dates, the saved connections Local (MongoDB) and Cache local
/// (Redis), a task and the app's state that holds it.
#[cfg(test)]
pub(crate) mod testing {
    use datardo_shared::connection::{ConnectionView, SavedConnection, SecretsSaved};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::{Answers, Context, Outcome, Platform, StartedBy};
    use datardo_shared::ids::{ConnectionId, FeatureId};
    use datardo_shared::json::Json;
    use datardo_shared::state::tasks::{
        RunProgress, Schedule, ScheduledTask, TaskFormat, TaskKind, TaskState, TasksState, initial_tasks_state, task_id,
    };
    use datardo_shared::state::{AppState, Record, initial_state};
    use datardo_shared::zone::{Change, Daylight, LocalZone, RuleDay};
    use std::sync::Arc;

    /// Europe/Rome: `CET-1CEST,M3.5.0,M10.5.0/3`.
    pub(crate) const ROME: LocalZone = LocalZone {
        standard: 3600,
        daylight: Some(Daylight {
            offset: 7200,
            start: Change { day: RuleDay::Month { month: 3, week: 5, weekday: 0 }, time: 7200 },
            end: Change { day: RuleDay::Month { month: 10, week: 5, weekday: 0 }, time: 10_800 },
        }),
    };

    /// A local time in Europe/Rome: year, month from 1, day, then hours, minutes and seconds when given.
    pub(crate) fn at(parts: &[i64]) -> f64 {
        let part = |index: usize, default: i64| parts.get(index).copied().unwrap_or(default);
        ROME.time(part(0, 2026), part(1, 1) - 1, part(2, 1), part(3, 0), part(4, 0), part(5, 0)).unwrap()
    }

    /// A time as `YYYY-MM-DD HH:MM` in local time, to compare with the cards.
    pub(crate) fn local(time: Option<f64>) -> String {
        let Some(date) = time.and_then(|time| ROME.fields(time)) else {
            return "none".to_owned();
        };
        format!("{}-{:02}-{:02} {:02}:{:02}", date.year, date.month + 1, date.date, date.hours, date.minutes)
    }

    /// A saved connection.
    pub(crate) fn connection(id: &str, name: &str, change: impl FnOnce(&mut ConnectionView)) -> ConnectionView {
        let mut connection = ConnectionView {
            saved: SavedConnection {
                id: ConnectionId::from(id),
                name: name.to_owned(),
                engine: EngineName::Mongodb,
                hosts: "db1:27017".to_owned(),
                folder: None,
                color: None,
                database_colors: None,
                collection_colors: None,
                excluded: None,
                exclusions: None,
                read_only: false,
                keeps_undo: true,
                tls: None,
                ssh: None,
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: None,
            secrets: SecretsSaved { connection_string: true, ..SecretsSaved::default() },
        };
        change(&mut connection);
        connection
    }

    /// Local, on MongoDB, blue.
    pub(crate) fn local_connection() -> ConnectionView {
        connection("c-local", "Local", |connection| {
            connection.saved.color =
                Some(datardo_shared::color::ConnectionColor::Preset(datardo_shared::color::PresetColor::Blue));
        })
    }

    /// Cache local, on Redis.
    pub(crate) fn cache_connection() -> ConnectionView {
        connection("c-cache", "Cache local", |connection| {
            connection.saved.engine = EngineName::Redis;
            connection.saved.hosts = "cache:6379".to_owned();
        })
    }

    /// A daily backup of `shop` on Local at 02:00 into `D:\backups`, keeping 7, created on 1 January 2026.
    pub(crate) fn task(change: impl FnOnce(&mut ScheduledTask)) -> ScheduledTask {
        let mut task = ScheduledTask {
            id: task_id("t-1"),
            name: "Back up shop".to_owned(),
            engine: EngineName::Mongodb,
            kind: TaskKind::Backup,
            enabled: true,
            connection: ConnectionId::from("c-local"),
            database: Some("shop".to_owned()),
            collection: None,
            format: TaskFormat::Archive,
            filter: None,
            projection: None,
            folder: "D:\\backups".to_owned(),
            pattern: "{name}_{date}_{time}".to_owned(),
            schedule: Schedule::Daily { time: "02:00".to_owned() },
            keep: 7,
            run_missed: false,
            notify_success: false,
            since: at(&[2026, 1, 1]),
        };
        change(&mut task);
        task
    }

    /// The tasks part of the state with these tasks, their states and their runs in progress.
    pub(crate) fn tasks_with(
        tasks: Vec<ScheduledTask>,
        states: Vec<(&str, TaskState)>,
        running: Vec<(&str, RunProgress)>,
    ) -> TasksState {
        let mut each_state = Record::new();
        for (id, state) in states {
            each_state.insert(id, state);
        }
        let mut each_run = Record::new();
        for (id, run) in running {
            each_run.insert(id, run);
        }
        TasksState { tasks, states: each_state, running: each_run, ..initial_tasks_state() }
    }

    /// The app's state with the tasks part and the saved connections Local and Cache local.
    pub(crate) fn app_state_with(tasks: TasksState) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.saved = vec![local_connection(), cache_connection()];
        state.tasks = tasks;
        state
    }

    /// A context of the feature at `now`, in Europe/Rome.
    pub(crate) fn context_of(feature: &str, state: AppState, now: f64) -> Context {
        Context {
            feature: FeatureId::from(feature),
            now,
            platform: Platform::Windows,
            started_by: StartedBy::Task,
            place: None,
            target: datardo_shared::target::Target::App,
            state: Arc::new(state),
            zone: ROME,
        }
    }

    /// The answers of a plan.
    pub(crate) fn answers(value: Json) -> Answers {
        value.as_object().cloned().unwrap()
    }

    /// The steps of a plan as JSON, or none when the outcome is not a plan.
    pub(crate) fn steps_json(outcome: &Outcome) -> Vec<Json> {
        match outcome {
            Outcome::Run { plan } => plan.steps.iter().map(|step| serde_json::to_value(step).unwrap()).collect(),
            _ => Vec::new(),
        }
    }

    /// The texts of the steps of a plan.
    pub(crate) fn step_texts(outcome: &Outcome) -> Vec<String> {
        match outcome {
            Outcome::Run { plan } => plan.steps.iter().map(|step| step.text().to_owned()).collect(),
            _ => Vec::new(),
        }
    }
}
