//! Ported from `src/features/task/edit.ts`
//! Feature: task.edit — the form of a task: what it saves, where, under which name, when, and how many outputs it
//! keeps; and the plan that saves it.
//!
//! The form is drawn in the Scheduled tasks page (`task.show`); its fields, their defaults, what is wrong with them,
//! the example name and the next runs are worked out here, and the window sends the form to [`plan`] to save it.

use super::due::next_task_run;
use super::editing::form_request::open_form;
use super::file_names::{DEFAULT_PATTERN, OutputSource, output_name, pattern_error, writes_folder};
use super::next_runs::{HOUR_CHOICES, describe_schedule, next_runs, parse_time, when_text};
use super::text::{form_text, format_label, plan_text, problem_text};
use super::types::{app_step, arguments_of, state_of, task_by_id, tasks_of};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{is_integer, is_js_space, js_number_text, js_trim, math_max, string_to_number};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tasks::{
    Schedule, ScheduledTask, TaskFormat, TaskId, TaskKind, TaskState, Weekday, task_id,
};
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The formats of a backup, in the order the form lists them.
pub const BACKUP_FORMATS: [TaskFormat; 3] = [TaskFormat::Archive, TaskFormat::Gzip, TaskFormat::Plain];

/// The formats of an export, in the order the form lists them.
pub const EXPORT_FORMATS: [TaskFormat; 3] = [TaskFormat::Json, TaskFormat::Jsonl, TaskFormat::Csv];

/// The kind of a schedule (`Schedule['kind']`): **Every few hours**, **Daily** or **Weekly**.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ScheduleKind {
    Hours,
    Daily,
    Weekly,
}

/// The form of a task, as the window holds and sends it: every field as typed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskForm {
    /// **Name**.
    pub name: String,
    /// **Kind**.
    pub kind: TaskKind,
    /// **Connection**: the id of a saved connection, empty while none is chosen.
    pub connection: String,
    /// **Database**.
    pub database: String,
    /// **Collection**.
    pub collection: String,
    /// **Format**.
    pub format: TaskFormat,
    /// **Filter**.
    pub filter: String,
    /// **Projection**.
    pub projection: String,
    /// **Folder**.
    pub folder: String,
    /// **File name**.
    pub pattern: String,
    /// **Every few hours**, **Daily** or **Weekly**, with the fields of each kept while another is chosen.
    pub when: ScheduleKind,
    /// **Every … hours**.
    pub every: u32,
    /// **At (HH:MM)**.
    pub time: String,
    /// The days of a weekly schedule.
    pub days: Vec<Weekday>,
    /// **Keep**.
    pub keep: String,
    /// Whether a missed run runs when Datardo starts.
    pub run_missed: bool,
    /// Whether successful runs notify too.
    pub notify_success: bool,
    /// **Enabled**.
    pub enabled: bool,
}

/// The fields of the form that can be wrong.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum FormField {
    Name,
    Connection,
    Database,
    Collection,
    Format,
    Filter,
    Projection,
    Folder,
    Pattern,
    Time,
    Days,
    Every,
    Keep,
}

/// The fields that can be wrong, in the order of the form.
const FORM_FIELDS: [FormField; 13] = [
    FormField::Name,
    FormField::Connection,
    FormField::Database,
    FormField::Collection,
    FormField::Format,
    FormField::Filter,
    FormField::Projection,
    FormField::Folder,
    FormField::Pattern,
    FormField::Time,
    FormField::Days,
    FormField::Every,
    FormField::Keep,
];

/// What is wrong with the form, field by field, in the order of the form; empty when it can be saved.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct FormProblems {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<String>,
}

impl FormProblems {
    /// The problem of a field, when it has one.
    #[must_use]
    pub fn get(&self, field: FormField) -> Option<&str> {
        let problem = match field {
            FormField::Name => &self.name,
            FormField::Connection => &self.connection,
            FormField::Database => &self.database,
            FormField::Collection => &self.collection,
            FormField::Format => &self.format,
            FormField::Filter => &self.filter,
            FormField::Projection => &self.projection,
            FormField::Folder => &self.folder,
            FormField::Pattern => &self.pattern,
            FormField::Time => &self.time,
            FormField::Days => &self.days,
            FormField::Every => &self.every,
            FormField::Keep => &self.keep,
        };
        problem.as_deref()
    }

    fn slot(&mut self, field: FormField) -> &mut Option<String> {
        match field {
            FormField::Name => &mut self.name,
            FormField::Connection => &mut self.connection,
            FormField::Database => &mut self.database,
            FormField::Collection => &mut self.collection,
            FormField::Format => &mut self.format,
            FormField::Filter => &mut self.filter,
            FormField::Projection => &mut self.projection,
            FormField::Folder => &mut self.folder,
            FormField::Pattern => &mut self.pattern,
            FormField::Time => &mut self.time,
            FormField::Days => &mut self.days,
            FormField::Every => &mut self.every,
            FormField::Keep => &mut self.keep,
        }
    }

    fn set(&mut self, field: FormField, problem: impl Into<String>) {
        *self.slot(field) = Some(problem.into());
    }

    /// The problems, in the order of the form.
    #[must_use]
    pub fn entries(&self) -> Vec<(FormField, &str)> {
        FORM_FIELDS.into_iter().filter_map(|field| self.get(field).map(|problem| (field, problem))).collect()
    }

    /// The first problem, in the order of the form.
    #[must_use]
    pub fn first(&self) -> Option<&str> {
        FORM_FIELDS.into_iter().find_map(|field| self.get(field))
    }

    /// Whether nothing is wrong.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.first().is_none()
    }
}

/// What a filter or a projection reads as: an object, another value, or text that does not parse.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ObjectReading {
    /// An object.
    Object,
    /// Another value.
    Other,
    /// Text that does not parse.
    Error {
        /// Why.
        error: String,
    },
}

/// Reads a filter or a projection. Until `query.parse` is given, a text between `{` and `}` is taken as an object, and
/// anything else as another value.
#[must_use]
pub fn read_by_braces(text: &str) -> ObjectReading {
    let trimmed = js_trim(text);
    if trimmed.starts_with('{') && trimmed.ends_with('}') { ObjectReading::Object } else { ObjectReading::Other }
}

/// The source of a new task: what **Schedule…** was started on, or nothing for **New task…**.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSource {
    /// The connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// The database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
}

/// The name of a saved connection, when there is one with this id.
fn connection_name<'a>(connections: &'a [ConnectionView], id: &str) -> Option<&'a str> {
    connections.iter().find(|each| each.saved.id.as_str() == id).map(|each| each.saved.name.as_str())
}

/// What the source of the form is called in the default names: `shop.orders`, `shop`, `Local`, or empty.
#[must_use]
pub fn source_what(connection: &str, database: &str, collection: &str, connections: &[ConnectionView]) -> String {
    if !database.is_empty() && !collection.is_empty() {
        return format!("{database}.{collection}");
    }
    if !database.is_empty() {
        return database.to_owned();
    }
    connection_name(connections, connection).unwrap_or_default().to_owned()
}

/// What the source of a form is called in the default names.
fn form_what(form: &TaskForm, connections: &[ConnectionView]) -> String {
    source_what(&form.connection, &form.database, &form.collection, connections)
}

/// The default name of a task: `Back up shop`, `Export shop.orders`; `Backup` or `Export` without a source.
#[must_use]
pub fn default_task_name(kind: TaskKind, what: &str) -> String {
    match (kind, what.is_empty()) {
        (TaskKind::Backup, true) => form_text::NO_SOURCE.to_owned(),
        (TaskKind::Export, true) => form_text::EXPORT_KIND.to_owned(),
        (TaskKind::Backup, false) => form_text::back_up(what),
        (TaskKind::Export, false) => form_text::export(what),
    }
}

/// The form of a new task: **Daily** at `02:00`, keep 7, enabled, with the source and the folder given.
#[must_use]
pub fn new_task_form(source: &TaskSource, connections: &[ConnectionView], folder: &str) -> TaskForm {
    let connection = source.connection.as_ref().map(|id| id.as_str().to_owned()).unwrap_or_default();
    let database = source.database.clone().unwrap_or_default();
    let collection =
        if source.database.is_none() { String::new() } else { source.collection.clone().unwrap_or_default() };
    let name = default_task_name(TaskKind::Backup, &source_what(&connection, &database, &collection, connections));
    TaskForm {
        name,
        kind: TaskKind::Backup,
        connection,
        database,
        collection,
        format: TaskFormat::Archive,
        filter: String::new(),
        projection: String::new(),
        folder: folder.to_owned(),
        pattern: DEFAULT_PATTERN.to_owned(),
        when: ScheduleKind::Daily,
        every: 6,
        time: "02:00".to_owned(),
        days: vec![1],
        keep: "7".to_owned(),
        run_missed: false,
        notify_success: false,
        enabled: true,
    }
}

/// The formats of a kind, in the order the form lists them.
fn formats_of(kind: TaskKind) -> &'static [TaskFormat; 3] {
    match kind {
        TaskKind::Backup => &BACKUP_FORMATS,
        TaskKind::Export => &EXPORT_FORMATS,
    }
}

/// The form with another kind: a name still at its default follows (`Back up shop.orders` becomes `Export
/// shop.orders`), a name the user typed stays; the format becomes the kind's default when it is not one of its own.
#[must_use]
pub fn with_kind(form: &TaskForm, kind: TaskKind, connections: &[ConnectionView]) -> TaskForm {
    let what = form_what(form, connections);
    let name = if form.name == default_task_name(form.kind, &what) {
        default_task_name(kind, &what)
    } else {
        form.name.clone()
    };
    let format = if formats_of(kind).contains(&form.format) {
        form.format
    } else if kind == TaskKind::Backup {
        TaskFormat::Archive
    } else {
        TaskFormat::Jsonl
    };
    TaskForm { kind, name, format, ..form.clone() }
}

/// The schedule the form says.
#[must_use]
pub fn schedule_of(form: &TaskForm) -> Schedule {
    match form.when {
        ScheduleKind::Hours => Schedule::Hours { every: form.every, time: form.time.clone() },
        ScheduleKind::Daily => Schedule::Daily { time: form.time.clone() },
        ScheduleKind::Weekly => {
            let mut days = form.days.clone();
            days.sort_unstable();
            Schedule::Weekly { days, time: form.time.clone() }
        }
    }
}

fn object_problem(text: &str, label: &str, read: &impl Fn(&str) -> ObjectReading) -> Option<String> {
    if js_trim(text).is_empty() {
        return None;
    }
    match read(text) {
        ObjectReading::Object => None,
        ObjectReading::Other => Some(problem_text::not_object(label)),
        ObjectReading::Error { error } => Some(problem_text::parse_error(label, &error)),
    }
}

fn source_problems(form: &TaskForm, problems: &mut FormProblems) {
    if form.kind == TaskKind::Backup {
        if !form.collection.is_empty() && form.database.is_empty() {
            problems.set(FormField::Database, problem_text::DATABASE_OF_COLLECTION);
        }
        if !BACKUP_FORMATS.contains(&form.format) {
            problems.set(FormField::Format, problem_text::BACKUP_FORMAT);
        }
        return;
    }
    if form.database.is_empty() {
        problems.set(FormField::Database, problem_text::DATABASE);
    }
    if form.collection.is_empty() {
        problems.set(FormField::Collection, problem_text::COLLECTION);
    }
    if !EXPORT_FORMATS.contains(&form.format) {
        problems.set(FormField::Format, problem_text::EXPORT_FORMAT);
    }
}

fn query_problems(form: &TaskForm, read: &impl Fn(&str) -> ObjectReading, problems: &mut FormProblems) {
    if form.kind != TaskKind::Export {
        return;
    }
    problems.filter = object_problem(&form.filter, problem_text::FILTER, read);
    problems.projection = object_problem(&form.projection, problem_text::PROJECTION, read);
}

/// Whether **Keep** is a whole number from 0, as `/^\s*\d+\s*$/u` and `Number.isInteger(Number(keep))` take it.
fn keep_is_whole(keep: &str) -> bool {
    let digits = keep.trim_matches(is_js_space);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) && is_integer(string_to_number(keep))
}

fn schedule_problems(form: &TaskForm, problems: &mut FormProblems) {
    if js_trim(&form.folder).is_empty() {
        problems.set(FormField::Folder, problem_text::FOLDER);
    }
    problems.pattern = pattern_error(&form.pattern);
    if parse_time(&form.time).is_none() {
        problems.set(FormField::Time, problem_text::TIME);
    }
    if form.when == ScheduleKind::Weekly && form.days.is_empty() {
        problems.set(FormField::Days, problem_text::DAYS);
    }
    if form.when == ScheduleKind::Hours && !HOUR_CHOICES.contains(&form.every) {
        problems.set(FormField::Every, problem_text::EVERY);
    }
    if !keep_is_whole(&form.keep) {
        problems.set(FormField::Keep, problem_text::KEEP);
    }
}

/// What is wrong with the form, field by field, in the order of the form; the filter and the projection read by
/// braces ([`read_by_braces`]).
#[must_use]
pub fn form_problems(form: &TaskForm) -> FormProblems {
    form_problems_with(form, read_by_braces)
}

/// What is wrong with the form, field by field, in the order of the form, the filter and the projection read by
/// `read`.
#[must_use]
pub fn form_problems_with(form: &TaskForm, read: impl Fn(&str) -> ObjectReading) -> FormProblems {
    let mut problems = FormProblems::default();
    if js_trim(&form.name).is_empty() {
        problems.set(FormField::Name, problem_text::NAME);
    }
    if form.connection.is_empty() {
        problems.set(FormField::Connection, problem_text::CONNECTION);
    }
    source_problems(form, &mut problems);
    query_problems(form, &read, &mut problems);
    schedule_problems(form, &mut problems);
    problems
}

/// What a form names its output by: its pattern, its format, its database and collection when they are not empty.
fn output_source(form: &TaskForm) -> OutputSource<'_> {
    OutputSource {
        pattern: &form.pattern,
        format: form.format,
        database: Some(form.database.as_str()).filter(|database| !database.is_empty()),
        collection: Some(form.collection.as_str()).filter(|collection| !collection.is_empty()),
    }
}

/// The example name under **File name**: `e.g. shop_2026-11-17_02-00-00.agz`; empty while the pattern is wrong.
#[must_use]
pub fn example_name(form: &TaskForm, connection_name: &str, now: f64, zone: &LocalZone) -> String {
    if pattern_error(&form.pattern).is_some() {
        return String::new();
    }
    form_text::example(&output_name(&output_source(form), now, connection_name, zone))
}

/// The schedule and its next three runs: `Daily at 02:00. Next: today 02:00, …`; empty while it has none.
#[must_use]
pub fn schedule_preview(form: &TaskForm, now: f64, zone: &LocalZone) -> String {
    let schedule = schedule_of(form);
    let next = next_runs(&schedule, now, 3, zone);
    if next.is_empty() {
        return String::new();
    }
    let next: Vec<String> = next.into_iter().map(|at| when_text(at, now, zone)).collect();
    form_text::preview(&describe_schedule(&schedule), &next.join(", "))
}

/// A whole number in base 36, as `Number.prototype.toString(36)` writes it.
fn base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut written = Vec::new();
    loop {
        written.push(char::from(DIGITS[usize::try_from(value % 36).unwrap_or(0)]));
        value /= 36;
        if value == 0 {
            break;
        }
    }
    written.iter().rev().collect()
}

/// A new id that no task has, from the time: `t-<time in base 36>`, then `-2`, `-3`…
#[must_use]
pub fn new_task_id(now: f64, taken: &[&str]) -> TaskId {
    let whole = math_max(0.0, now.floor());
    // The time is a whole number of milliseconds from 0, well within the range of `u64`; `NaN` and `Infinity` are
    // written as JavaScript writes them.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let time = if whole.is_finite() { base36(whole as u64) } else { js_number_text(whole) };
    let base = format!("t-{time}");
    let mut id = base.clone();
    let mut suffix = 2;
    while taken.contains(&id.as_str()) {
        id = format!("{base}-{suffix}");
        suffix += 1;
    }
    task_id(&id)
}

/// A text trimmed, or none when it is empty.
fn optional_text(value: &str) -> Option<String> {
    let trimmed = js_trim(value);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// What saving a form needs besides it: the id, the task it edits, the connection chosen, the time.
#[derive(Clone, Copy, Debug)]
pub struct TaskSaving<'a> {
    /// The id of the task.
    pub id: &'a TaskId,
    /// The task it edits; none for a new one.
    pub old: Option<&'a ScheduledTask>,
    /// The connection chosen.
    pub connection: &'a ConnectionView,
    /// The time.
    pub now: f64,
}

/// The task the form saves. A new task, a task enabled again or a task whose schedule changed counts its runs from
/// `now`; any other change keeps when they counted from.
#[must_use]
pub fn task_from_form(form: &TaskForm, saving: &TaskSaving<'_>) -> ScheduledTask {
    let schedule = schedule_of(form);
    let since = match saving.old {
        Some(old) if !(!old.enabled && form.enabled) && old.schedule == schedule => old.since,
        _ => saving.now,
    };
    let export = form.kind == TaskKind::Export;
    // `Number(keep)`: a whole number from 0 once the form has no problem; one past the range of `u64` is kept at its
    // largest value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let keep = string_to_number(&form.keep) as u64;
    ScheduledTask {
        id: saving.id.clone(),
        name: js_trim(&form.name).to_owned(),
        engine: saving.connection.saved.engine,
        kind: form.kind,
        enabled: form.enabled,
        connection: saving.connection.saved.id.clone(),
        database: optional_text(&form.database),
        collection: if js_trim(&form.database).is_empty() { None } else { optional_text(&form.collection) },
        format: form.format,
        filter: if export { optional_text(&form.filter) } else { None },
        projection: if export { optional_text(&form.projection) } else { None },
        folder: js_trim(&form.folder).to_owned(),
        pattern: form.pattern.clone(),
        schedule,
        keep,
        run_missed: form.run_missed,
        notify_success: form.notify_success,
        since,
    }
}

/// What the page says once the task is saved: its schedule, and its next run or that it is disabled.
#[must_use]
pub fn saved_message(task: &ScheduledTask, state: &TaskState, now: f64, zone: &LocalZone) -> String {
    let schedule = describe_schedule(&task.schedule);
    match next_task_run(task, state, zone) {
        None => plan_text::saved_disabled(&task.name, &schedule),
        Some(next) => plan_text::saved(&task.name, &schedule, &when_text(next, now, zone)),
    }
}

/// The form from what the window sent, or none when it is not one: an object with a name and the kind `backup` or
/// `export` (and, unlike the TypeScript, which takes the rest on trust, every other field of the form).
#[must_use]
pub fn form_from_json(value: Option<&Json>) -> Option<TaskForm> {
    let fields = value?.as_object()?;
    let named = fields.get("name").is_some_and(Json::is_string);
    let kind = fields.get("kind").and_then(Json::as_str);
    if !named || !matches!(kind, Some("backup" | "export")) {
        return None;
    }
    serde_json::from_value(Json::Object(fields.clone())).ok()
}

/// Feature: task.edit — `args` is `{ form, task }`: the fields of the form, and the task it edits (none for a new one).
/// The plan is `save the scheduled task "<name>"`, after which the page says what was saved and when it runs next.
/// Started without a form (**New task…**, **Schedule…**, **Edit**), it opens the page with the form instead.
///
/// # Errors
/// None: every case is a plan, a read or a refusal.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let Some(form) = form_from_json(args.get("form")) else {
        return Ok(open_form(context, answers));
    };
    if let Some(first) = form_problems(&form).first() {
        return Ok(refuse("task.edit/invalid", first));
    }
    let connection = saved_connection(&context.state.connections, &ConnectionId::from(form.connection.as_str()));
    let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Mongodb) else {
        return Ok(refuse("task.edit/no-connection", problem_text::CONNECTION));
    };
    let tasks = tasks_of(&context.state);
    let editing = args.get("task").and_then(Json::as_str).and_then(|id| task_by_id(&context.state, &task_id(id)));
    let id = editing.map_or_else(
        || {
            let taken: Vec<&str> = tasks.tasks.iter().map(|each| each.id.as_str()).collect();
            new_task_id(context.now, &taken)
        },
        |editing| editing.id.clone(),
    );
    let task = task_from_form(&form, &TaskSaving { id: &id, old: editing, connection, now: context.now });
    let message = saved_message(&task, state_of(tasks, &id), context.now, &context.zone);
    Ok(run(Plan {
        title: plan_text::save(&task.name),
        steps: vec![app_step(
            "task.save",
            json!({ "task": to_json(&task), "message": message }),
            plan_text::save(&task.name),
        )],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_EDIT.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: task.edit, as the runner starts it.
pub const EDIT: OperationFeature = OperationFeature { id: "task.edit", plan };

/// The fields whose problems the form shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Touched {
    /// Every field, once the form's button was pressed (`all`).
    All,
    /// The fields that lost the focus.
    Fields(Vec<FormField>),
}

/// What the form is drawn from.
#[derive(Clone, Copy, Debug)]
pub struct FormInput<'a> {
    /// The form.
    pub form: &'a TaskForm,
    /// The name of the task edited; none for a new task.
    pub editing: Option<&'a str>,
    /// The saved connections.
    pub connections: &'a [ConnectionView],
    /// The fields that lost the focus, or all once the form's button was pressed: only their problems are shown.
    pub touched: &'a Touched,
    /// The time.
    pub now: f64,
}

/// A choice of a list of the form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FormChoice {
    /// What it sets.
    pub value: String,
    /// What it shows.
    pub label: String,
}

/// The form of a task, as the page draws it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormView {
    /// Its title.
    pub title: String,
    /// Its button.
    pub button: &'static str,
    /// The button that closes it.
    pub cancel: &'static str,
    /// The saved MongoDB connections: a Redis connection is never offered.
    pub connections: Vec<FormChoice>,
    /// What the kind writes.
    pub kind_hint: &'static str,
    /// The formats of the kind.
    pub formats: Vec<FormChoice>,
    /// Filter and projection are asked for an export only.
    pub asks_query: bool,
    /// What CSV writes, for an export to CSV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csv_hint: Option<&'static str>,
    /// The example name under **File name**.
    pub example: String,
    /// The placeholders, under **File name**.
    pub placeholders: String,
    /// The schedule and its next three runs; empty while the time or the days are wrong.
    pub preview: String,
    /// Under the schedule.
    pub local_time: &'static str,
    /// `the last 7 files`, `the last 7 folders`.
    pub keeps: String,
    /// Under **Keep**.
    pub keep_hint: &'static str,
    /// The problems of the fields touched.
    pub problems: FormProblems,
}

fn shown_problems(problems: &FormProblems, touched: &Touched) -> FormProblems {
    let Touched::Fields(fields) = touched else {
        return problems.clone();
    };
    let mut shown = FormProblems::default();
    for (field, problem) in problems.entries() {
        if fields.contains(&field) {
            shown.set(field, problem);
        }
    }
    shown
}

/// The form as the page draws it (`task.show`, its item 4), its times in local time.
#[must_use]
pub fn form_view(input: &FormInput<'_>, zone: &LocalZone) -> FormView {
    let FormInput { form, connections, now, .. } = *input;
    let problems = form_problems(form);
    let name = connection_name(connections, &form.connection).unwrap_or_default();
    let keep = string_to_number(&form.keep);
    let export = form.kind == TaskKind::Export;
    FormView {
        title: input.editing.map_or_else(|| form_text::NEW_TITLE.to_owned(), form_text::edit_title),
        button: if input.editing.is_none() { form_text::CREATE } else { form_text::SAVE },
        cancel: form_text::CANCEL,
        connections: connections
            .iter()
            .filter(|each| each.saved.engine == EngineName::Mongodb)
            .map(|each| FormChoice { value: each.saved.id.as_str().to_owned(), label: each.saved.name.clone() })
            .collect(),
        kind_hint: if export { form_text::EXPORT_HINT } else { form_text::BACKUP_HINT },
        formats: formats_of(form.kind)
            .iter()
            .map(|format| FormChoice {
                value: to_json(format).as_str().unwrap_or_default().to_owned(),
                label: format_label(*format).to_owned(),
            })
            .collect(),
        asks_query: export,
        csv_hint: (export && form.format == TaskFormat::Csv).then_some(form_text::CSV_HINT),
        example: example_name(form, name, now, zone),
        placeholders: form_text::placeholders(),
        preview: if problems.time.is_none() && problems.days.is_none() {
            schedule_preview(form, now, zone)
        } else {
            String::new()
        },
        local_time: form_text::LOCAL_TIME,
        keeps: if writes_folder(form.kind, form.format) {
            form_text::keep_folders(keep)
        } else {
            form_text::keep_files(keep)
        },
        keep_hint: form_text::KEEP_HINT,
        problems: shown_problems(&problems, input.touched),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::task::testing::{
        ROME, answers, app_state_with, at, cache_connection, connection, context_of, local_connection, step_texts,
        steps_json, task, tasks_with,
    };

    fn connections() -> Vec<ConnectionView> {
        vec![local_connection(), cache_connection()]
    }

    fn shop_form() -> TaskForm {
        let source = TaskSource {
            connection: Some(ConnectionId::from("c-local")),
            database: Some("shop".to_owned()),
            collection: None,
        };
        new_task_form(&source, &connections(), "D:\\backups")
    }

    fn now() -> f64 {
        at(&[2026, 11, 11, 9])
    }

    fn form_json(form: &TaskForm) -> Json {
        to_json(form)
    }

    fn plan_of(form: &TaskForm, state_connections: Option<Vec<ConnectionView>>) -> Outcome {
        let mut state = app_state_with(tasks_with(vec![], vec![], vec![]));
        if let Some(saved) = state_connections {
            state.connections.saved = saved;
        }
        plan(&context_of("task.edit", state, now()), &answers(json!({ "args": { "form": form_json(form) } }))).unwrap()
    }

    fn saved(form: &TaskForm, old: Option<&ScheduledTask>) -> ScheduledTask {
        let tasks = tasks_with(old.into_iter().cloned().collect(), vec![], vec![]);
        let mut args = json!({ "form": form_json(form) });
        if let Some(old) = old {
            args["task"] = json!(old.id);
        }
        let outcome = plan(&context_of("task.edit", app_state_with(tasks), now()), &answers(json!({ "args": args })));
        let step = &steps_json(&outcome.unwrap())[0];
        assert_eq!(step["kind"], "app", "task.edit made no plan.");
        serde_json::from_value(step["args"]["task"].clone()).unwrap()
    }

    fn message(form: &TaskForm) -> String {
        let steps = steps_json(&plan_of(form, None));
        steps[0]["args"]["message"].as_str().unwrap_or_default().to_owned()
    }

    fn view(form: &TaskForm, touched: &Touched, now: f64) -> FormView {
        let connections = connections();
        form_view(&FormInput { form, editing: None, connections: &connections, touched, now }, &ROME)
    }

    fn none() -> Touched {
        Touched::Fields(Vec::new())
    }

    mod task_edit {
        use super::*;

        #[test]
        fn opens_schedule_on_the_database_shop_with_a_daily_backup_at_02_00_that_keeps_7() {
            assert_match(
                &shop_form(),
                &json!({
                    "name": "Back up shop",
                    "kind": "backup",
                    "format": "archive",
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "",
                    "when": "daily",
                    "time": "02:00",
                    "keep": "7",
                    "enabled": true,
                    "runMissed": false,
                    "notifySuccess": false,
                }),
            );
            assert_eq!(view(&shop_form(), &none(), now()).formats[0].label, "Archive (.agz)");
        }

        #[test]
        fn names_a_task_of_a_collection_after_it_and_renames_a_default_name_when_the_kind_changes() {
            let connections = connections();
            let source = TaskSource {
                connection: Some(ConnectionId::from("c-local")),
                database: Some("shop".to_owned()),
                collection: Some("orders".to_owned()),
            };
            let orders = new_task_form(&source, &connections, "D:\\backups");
            assert_eq!(orders.name, "Back up shop.orders");
            let exported = with_kind(&orders, TaskKind::Export, &connections);
            assert_match(&exported, &json!({ "name": "Export shop.orders", "format": "jsonl" }));
            assert_match(
                &with_kind(&exported, TaskKind::Backup, &connections),
                &json!({ "name": "Back up shop.orders", "format": "archive" }),
            );
            let nightly = TaskForm { name: "Nightly orders".to_owned(), ..orders };
            assert_eq!(with_kind(&nightly, TaskKind::Export, &connections).name, "Nightly orders");
            assert_eq!(new_task_form(&TaskSource::default(), &connections, "").name, "Backup");
            let local = TaskSource { connection: Some(ConnectionId::from("c-local")), ..TaskSource::default() };
            assert_eq!(new_task_form(&local, &connections, "").name, "Back up Local");
        }

        #[test]
        fn refuses_an_export_with_no_collection_and_saves_nothing() {
            let form = with_kind(&shop_form(), TaskKind::Export, &connections());
            assert_eq!(form_problems(&form).collection.as_deref(), Some("An export is of one collection: enter it"));
            assert_match(&plan_of(&form, None), &json!({ "kind": "refuse", "code": "task.edit/invalid" }));
        }

        #[test]
        fn says_what_is_wrong_with_each_field() {
            let wrong = TaskForm {
                name: " ".to_owned(),
                connection: String::new(),
                database: String::new(),
                filter: "status".to_owned(),
                folder: String::new(),
                pattern: "backup".to_owned(),
                when: ScheduleKind::Hours,
                every: 5,
                time: "25:00".to_owned(),
                keep: "-1".to_owned(),
                ..with_kind(&shop_form(), TaskKind::Export, &connections())
            };
            assert_json(
                &form_problems(&wrong),
                &json!({
                    "name": "Enter a name",
                    "connection": "Choose a connection",
                    "database": "Enter the database",
                    "collection": "An export is of one collection: enter it",
                    "filter": "Filter must be an object, e.g. { status: \"active\" }",
                    "folder": "Choose the folder",
                    "pattern": "Include the date or time, e.g. {date}_{time}, so the runs write different files",
                    "time": "Enter a time as HH:MM, e.g. 02:30",
                    "every": "Every 1, 2, 3, 4, 6, 8, 12 hours",
                    "keep": "Enter how many to keep (0: all)",
                }),
            );
            let projected = TaskForm {
                kind: TaskKind::Export,
                collection: "orders".to_owned(),
                projection: "{ total".to_owned(),
                ..shop_form()
            };
            let problems =
                form_problems_with(&projected, |_| ObjectReading::Error { error: "Unexpected end".to_owned() });
            assert_eq!(problems.projection.as_deref(), Some("Projection: Unexpected end"));
            let no_database = TaskForm { database: String::new(), collection: "orders".to_owned(), ..shop_form() };
            assert_eq!(form_problems(&no_database).database.as_deref(), Some("Enter the database of the collection"));
        }

        #[test]
        fn shows_the_problems_of_the_fields_touched_only_and_the_example_name_under_the_file_name() {
            let form = TaskForm { name: String::new(), pattern: "backup".to_owned(), ..shop_form() };
            assert_json(
                &view(&form, &Touched::Fields(vec![FormField::Pattern]), now()).problems,
                &json!({
                    "pattern": "Include the date or time, e.g. {date}_{time}, so the runs write different files",
                }),
            );
            assert_eq!(view(&form, &Touched::All, now()).problems.name.as_deref(), Some("Enter a name"));
            assert_eq!(view(&shop_form(), &none(), now()).example, "e.g. shop_2026-11-11_09-00-00.agz");
        }

        #[test]
        fn shows_the_next_three_runs_and_none_while_a_weekly_schedule_has_no_day() {
            assert_eq!(
                view(&shop_form(), &none(), at(&[2026, 11, 11, 1])).preview,
                "Daily at 02:00. Next: today 02:00, tomorrow 02:00, Fri 13 Nov 02:00",
            );
            let weekly = TaskForm { when: ScheduleKind::Weekly, days: Vec::new(), ..shop_form() };
            assert_eq!(form_problems(&weekly).days.as_deref(), Some("Choose at least one day"));
            assert_eq!(view(&weekly, &none(), now()).preview, "");
        }

        #[test]
        fn says_the_next_run_once_saved_or_that_the_task_is_disabled() {
            assert_eq!(message(&shop_form()), "Saved \"Back up shop\" (Daily at 02:00). Next run: tomorrow 02:00.");
            let disabled = TaskForm { enabled: false, ..shop_form() };
            assert_eq!(message(&disabled), "Saved \"Back up shop\" (Daily at 02:00). It is disabled.");
            assert_eq!(step_texts(&plan_of(&shop_form(), None)), ["save the scheduled task \"Back up shop\""]);
        }

        #[test]
        fn keeps_when_the_runs_count_from_when_only_the_name_changes_and_restarts_them_when_the_time_changes() {
            let old = task(|task| {
                task.schedule = Schedule::Daily { time: "02:00".to_owned() };
                task.since = at(&[2026, 1, 1]);
            });
            let renamed = TaskForm { name: "Nightly".to_owned(), ..shop_form() };
            assert_eq!(saved(&renamed, Some(&old)).since, at(&[2026, 1, 1]));
            let later = TaskForm { time: "03:00".to_owned(), ..shop_form() };
            assert_eq!(saved(&later, Some(&old)).since, now());
            let disabled = ScheduledTask { enabled: false, ..old };
            assert_eq!(saved(&shop_form(), Some(&disabled)).since, now());
            assert_eq!(saved(&shop_form(), None).since, now());
        }

        #[test]
        fn offers_no_redis_connection_and_refuses_one_that_is_no_longer_saved() {
            assert_json(
                &view(&shop_form(), &none(), now()).connections,
                &json!([{ "value": "c-local", "label": "Local" }]),
            );
            let gone = plan_of(&shop_form(), Some(vec![cache_connection()]));
            assert_match(
                &gone,
                &json!({ "kind": "refuse", "code": "task.edit/no-connection", "message": "Choose a connection" }),
            );
            let redis = plan_of(&TaskForm { connection: "c-cache".to_owned(), ..shop_form() }, None);
            assert_match(&redis, &json!({ "kind": "refuse", "code": "task.edit/no-connection" }));
        }

        #[test]
        fn saves_a_task_on_a_read_only_connection() {
            let read_only = connection("c-local", "Local", |connection| connection.saved.read_only = true);
            let outcome = plan_of(&shop_form(), Some(vec![read_only]));
            assert!(matches!(outcome, Outcome::Run { .. }));
        }

        #[test]
        fn stores_the_engine_of_the_connection_and_keeps_it_when_the_task_is_saved_again() {
            let first = saved(&shop_form(), None);
            assert_match(
                &first,
                &json!({ "engine": "mongodb", "connection": "c-local", "id": format!("t-{}", base36(now() as u64)) }),
            );
            let again = TaskForm { name: "Again".to_owned(), ..shop_form() };
            assert_eq!(saved(&again, Some(&first)).engine, EngineName::Mongodb);
        }

        #[test]
        fn keeps_the_filter_and_the_projection_of_an_export_only() {
            let exported = TaskForm {
                collection: "orders".to_owned(),
                filter: " { status: \"open\" } ".to_owned(),
                projection: "{ total: 1 }".to_owned(),
                ..with_kind(&shop_form(), TaskKind::Export, &connections())
            };
            let id = task(|_| {}).id;
            let local = local_connection();
            let saving = TaskSaving { id: &id, old: None, connection: &local, now: now() };
            assert_match(
                &task_from_form(&exported, &saving),
                &json!({ "filter": "{ status: \"open\" }", "projection": "{ total: 1 }" }),
            );
            let backup = TaskForm { kind: TaskKind::Backup, format: TaskFormat::Archive, ..exported };
            assert!(to_json(&task_from_form(&backup, &saving)).get("filter").is_none());
        }
    }

    #[test]
    fn writes_the_saved_task_as_the_typescript_does() {
        let weekly = TaskForm { when: ScheduleKind::Weekly, days: vec![4, 1], keep: " 07 ".to_owned(), ..shop_form() };
        let step = &steps_json(&plan_of(&weekly, None))[0];
        assert_json(
            step,
            &json!({
                "kind": "app",
                "action": "task.save",
                "args": {
                    "task": {
                        "id": "t-mwbtwjk0",
                        "name": "Back up shop",
                        "engine": "mongodb",
                        "kind": "backup",
                        "enabled": true,
                        "connection": "c-local",
                        "database": "shop",
                        "format": "archive",
                        "folder": "D:\\backups",
                        "pattern": "{name}_{date}_{time}",
                        "schedule": { "kind": "weekly", "days": [1, 4], "time": "02:00" },
                        "keep": 7,
                        "runMissed": false,
                        "notifySuccess": false,
                        "since": 1_794_384_000_000_i64,
                    },
                    "message": "Saved \"Back up shop\" (Mon, Thu at 02:00). Next run: tomorrow 02:00.",
                },
                "text": "save the scheduled task \"Back up shop\"",
            }),
        );
        assert_eq!(new_task_id(0.0, &["t-0", "t-0-2"]).as_str(), "t-0-3");
        assert_eq!(new_task_id(-5.0, &[]).as_str(), "t-0");
    }
}
