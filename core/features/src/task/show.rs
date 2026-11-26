//! Ported from `src/features/task/show.ts`
//! Feature: task.show — the Scheduled tasks page: the tasks with when they run, the next run and the last result,
//! and, for a task, its last 20 runs with what they wrote.
//!
//! The TypeScript wrote the times of the page in the local time of its process; here the zone is given in
//! [`ShowState::zone`], as the schedules of the area take it ([`LocalZone`]).

use super::due::next_task_run;
use super::file_names::writes_folder;
use super::local_time::LocalZone;
use super::next_runs::{describe_schedule, when_text};
use super::text::{counted, format_label, page_text};
use super::tray::keeps_running;
use super::types::{arguments_of, state_of};
use crate::javascript::{math_round, to_fixed};
use crate::transfer::ask::choose_path::{PathAction, path_step};
use datardo_shared::color::ConnectionColor;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::tasks::{
    PageMessage, RunStatus, ScheduledTask, TaskId, TaskKind, TaskRun, TaskState, TasksState,
};
use datardo_shared::text_units::js_number_text;
use serde::Serialize;

/// What the page is drawn from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShowState<'a> {
    /// The tasks part of the state.
    pub tasks: &'a TasksState,
    /// The saved connections, for their names and colors.
    pub connections: &'a [ConnectionView],
    /// The settings.
    pub settings: &'a SettingsState,
    /// The time, in milliseconds since 1970.
    pub now: f64,
    /// The local time zone the times are written in.
    pub zone: LocalZone,
}

/// The source of a task: its connection's name and color, or that the connection was removed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SourceView {
    /// `Local › shop.orders`.
    pub text: String,
    /// Shown in the error color.
    pub removed: bool,
    /// The connection's color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
}

/// The status of the last run as the list shows it: how it ended, `running`, or `never`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LastRunStatus {
    /// It ran to its end.
    Done,
    /// It failed.
    Failed,
    /// It was skipped.
    Skipped,
    /// It was cancelled.
    Cancelled,
    /// It was missed.
    Missed,
    /// It is running.
    Running,
    /// The task never ran.
    Never,
}

impl From<RunStatus> for LastRunStatus {
    fn from(status: RunStatus) -> Self {
        match status {
            RunStatus::Done => Self::Done,
            RunStatus::Failed => Self::Failed,
            RunStatus::Skipped => Self::Skipped,
            RunStatus::Cancelled => Self::Cancelled,
            RunStatus::Missed => Self::Missed,
        }
    }
}

/// The last run as the list shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LastRunView {
    /// `done`, `failed`…, `running`, or `never`.
    pub status: LastRunStatus,
    /// The status in words.
    pub text: String,
    /// When it started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// For a successful run its numbers, for a failed one its error, while running what it is doing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

/// **Run now**, or **Cancel** while the task runs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RunButton {
    /// **Run now**.
    Run {
        /// Its text.
        label: &'static str,
        /// Its tooltip.
        tooltip: &'static str,
        /// `task.run@list`.
        element: &'static str,
    },
    /// **Cancel**.
    Cancel {
        /// Its text.
        label: &'static str,
        /// Its tooltip.
        tooltip: &'static str,
        /// `task.cancel@list`.
        element: &'static str,
    },
}

/// The file or folder a run wrote: a link that shows it in the file manager, greyed once retention deleted it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RunOutputView {
    /// Its name.
    pub name: String,
    /// Its path.
    pub path: String,
    /// Whether retention deleted it.
    pub deleted: bool,
    /// *Deleted by retention* once it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<&'static str>,
}

/// A run in the details of a task.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RunRowView {
    /// When it started.
    pub started: String,
    /// How it was started.
    pub how: &'static str,
    /// How it ended.
    pub status: RunStatus,
    /// How it ended, in words.
    pub result: &'static str,
    /// What it did.
    pub details: String,
    /// What it wrote.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<RunOutputView>,
}

/// The details of a task, shown while open.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailsView {
    /// What the task writes, keeps and does with missed runs.
    pub facts: Vec<String>,
    /// *No runs yet.* when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_runs: Option<&'static str>,
    /// Its runs, the last first.
    pub runs: Vec<RunRowView>,
}

/// The switch of a task.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct EnabledView {
    /// Whether it is on.
    pub on: bool,
    /// Its tooltip.
    pub tooltip: &'static str,
    /// `task.enable@list`.
    pub element: &'static str,
}

/// An entry of the menu of a task.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct MenuItemView {
    /// Its text.
    pub label: &'static str,
    /// `task.edit@item-menu` or `task.delete@item-menu`.
    pub element: &'static str,
    /// Its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<&'static str>,
}

/// One task of the list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ItemView {
    /// The task.
    pub id: TaskId,
    /// Its switch.
    pub enabled: EnabledView,
    /// Greyed while disabled.
    pub greyed: bool,
    /// Its name.
    pub name: String,
    /// `Backup, Archive (.agz)`, `Export, CSV`.
    pub kind: String,
    /// Its source.
    pub source: SourceView,
    /// When it runs.
    pub schedule: String,
    /// Its next run.
    pub next: String,
    /// Its last run.
    pub last: LastRunView,
    /// **Run now** or **Cancel**.
    pub button: RunButton,
    /// Its menu.
    pub menu: Vec<MenuItemView>,
    /// A double click edits the task: `task.edit@list`.
    pub open: &'static str,
    /// Its details, while open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<DetailsView>,
}

/// A button of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct NewTaskButton {
    /// Its text.
    pub label: &'static str,
    /// `task.edit@toolbar` or `task.edit@empty-state`.
    pub element: &'static str,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolbarView {
    /// `3 tasks, 2 enabled`.
    pub summary: String,
    /// **New task…**.
    pub new_task: NewTaskButton,
}

/// *Tasks run while Datardo is open.* with **Keep running in the tray**, which opens the setting.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TrayNoteView {
    /// The note.
    pub text: &'static str,
    /// The link.
    pub link: &'static str,
    /// `datardo.task.keepRunningInTray`.
    pub setting: &'static str,
}

/// The page without tasks.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmptyView {
    /// What tasks are for.
    pub text: &'static str,
    /// **New task…**.
    pub new_task: NewTaskButton,
}

/// The Scheduled tasks page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowView {
    /// The toolbar.
    pub toolbar: ToolbarView,
    /// The note about the tray.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray_note: Option<TrayNoteView>,
    /// The last message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<PageMessage>,
    /// The page without tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<EmptyView>,
    /// The tasks.
    pub items: Vec<ItemView>,
}

/// A size as the cards write it: `512 B`, `1.5 KB`, `12 MB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let shown = if value < 10.0 && unit > 0 { to_fixed(value, 1) } else { js_number_text(math_round(value)) };
    format!("{shown} {}", UNITS.get(unit).copied().unwrap_or("B"))
}

/// A duration: `12.4 s`, `3 min 20 s`, `1 h 5 min`.
#[must_use]
pub fn duration_text(milliseconds: f64) -> String {
    let seconds = milliseconds / 1000.0;
    if seconds < 60.0 {
        return format!("{} s", to_fixed(seconds, 1));
    }
    let minutes = (seconds / 60.0).floor();
    if minutes < 60.0 {
        format!("{} min {} s", js_number_text(minutes), js_number_text(math_round(seconds % 60.0)))
    } else {
        format!("{} h {} min", js_number_text((minutes / 60.0).floor()), js_number_text(minutes % 60.0))
    }
}

/// What a run did: `2 collections, 1,200 documents, 3.4 MB, 12.4 s` for a successful one, its error otherwise.
#[must_use]
pub fn run_summary(run: &TaskRun) -> String {
    if run.status != RunStatus::Done {
        return run.error.clone().unwrap_or_default();
    }
    let mut parts = Vec::new();
    if let Some(collections) = run.collections {
        parts.push(counted(collections, "collection"));
    }
    parts.push(counted(run.documents.unwrap_or(0.0), "document"));
    parts.push(size_text(run.size.unwrap_or(0.0)));
    parts.push(duration_text(run.end - run.start));
    parts.join(", ")
}

/// The source of a task: `Local › shop.orders`, `Local › shop (all collections)`, `Local › all databases`.
#[must_use]
pub fn source_view(task: &ScheduledTask, connections: &[ConnectionView]) -> SourceView {
    let what = match (&task.database, &task.collection) {
        (Some(database), Some(collection)) => format!("{database}.{collection}"),
        (Some(database), None) if task.kind == TaskKind::Backup => page_text::all_collections(database),
        (Some(database), None) => database.clone(),
        (None, _) => page_text::ALL_DATABASES.to_owned(),
    };
    let connection =
        connections.iter().find(|each| each.saved.id == task.connection && each.saved.engine == task.engine);
    match connection {
        None => {
            SourceView { text: format!("{} › {what}", page_text::REMOVED_CONNECTION), color: None, removed: true }
        }
        Some(connection) => SourceView {
            text: format!("{} › {what}", connection.saved.name),
            color: connection.saved.color.clone(),
            removed: false,
        },
    }
}

fn last_run(state: &TaskState, progress: Option<&str>, running: bool, now: f64, zone: &LocalZone) -> LastRunView {
    if running {
        return LastRunView {
            status: LastRunStatus::Running,
            text: page_text::RUNNING.to_owned(),
            when: None,
            details: Some(progress.unwrap_or(page_text::STARTING).to_owned()),
        };
    }
    let Some(last) = state.runs.first() else {
        return LastRunView {
            status: LastRunStatus::Never,
            text: page_text::NEVER.to_owned(),
            when: None,
            details: None,
        };
    };
    let details = run_summary(last);
    LastRunView {
        status: last.status.into(),
        text: page_text::status(last.status).to_owned(),
        when: Some(when_text(last.start, now, zone)),
        details: if details.is_empty() { None } else { Some(details) },
    }
}

/// The facts at the top of the details of a task.
#[must_use]
pub fn facts(task: &ScheduledTask) -> Vec<String> {
    let query: Vec<String> = task
        .filter
        .iter()
        .map(|filter| page_text::filter(filter))
        .chain(task.projection.iter().map(|projection| page_text::projection(projection)))
        .collect();
    // A count of `keep` is a whole number, which `f64` holds exactly up to 2⁵³.
    let keep = task.keep as f64;
    let keeps = if task.keep == 0 {
        page_text::KEEPS_ALL.to_owned()
    } else if writes_folder(task.kind, task.format) {
        page_text::keeps_folders(keep)
    } else {
        page_text::keeps_files(keep)
    };
    let mut facts = vec![page_text::writes(format_label(task.format), &task.folder, &task.pattern)];
    if task.kind == TaskKind::Export && !query.is_empty() {
        facts.push(page_text::query(&query.join(", ")));
    }
    facts.push(keeps);
    if task.run_missed {
        facts.push(page_text::MISSED_RUNS.to_owned());
    }
    facts
}

fn file_name(path: &str) -> &str {
    path.split(['\\', '/']).next_back().unwrap_or(path)
}

fn run_row(run: &TaskRun, state: &TaskState, now: f64, zone: &LocalZone) -> RunRowView {
    let deleted_count = run.deleted.filter(|count| *count != 0.0).map(page_text::old_outputs);
    let details = [Some(run_summary(run)), deleted_count, run.note.clone()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(". ");
    let output = run.output.as_ref().map(|output| {
        let deleted = !state.outputs.iter().any(|each| &each.path == output);
        RunOutputView {
            name: file_name(output).to_owned(),
            path: output.clone(),
            deleted,
            tooltip: deleted.then_some(page_text::DELETED_BY_RETENTION),
        }
    });
    RunRowView {
        started: when_text(run.start, now, zone),
        how: page_text::trigger(run.trigger),
        status: run.status,
        result: page_text::status(run.status),
        details,
        output,
    }
}

fn details(task: &ScheduledTask, state: &TaskState, now: f64, zone: &LocalZone) -> DetailsView {
    DetailsView {
        facts: facts(task),
        no_runs: state.runs.is_empty().then_some(page_text::NO_RUNS),
        runs: state.runs.iter().map(|each| run_row(each, state, now, zone)).collect(),
    }
}

fn run_button(running: bool) -> RunButton {
    if running {
        RunButton::Cancel { label: page_text::CANCEL, tooltip: page_text::CANCEL_TOOLTIP, element: "task.cancel@list" }
    } else {
        RunButton::Run { label: page_text::RUN_NOW, tooltip: page_text::RUN_NOW_TOOLTIP, element: "task.run@list" }
    }
}

fn item(task: &ScheduledTask, state: &ShowState<'_>) -> ItemView {
    let task_state = state_of(state.tasks, &task.id);
    let progress = state.tasks.running.get(task.id.as_str());
    let running = progress.is_some();
    let next = next_task_run(task, task_state, &state.zone);
    ItemView {
        id: task.id.clone(),
        enabled: EnabledView {
            on: task.enabled,
            tooltip: if task.enabled { page_text::ENABLED_TOOLTIP } else { page_text::DISABLED_TOOLTIP },
            element: "task.enable@list",
        },
        greyed: !task.enabled,
        name: task.name.clone(),
        kind: page_text::kind(
            if task.kind == TaskKind::Backup { "Backup" } else { "Export" },
            format_label(task.format),
        ),
        source: source_view(task, state.connections),
        schedule: describe_schedule(&task.schedule),
        next: match next {
            Some(next) if !running => when_text(next, state.now, &state.zone),
            _ => page_text::NO_NEXT_RUN.to_owned(),
        },
        last: last_run(
            task_state,
            progress.and_then(|progress| progress.progress.as_deref()),
            running,
            state.now,
            &state.zone,
        ),
        button: run_button(running),
        menu: vec![
            MenuItemView { label: page_text::EDIT, element: "task.edit@item-menu", tooltip: None },
            MenuItemView {
                label: page_text::DELETE,
                element: "task.delete@item-menu",
                tooltip: Some(page_text::DELETE_TOOLTIP),
            },
        ],
        open: "task.edit@list",
        details: state.tasks.open.contains(&task.id).then(|| details(task, task_state, state.now, &state.zone)),
    }
}

/// `1 task running`, `2 tasks running`, for the status line; empty when none runs.
#[must_use]
pub fn running_text(tasks: &TasksState) -> String {
    let count = tasks.running.len();
    // A count of tasks is far below 2⁵³, which `f64` holds exactly.
    if count == 0 { String::new() } else { page_text::tasks_running(count as f64) }
}

/// Feature: task.show — the page: the toolbar, the note about the tray, the last message, then the tasks in the order
/// they were created, or the empty state. A task of a connection that is not MongoDB is not listed.
#[must_use]
pub fn view(state: &ShowState<'_>) -> ShowView {
    let tasks: Vec<ScheduledTask> = state
        .tasks
        .tasks
        .iter()
        .filter(|task| task.engine == datardo_shared::engine_request::EngineName::Mongodb)
        .cloned()
        .collect();
    let enabled = tasks.iter().filter(|task| task.enabled).count();
    let shows_note = enabled > 0 && !keeps_running(state.settings, &tasks);
    // Counts of tasks are far below 2⁵³, which `f64` holds exactly.
    let summary = page_text::summary(tasks.len() as f64, enabled as f64);
    ShowView {
        toolbar: ToolbarView {
            summary,
            new_task: NewTaskButton { label: page_text::NEW_TASK, element: "task.edit@toolbar" },
        },
        tray_note: shows_note.then_some(TrayNoteView {
            text: page_text::TRAY_NOTE,
            link: page_text::TRAY_LINK,
            setting: "datardo.task.keepRunningInTray",
        }),
        message: state.tasks.message.clone(),
        empty: tasks.is_empty().then_some(EmptyView {
            text: page_text::EMPTY,
            new_task: NewTaskButton { label: page_text::NEW_TASK, element: "task.edit@empty-state" },
        }),
        items: tasks.iter().map(|task| item(task, state)).collect(),
    }
}

/// Feature: task.show — opening the page: no step; what follows shows the one **Scheduled tasks** tab of the app. With
/// `args.reveal`, the output of a run (a link of the page, **Reveal** of a notification) is shown in the system's file
/// manager instead (`transfer.reveal-path`).
///
/// # Errors
///
/// None: it always decides.
pub fn open_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let reveal = args.get("reveal").and_then(Json::as_str).filter(|reveal| !reveal.is_empty());
    Ok(run(Plan {
        title: page_text::TITLE.to_owned(),
        steps: reveal.map(|reveal| Step::App(path_step(PathAction::Reveal, reveal))).into_iter().collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: page_text::OPENS_NOTHING.to_owned() },
        publishes: false,
        after: if reveal.is_some() { Vec::new() } else { vec![After::Open { page: "tasks".to_owned(), at: None }] },
    }))
}

/// Feature: task.show, as the runner starts it.
pub const OPEN: OperationFeature = OperationFeature { id: "task.show", plan: open_plan };

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::task::testing::{
        ROME, app_state_with, at, cache_connection, context_of, local_connection, task, tasks_with,
    };
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;
    use datardo_shared::state::settings::initial_settings_state;
    use datardo_shared::state::tasks::{
        RunProgress, RunTrigger, Schedule, TaskFormat, TaskOutput, TasksEvent, reduce_tasks, task_id,
    };
    use serde_json::{Value, json};

    fn connections() -> Vec<ConnectionView> {
        vec![local_connection(), cache_connection()]
    }

    fn wednesday() -> f64 {
        at(&[2026, 11, 11, 1])
    }

    /// The page of the tasks, on Wednesday 11 November 2026 at 01:00 in Rome, the tray setting off.
    pub(crate) fn page_at(tasks: &TasksState, settings: &SettingsState, now: f64) -> ShowView {
        let connections = connections();
        view(&ShowState { tasks, connections: &connections, settings, now, zone: ROME })
    }

    /// The page with no saved connection, as the tests of the other cards draw it.
    pub(crate) fn page_without_connections(tasks: &TasksState, now: f64) -> ShowView {
        view(&ShowState { tasks, connections: &[], settings: &initial_settings_state(), now, zone: ROME })
    }

    fn page(tasks: &TasksState) -> ShowView {
        page_at(tasks, &initial_settings_state(), wednesday())
    }

    fn only(scheduled: ScheduledTask, state: Option<TaskState>, change: impl FnOnce(&mut TasksState)) -> ItemView {
        let id = scheduled.id.as_str().to_owned();
        let mut tasks =
            tasks_with(vec![scheduled], state.map(|state| (id.as_str(), state)).into_iter().collect(), vec![]);
        change(&mut tasks);
        page(&tasks).items.into_iter().next().unwrap()
    }

    fn plain() -> ScheduledTask {
        task(|_| {})
    }

    fn handled() -> TaskState {
        TaskState { last_slot: Some(at(&[2026, 11, 10, 2])), ..TaskState::default() }
    }

    fn done_run(start: f64, end: f64, trigger: RunTrigger) -> TaskRun {
        TaskRun {
            start,
            end,
            trigger,
            status: RunStatus::Done,
            output: None,
            size: None,
            documents: None,
            collections: None,
            error: None,
            note: None,
            deleted: None,
        }
    }

    fn open_details(tasks: &mut TasksState) {
        tasks.open = vec![task_id("t-1")];
    }

    mod task_show {
        use super::*;

        #[test]
        fn says_what_tasks_are_for_when_there_is_none() {
            let shown = page(&tasks_with(vec![], vec![], vec![]));
            assert_eq!(
                to_json(&shown.empty),
                json!({
                    "text": "No scheduled tasks yet. New task… (or Schedule… on a connection, a database or a \
                             collection) backs up or exports periodically.",
                    "newTask": { "label": "New task…", "element": "task.edit@empty-state" },
                })
            );
            assert!(shown.items.is_empty());
        }

        #[test]
        fn counts_the_tasks_and_the_enabled_ones_in_the_toolbar_beside_new_task() {
            let tasks = vec![
                plain(),
                task(|task| task.id = task_id("t-2")),
                task(|task| {
                    task.id = task_id("t-3");
                    task.enabled = false;
                }),
            ];
            assert_eq!(
                to_json(&page(&tasks_with(tasks, vec![], vec![])).toolbar),
                json!({ "summary": "3 tasks, 2 enabled", "newTask": { "label": "New task…", "element": "task.edit@toolbar" } })
            );
        }

        #[test]
        fn says_the_next_run_today_tomorrow_or_with_its_date_and_for_a_disabled_task() {
            assert_eq!(only(plain(), Some(handled()), |_| {}).next, "today 02:00");
            let today = TaskState { last_slot: Some(at(&[2026, 11, 11, 2])), ..handled() };
            let tasks = tasks_with(vec![plain()], vec![("t-1", today)], vec![]);
            let later = page_at(&tasks, &initial_settings_state(), at(&[2026, 11, 11, 3]));
            assert_eq!(later.items[0].next, "tomorrow 02:00");
            let friday = task(|task| task.schedule = Schedule::Weekly { days: vec![5], time: "02:00".to_owned() });
            let last_friday = TaskState { last_slot: Some(at(&[2026, 11, 6, 2])), ..handled() };
            assert_eq!(only(friday, Some(last_friday), |_| {}).next, "Fri 13 Nov 02:00");
            assert_eq!(only(task(|task| task.enabled = false), Some(handled()), |_| {}).next, "—");
        }

        #[test]
        fn shows_the_last_run_with_its_result_and_when_running_while_it_runs_and_never_without_runs() {
            let start = at(&[2026, 11, 10, 2]);
            let done = TaskState {
                runs: vec![TaskRun {
                    collections: Some(2.0),
                    documents: Some(1200.0),
                    size: Some(3_565_158.0),
                    ..done_run(start, start + 12_400.0, RunTrigger::Schedule)
                }],
                ..TaskState::default()
            };
            assert_eq!(
                to_json(&only(plain(), Some(done), |_| {}).last),
                json!({
                    "status": "done",
                    "text": "done",
                    "when": "yesterday 02:00",
                    "details": "2 collections, 1,200 documents, 3.4 MB, 12.4 s",
                })
            );
            let failed = TaskState {
                runs: vec![TaskRun {
                    status: RunStatus::Failed,
                    error: Some("disk full".to_owned()),
                    ..done_run(start, start, RunTrigger::Schedule)
                }],
                ..TaskState::default()
            };
            assert_match(
                &only(plain(), Some(failed), |_| {}).last,
                &json!({ "status": "failed", "text": "failed", "details": "disk full" }),
            );
            let running = |tasks: &mut TasksState| {
                let progress = RunProgress {
                    start: wednesday(),
                    trigger: RunTrigger::Manual,
                    progress: Some("shop.orders: 12,000 documents".to_owned()),
                };
                tasks.running.insert("t-1", progress);
            };
            assert_eq!(
                to_json(&only(plain(), None, running).last),
                json!({ "status": "running", "text": "running", "details": "shop.orders: 12,000 documents" })
            );
            assert_match(
                &only(plain(), None, running).button,
                &json!({ "kind": "cancel", "element": "task.cancel@list" }),
            );
            assert_eq!(to_json(&only(plain(), None, |_| {}).last), json!({ "status": "never", "text": "never" }));
        }

        #[test]
        fn shows_in_the_details_what_the_task_writes_keeps_and_does_with_missed_runs_then_its_runs() {
            let exported = task(|task| {
                task.kind = TaskKind::Export;
                task.collection = Some("orders".to_owned());
                task.format = TaskFormat::Csv;
                task.filter = Some("{ status: \"open\" }".to_owned());
                task.projection = Some("{ total: 1 }".to_owned());
                task.run_missed = true;
                task.keep = 3;
            });
            let start = at(&[2026, 11, 10, 2]);
            let output = "D:\\backups\\orders_2026-11-10_02-00-00.csv";
            let state = TaskState {
                runs: vec![TaskRun {
                    documents: Some(3.0),
                    size: Some(10.0),
                    deleted: Some(2.0),
                    output: Some(output.to_owned()),
                    ..done_run(start, start + 2000.0, RunTrigger::Manual)
                }],
                outputs: vec![TaskOutput { path: output.to_owned(), at: start, size: 10.0, folder: false }],
                ..TaskState::default()
            };
            let details = only(exported, Some(state), open_details).details.unwrap();
            assert_eq!(
                details.facts,
                [
                    "Writes: CSV in D:\\backups, named {name}_{date}_{time}",
                    "Query: filter { status: \"open\" }, projection { total: 1 }",
                    "Keeps: the last 3 files it wrote",
                    "Missed runs: run when Datardo starts",
                ]
            );
            assert_eq!(
                to_json(&details.runs),
                json!([{
                    "started": "yesterday 02:00",
                    "how": "Run now",
                    "status": "done",
                    "result": "done",
                    "details": "3 documents, 10 B, 2.0 s. 2 old outputs deleted",
                    "output": { "name": "orders_2026-11-10_02-00-00.csv", "path": output, "deleted": false },
                }])
            );
            assert_eq!(
                to_json(&only(task(|task| task.keep = 0), None, open_details).details),
                json!({
                    "facts": [
                        "Writes: Archive (.agz) in D:\\backups, named {name}_{date}_{time}",
                        "Keeps: everything it writes",
                    ],
                    "noRuns": "No runs yet.",
                    "runs": [],
                })
            );
            let gzip = task(|task| {
                task.format = TaskFormat::Gzip;
                task.keep = 2;
            });
            assert_eq!(only(gzip, None, open_details).details.unwrap().facts[1], "Keeps: the last 2 folders it wrote");
        }

        #[test]
        fn greys_an_output_that_retention_deleted_with_the_tooltip_deleted_by_retention() {
            let state = TaskState {
                runs: vec![TaskRun {
                    output: Some("D:\\backups\\gone.agz".to_owned()),
                    ..done_run(1.0, 2.0, RunTrigger::Schedule)
                }],
                ..TaskState::default()
            };
            let details = only(plain(), Some(state), open_details).details.unwrap();
            assert_eq!(
                to_json(&details.runs[0].output),
                json!({
                    "name": "gone.agz",
                    "path": "D:\\backups\\gone.agz",
                    "deleted": true,
                    "tooltip": "Deleted by retention",
                })
            );
        }

        #[test]
        fn keeps_the_details_open_in_the_state_of_the_session_and_closes_them_on_a_second_toggle() {
            let toggled = TasksEvent::DetailsToggled { task: task_id("t-1") };
            let opened = reduce_tasks(tasks_with(vec![plain()], vec![], vec![]), &toggled);
            assert!(page(&opened).items[0].details.is_some());
            let closed = reduce_tasks(opened, &toggled);
            assert!(page(&closed).items[0].details.is_none());
        }

        #[test]
        fn notes_that_tasks_run_while_datardo_is_open_unless_the_tray_keeps_it_running_or_no_task_is_enabled() {
            assert_eq!(
                to_json(&page(&tasks_with(vec![plain()], vec![], vec![])).tray_note),
                json!({
                    "text": "Tasks run while Datardo is open.",
                    "link": "Keep running in the tray",
                    "setting": "datardo.task.keepRunningInTray",
                })
            );
            let mut tray_on = initial_settings_state();
            tray_on.stored.insert("datardo.task.keepRunningInTray", json!(true));
            let tasks = tasks_with(vec![plain()], vec![], vec![]);
            assert_eq!(page_at(&tasks, &tray_on, wednesday()).tray_note, None);
            let disabled = tasks_with(vec![task(|task| task.enabled = false)], vec![], vec![]);
            assert_eq!(page(&disabled).tray_note, None);
        }

        #[test]
        fn lists_no_task_of_a_redis_connection() {
            let redis = task(|task| {
                task.id = task_id("t-9");
                task.engine = EngineName::Redis;
                task.connection = cache_connection().saved.id;
            });
            assert!(page(&tasks_with(vec![redis], vec![], vec![])).items.is_empty());
        }

        #[test]
        fn shows_the_item_with_its_kind_its_source_in_its_connection_color_its_schedule_and_its_menu() {
            assert_match(
                &only(plain(), None, |_| {}),
                &json!({
                    "name": "Back up shop",
                    "kind": "Backup, Archive (.agz)",
                    "source": { "text": "Local › shop (all collections)", "color": "blue", "removed": false },
                    "schedule": "Daily at 02:00",
                    "button": {
                        "kind": "run", "label": "Run now", "tooltip": "Run it once now (the schedule stays as it is)",
                    },
                    "menu": [
                        { "label": "Edit", "element": "task.edit@item-menu" },
                        {
                            "label": "Delete", "element": "task.delete@item-menu",
                            "tooltip": "Delete the task (the files it wrote stay)",
                        },
                    ],
                }),
            );
            let everything = task(|task| task.database = None);
            assert_eq!(only(everything, None, |_| {}).source.text, "Local › all databases");
            let orders = task(|task| task.collection = Some("orders".to_owned()));
            assert_eq!(only(orders, None, |_| {}).source.text, "Local › shop.orders");
        }

        #[test]
        fn says_that_the_connection_of_a_task_was_removed_in_the_error_color() {
            let orphan = task(|task| {
                task.connection = "c-gone".into();
                task.collection = Some("orders".to_owned());
            });
            assert_eq!(
                to_json(&only(orphan, None, |_| {}).source),
                json!({ "text": "The connection was removed › shop.orders", "removed": true })
            );
        }

        #[test]
        fn counts_the_tasks_running_for_the_status_line() {
            let progress = || RunProgress { start: 1.0, trigger: RunTrigger::Manual, progress: None };
            let mut one = tasks_with(vec![plain()], vec![], vec![("t-1", progress())]);
            assert_eq!(running_text(&one), "1 task running");
            one.running.insert("t-2", progress());
            assert_eq!(running_text(&one), "2 tasks running");
            assert_eq!(running_text(&tasks_with(vec![plain()], vec![], vec![])), "");
        }

        #[test]
        fn writes_sizes_and_durations_as_the_cards_do() {
            assert_eq!(
                [size_text(512.0), size_text(1536.0), size_text(12.0 * 1024.0 * 1024.0)],
                ["512 B", "1.5 KB", "12 MB"]
            );
            assert_eq!(
                [duration_text(12_400.0), duration_text(200_000.0), duration_text(3_900_000.0)],
                ["12.4 s", "3 min 20 s", "1 h 5 min"]
            );
        }

        #[test]
        fn shows_the_last_message_of_the_page() {
            let message: PageMessage = serde_json::from_value(
                json!({ "text": "Saved \"Back up shop\" (Daily at 02:00). It is disabled.", "failed": false }),
            )
            .unwrap();
            let tasks = TasksState { message: Some(message.clone()), ..tasks_with(vec![plain()], vec![], vec![]) };
            assert_eq!(page(&tasks).message, Some(message));
        }

        #[test]
        fn opens_the_one_scheduled_tasks_tab_and_reveals_the_output_of_a_run_in_the_file_manager() {
            let context =
                context_of("task.show", app_state_with(tasks_with(vec![], vec![], vec![])), at(&[2026, 11, 1]));
            let opened = to_json(&open_plan(&context, &first_answers(Value::Null)).unwrap());
            assert_match(
                &opened,
                &json!({ "kind": "run", "plan": { "steps": [], "after": [{ "kind": "open", "page": "tasks" }] } }),
            );
            let revealed =
                to_json(&open_plan(&context, &first_answers(json!({ "reveal": "D:\\backups\\shop.agz" }))).unwrap());
            assert_match(
                &revealed,
                &json!({
                    "kind": "run",
                    "plan": {
                        "steps": [{
                            "kind": "app", "action": "transfer.reveal-path", "args": { "path": "D:\\backups\\shop.agz" },
                        }],
                    },
                }),
            );
        }
    }
}
