//! The part of the app's state the runner keeps: the questions and confirmations open in the window, the
//! notifications, the work in progress and the lines of the Log. The cards of the runner area (M3) say what each
//! holds and shows. Ported from `src/shared/state/runner.ts`.

use super::record::Record;
use crate::feature::{Danger, Level, NotificationAction};
use crate::ids::{ConnectionId, FeatureId, QuestionId, WorkId};
use crate::js::serialize_opt_js_number;
use crate::json::{Json, serialize_js_number};
use crate::question::Question;
use serde::{Deserialize, Serialize};

/// One step as the confirmation shows it: its text, and what happens when it fails, when the step says (D31).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmStep {
    /// As `runner.step-text` writes it.
    pub text: String,
    /// The title of the group of steps it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The steps run in its place when it fails, shown under it as *if this fails:*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<Vec<String>>,
    /// The plan goes on when it fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub go_on: Option<bool>,
}

/// A confirmation of a plan, as `runner.confirm` shows it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    /// Its title.
    pub title: String,
    /// How dangerous the plan is; never none.
    pub danger: Danger,
    /// How much the plan touches: `3 documents`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<String>,
    /// The steps.
    pub steps: Vec<ConfirmStep>,
    /// The line `undo.note` gives.
    pub undo_line: String,
}

/// What the runner has open in the window and waits for an answer to. The first is shown, the others wait.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OpenDialog {
    /// A question.
    Question {
        /// Its identifier.
        id: QuestionId,
        /// The feature that asks.
        feature: FeatureId,
        /// The question.
        question: Question,
    },
    /// A confirmation.
    Confirmation {
        /// Its identifier.
        id: QuestionId,
        /// The feature that asks.
        feature: FeatureId,
        /// The confirmation.
        confirmation: Confirmation,
    },
}

impl OpenDialog {
    /// Its identifier.
    #[must_use]
    pub fn id(&self) -> &QuestionId {
        match self {
            Self::Question { id, .. } | Self::Confirmation { id, .. } => id,
        }
    }
}

/// The kinds of notifications (`runner.notify`).
pub type NotificationLevel = Level;

/// A notification at the bottom right of the window (`runner.notify`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    /// Its identifier.
    pub id: String,
    /// Its kind.
    pub level: NotificationLevel,
    /// Its text.
    pub text: String,
    /// The feature it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<FeatureId>,
    /// The code of a refusal, or the original text of an error, shown under **Details**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Up to two buttons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<NotificationAction>>,
    /// The element the notification carries, when a feature draws it (`undo.notification@notification`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// How many times the same message arrived within 30 seconds (*×3*).
    pub count: u64,
    /// When, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The line of the Log that holds it, for **Show in log**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_line: Option<u64>,
}

/// One item of work in progress (`runner.progress`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    /// Its identifier.
    pub id: WorkId,
    /// The feature.
    pub feature: FeatureId,
    /// Its title.
    pub title: String,
    /// When it started, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub started: f64,
    /// The connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// How much is done.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub done: Option<f64>,
    /// Of how much.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    /// What `done` and `total` count: `documents`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// How far it is in words, said in place of `done` and `total` by a step that says it: `1.2 MB of 4.5 MB`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Why it cannot be cancelled, said in place of **Cancel**: *Already sent to the server.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannot_cancel: Option<String>,
    /// It was cancelled and stops at the end of what is in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// It failed: it stays, with its error, until dismissed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What a `work-changed` event sets (`Partial<Work>`).
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct WorkChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<WorkId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<FeatureId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub started: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub done: Option<f64>,
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannot_cancel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The kinds of lines of the Log.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum LogKind {
    Step,
    Outcome,
    Refusal,
    Error,
    Notification,
    Info,
}

/// One line of the Log (`runner.log`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LogLine {
    /// Its number in this run, from 1: what **Show in log** finds.
    pub id: u64,
    /// When, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The identifier of the feature, or **MCP**, **Tasks**, **Playground**, **Console**.
    pub source: String,
    /// The connection's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Its kind.
    pub kind: LogKind,
    /// Its text.
    pub text: String,
}

/// A line of the Log before the reducer numbers it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct NewLogLine {
    /// When, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// The identifier of the feature, or **MCP**, **Tasks**, **Playground**, **Console**.
    pub source: String,
    /// The connection's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Its kind.
    pub kind: LogKind,
    /// Its text.
    pub text: String,
}

/// A page of the app asked for, and the part of it to show (`runner.log` at a line, `settings.page` at a group).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpenedPage {
    /// The page.
    pub page: String,
    /// The part of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Counts the requests, so that asking twice for the same place scrolls to it again.
    pub times: u64,
}

/// Counts the plans that asked the open pages to read again, with the connection they wrote to.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Refreshed {
    /// How many times.
    pub times: u64,
    /// The connection written to last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
}

/// What the runner keeps.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RunnerState {
    /// The dialogs open.
    pub dialogs: Vec<OpenDialog>,
    /// The notifications.
    pub notifications: Vec<Notification>,
    /// The work in progress.
    pub work: Vec<Work>,
    /// The lines of the Log.
    pub log: Vec<LogLine>,
    /// How many lines were written in this run, cleared or not: the number of the next one, less one.
    pub logged: u64,
    /// What features asked to keep until Datardo quits, by key (`window.check-update` keeps the newer version).
    pub remembered: Record<Json>,
    /// The last page asked for with a part of it to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<OpenedPage>,
    /// Counts the plans that asked the open pages to read again.
    pub refreshed: Refreshed,
}

/// The events of this part of the state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum RunnerEvent {
    /// A dialog was opened.
    DialogOpened {
        /// The dialog.
        dialog: OpenDialog,
    },
    /// A dialog was closed.
    DialogClosed {
        /// Its identifier.
        id: QuestionId,
    },
    /// A notification was shown.
    Notified {
        /// The notification.
        notification: Notification,
    },
    /// A notification was closed.
    NotificationClosed {
        /// Its identifier.
        id: String,
    },
    /// Work started.
    WorkStarted {
        /// The work.
        work: Work,
    },
    /// Work went on.
    WorkProgressed {
        /// Its identifier.
        id: WorkId,
        /// How much is done.
        #[serde(serialize_with = "serialize_js_number")]
        done: f64,
        /// Of how much.
        #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
        total: Option<f64>,
    },
    /// Work changed.
    WorkChanged {
        /// Its identifier.
        id: WorkId,
        /// What changed.
        work: WorkChange,
    },
    /// Work ended.
    WorkEnded {
        /// Its identifier.
        id: WorkId,
    },
    /// Lines were written in the Log.
    Logged {
        /// The lines.
        lines: Vec<NewLogLine>,
    },
    /// The Log was cleared.
    LogCleared,
    /// A feature asked to keep something until Datardo quits.
    Remembered {
        /// Its key.
        key: String,
        /// Its value.
        value: Json,
    },
    /// A page of the app was asked for.
    PageOpened {
        /// The page.
        page: String,
        /// The part of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
    /// A plan asked the open pages to read again.
    RefreshAsked {
        /// The connection it wrote to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection: Option<ConnectionId>,
    },
}

/// The Log keeps the last 5,000 lines (`runner.log`, Datardo's choice).
pub const LOG_LIMIT: usize = 5000;

/// The notifications kept in the state; the window shows the last 3 of those not closed.
pub const NOTIFICATION_LIMIT: usize = 50;

/// Nothing open, nothing running, an empty Log.
#[must_use]
pub fn initial_runner_state() -> RunnerState {
    RunnerState {
        dialogs: Vec::new(),
        notifications: Vec::new(),
        work: Vec::new(),
        log: Vec::new(),
        logged: 0,
        remembered: Record::new(),
        opened: None,
        refreshed: Refreshed { times: 0, connection: None },
    }
}

impl Default for RunnerState {
    fn default() -> Self {
        initial_runner_state()
    }
}

fn with_notification(list: Vec<Notification>, notification: &Notification) -> Vec<Notification> {
    let mut list: Vec<Notification> = list.into_iter().filter(|item| item.id != notification.id).collect();
    list.push(notification.clone());
    let over = list.len().saturating_sub(NOTIFICATION_LIMIT);
    list.drain(..over);
    list
}

fn logged(state: RunnerState, lines: &[NewLogLine]) -> RunnerState {
    let mut log = state.log;
    log.extend(lines.iter().zip(state.logged + 1..).map(|(line, id)| LogLine {
        id,
        time: line.time,
        source: line.source.clone(),
        connection: line.connection.clone(),
        kind: line.kind,
        text: line.text.clone(),
    }));
    let over = log.len().saturating_sub(LOG_LIMIT);
    log.drain(..over);
    RunnerState { log, logged: state.logged + lines.len() as u64, ..state }
}

fn changed(work: Work, change: &WorkChange) -> Work {
    let change = change.clone();
    Work {
        id: change.id.unwrap_or(work.id),
        feature: change.feature.unwrap_or(work.feature),
        title: change.title.unwrap_or(work.title),
        started: change.started.unwrap_or(work.started),
        connection: change.connection.or(work.connection),
        done: change.done.or(work.done),
        total: change.total.or(work.total),
        unit: change.unit.or(work.unit),
        detail: change.detail.or(work.detail),
        cannot_cancel: change.cannot_cancel.or(work.cannot_cancel),
        cancelled: change.cancelled.or(work.cancelled),
        error: change.error.or(work.error),
    }
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_runner(state: RunnerState, event: &RunnerEvent) -> RunnerState {
    match event {
        RunnerEvent::DialogOpened { dialog } => {
            let mut dialogs = state.dialogs;
            dialogs.push(dialog.clone());
            RunnerState { dialogs, ..state }
        }
        RunnerEvent::DialogClosed { id } => {
            RunnerState { dialogs: state.dialogs.into_iter().filter(|dialog| dialog.id() != id).collect(), ..state }
        }
        RunnerEvent::Notified { notification } => {
            RunnerState { notifications: with_notification(state.notifications, notification), ..state }
        }
        RunnerEvent::NotificationClosed { id } => RunnerState {
            notifications: state.notifications.into_iter().filter(|item| &item.id != id).collect(),
            ..state
        },
        RunnerEvent::WorkStarted { work } => {
            let mut list: Vec<Work> = state.work.into_iter().filter(|each| each.id != work.id).collect();
            list.push(work.clone());
            RunnerState { work: list, ..state }
        }
        RunnerEvent::WorkProgressed { id, done, total } => RunnerState {
            work: state
                .work
                .into_iter()
                .map(|work| {
                    if &work.id == id { Work { done: Some(*done), total: total.or(work.total), ..work } } else { work }
                })
                .collect(),
            ..state
        },
        RunnerEvent::WorkChanged { id, work: change } => RunnerState {
            work: state
                .work
                .into_iter()
                .map(|work| if &work.id == id { changed(work, change) } else { work })
                .collect(),
            ..state
        },
        RunnerEvent::WorkEnded { id } => {
            RunnerState { work: state.work.into_iter().filter(|work| &work.id != id).collect(), ..state }
        }
        RunnerEvent::Logged { lines } => logged(state, lines),
        RunnerEvent::LogCleared => RunnerState { log: Vec::new(), ..state },
        RunnerEvent::Remembered { key, value } => {
            RunnerState { remembered: state.remembered.with(key.clone(), value.clone()), ..state }
        }
        RunnerEvent::PageOpened { page, at } => {
            let times = state.opened.as_ref().map_or(0, |opened| opened.times) + 1;
            RunnerState { opened: Some(OpenedPage { page: page.clone(), at: at.clone(), times }), ..state }
        }
        RunnerEvent::RefreshAsked { connection } => RunnerState {
            refreshed: Refreshed { times: state.refreshed.times + 1, connection: connection.clone() },
            ..state
        },
    }
}
