//! Ported from `src/features/task/editing/form-request.ts`
//! Opening the form of a task (`task.edit` started without a form): **New task…**, **Schedule…** on a connection, a
//! database or a collection, **Edit** and a double click on a task. The plan opens the Scheduled tasks page and keeps
//! the request until Datardo quits (`state.runner.remembered`), which the page reads to open its form once per
//! request: a new task of the source, in the folder of the last backup made by hand, or the task edited.

use crate::task::edit::{ScheduleKind, TaskForm, TaskSource};
use crate::task::text::plan_text;
use crate::task::types::{arguments_of, task_by_id};
use crate::transfer::ask::choose_path::{path_parse, path_request};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Undo,
    need_read, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, JsonObject, js_number, serialize_js_number};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tasks::{Schedule, ScheduledTask, TaskId, task_id};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The key the request is kept under, the identifier of the feature that makes it.
pub const FORM_REQUEST_KEY: &str = "task.edit";

/// A request to open the form: when it was made, and the task it edits or the source and folder of a new one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormRequest {
    /// When it was made: the page opens each request once.
    #[serde(serialize_with = "serialize_js_number")]
    pub asked: f64,
    /// The task edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// The source of a new task.
    pub source: TaskSource,
    /// The folder of a new task: that of the last backup made by hand, else the home folder.
    pub folder: String,
}

/// A field that is a text that is not empty.
fn text_of<'a>(fields: &'a JsonObject, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str).filter(|value| !value.is_empty())
}

/// The request kept, or none when there is none.
#[must_use]
pub fn form_request_of(value: &Json) -> Option<FormRequest> {
    let fields = value.as_object()?;
    let asked = fields.get("asked").and_then(Json::as_f64)?;
    // `typeof source === 'object'`: an array is one too, and has none of the fields.
    let empty = JsonObject::new();
    let source = fields.get("source").and_then(Json::as_object).unwrap_or(&empty);
    Some(FormRequest {
        asked,
        task: text_of(fields, "task").map(task_id),
        source: source_of(source),
        folder: text_of(fields, "folder").unwrap_or_default().to_owned(),
    })
}

/// The source in fields: the connection, the database, and the collection of the database.
fn source_of(fields: &JsonObject) -> TaskSource {
    let database = text_of(fields, "database");
    TaskSource {
        connection: text_of(fields, "connection").map(ConnectionId::from),
        database: database.map(str::to_owned),
        collection: database.and(text_of(fields, "collection")).map(str::to_owned),
    }
}

/// The fields of a target on a connection, a database or a collection; none for any other.
fn target_fields(target: &Target) -> JsonObject {
    let value = match target {
        Target::Connection { connection } => json!({ "connection": connection }),
        Target::Database { connection, database } => json!({ "connection": connection, "database": database }),
        Target::Collection { connection, database, collection } => {
            json!({ "connection": connection, "database": database, "collection": collection })
        }
        _ => return JsonObject::new(),
    };
    value.as_object().cloned().unwrap_or_default()
}

/// The source of a new task: the connection, database and collection **Schedule…** was started on, from its arguments
/// or its target; nothing on a connection that is not MongoDB.
#[must_use]
pub fn requested_source(context: &Context, answers: &Answers) -> TaskSource {
    let args = arguments_of(answers);
    let source = if text_of(&args, "connection").is_none() {
        source_of(&target_fields(&context.target))
    } else {
        source_of(&args)
    };
    let connection =
        source.connection.as_ref().and_then(|connection| saved_connection(&context.state.connections, connection));
    if connection.is_some_and(|connection| connection.saved.engine == EngineName::Mongodb) {
        source
    } else {
        TaskSource::default()
    }
}

/// The form of a task that exists, as it was saved.
#[must_use]
pub fn task_form(task: &ScheduledTask) -> TaskForm {
    let schedule = &task.schedule;
    let (when, time) = match schedule {
        Schedule::Hours { time, .. } => (ScheduleKind::Hours, time),
        Schedule::Daily { time } => (ScheduleKind::Daily, time),
        Schedule::Weekly { time, .. } => (ScheduleKind::Weekly, time),
    };
    TaskForm {
        name: task.name.clone(),
        kind: task.kind,
        connection: task.connection.as_str().to_owned(),
        database: task.database.clone().unwrap_or_default(),
        collection: task.collection.clone().unwrap_or_default(),
        format: task.format,
        filter: task.filter.clone().unwrap_or_default(),
        projection: task.projection.clone().unwrap_or_default(),
        folder: task.folder.clone(),
        pattern: task.pattern.clone(),
        when,
        every: if let Schedule::Hours { every, .. } = schedule { *every } else { 6 },
        time: time.clone(),
        days: if let Schedule::Weekly { days, .. } = schedule { days.clone() } else { vec![1] },
        // `String(task.keep)`: a count of outputs, well within the integers a number holds exactly.
        keep: js_number_text(task.keep as f64),
        run_missed: task.run_missed,
        notify_success: task.notify_success,
        enabled: task.enabled,
    }
}

fn default_folder_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "task.default-folder".to_owned(), args: args.clone() }))
}

fn default_folder_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(folder)) => Json::String(folder),
        _ => Json::String(String::new()),
    })
}

/// The read of the folder of a new task: the folder of the last backup made by hand, else the home folder.
pub const DEFAULT_FOLDER_READ: ReadFeature = ReadFeature {
    id: "task.edit:default-folder",
    request: default_folder_request,
    parse: default_folder_parse,
    after: None,
};

fn folder_dialog_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(path_request("backup.choose-path", args))
}

/// **Browse…** of the form: the system's folder dialog, which answers the path, or null when it was closed.
pub const FOLDER_DIALOG: ReadFeature =
    ReadFeature { id: "task.edit:folder", request: folder_dialog_request, parse: path_parse, after: None };

/// The plan that opens the page, keeping the request when there is one.
fn opened(request: Option<Json>) -> Outcome {
    let mut after: Vec<After> =
        request.map(|value| After::Remember { key: FORM_REQUEST_KEY.to_owned(), value }).into_iter().collect();
    after.push(After::Open { page: "tasks".to_owned(), at: None });
    run(Plan {
        title: plan_text::OPEN_FORM.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_EDIT.to_owned() },
        publishes: false,
        after,
    })
}

/// The plan of `task.edit` started without a form: the page with the form of `args.task`, or of a new task of the
/// source it was started on, in the default folder.
#[must_use]
pub fn open_form(context: &Context, answers: &Answers) -> Outcome {
    if let Some(edited) = text_of(&arguments_of(answers), "task") {
        let task = task_by_id(&context.state, &task_id(edited));
        return opened(task.map(|task| json!({ "asked": js_number(context.now), "task": task.id })));
    }
    let Some(folder) = answers.get("folder").and_then(Json::as_str) else {
        return need_read("folder", DEFAULT_FOLDER_READ.id, Json::Null);
    };
    let source = requested_source(context, answers);
    opened(Some(json!({ "asked": js_number(context.now), "source": source, "folder": folder })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::task::testing::{answers, app_state_with, at, context_of, task, tasks_with};
    use datardo_shared::json::to_json;

    fn on(target: Target, args: Json, folder: Option<&str>) -> Outcome {
        let mut context = context_of(
            "task.edit",
            app_state_with(tasks_with(vec![task(|_| {})], vec![], vec![])),
            at(&[2026, 11, 1, 10, 0]),
        );
        context.target = target;
        let mut given = answers(json!({ "args": args }));
        if let Some(folder) = folder {
            given.insert("folder".to_owned(), json!(folder));
        }
        open_form(&context, &given)
    }

    fn after_of(outcome: &Outcome) -> Vec<After> {
        match outcome {
            Outcome::Run { plan } => plan.after.clone(),
            _ => Vec::new(),
        }
    }

    fn remembered(outcome: &Outcome) -> Json {
        match after_of(outcome).first() {
            Some(After::Remember { value, .. }) => value.clone(),
            _ => Json::Null,
        }
    }

    mod task_edit {
        use super::*;

        #[test]
        fn reads_the_default_folder_then_opens_the_page_with_the_form_of_a_new_task_of_the_database() {
            let database = Target::Database { connection: ConnectionId::from("c-local"), database: "shop".to_owned() };
            assert_match(
                &on(database.clone(), Json::Null, None),
                &json!({ "kind": "read", "need": { "key": "folder", "read": "task.edit:default-folder" } }),
            );
            let outcome = on(database, Json::Null, Some("D:\\backups"));
            assert!(matches!(outcome, Outcome::Run { .. }));
            assert_json(
                &after_of(&outcome),
                &json!([
                    {
                        "kind": "remember",
                        "key": FORM_REQUEST_KEY,
                        "value": {
                            "asked": js_number(at(&[2026, 11, 1, 10, 0])),
                            "source": { "connection": "c-local", "database": "shop" },
                            "folder": "D:\\backups",
                        },
                    },
                    { "kind": "open", "page": "tasks" },
                ]),
            );
            let request = form_request_of(&remembered(&outcome));
            assert_json(
                &request.map(|request| request.source),
                &json!({ "connection": "c-local", "database": "shop" }),
            );
        }

        #[test]
        fn opens_the_form_of_a_task_edited_as_it_was_saved_and_no_source_on_a_redis_connection() {
            let outcome = on(Target::App, json!({ "task": "t-1" }), None);
            assert_json(
                &after_of(&outcome).first(),
                &json!({
                    "kind": "remember",
                    "key": FORM_REQUEST_KEY,
                    "value": { "asked": js_number(at(&[2026, 11, 1, 10, 0])), "task": "t-1" },
                }),
            );
            assert_match(
                &task_form(&task(|_| {})),
                &json!({ "name": "Back up shop", "database": "shop", "when": "daily", "keep": "7" }),
            );
            let redis =
                on(Target::Connection { connection: ConnectionId::from("c-cache") }, Json::Null, Some("D:\\backups"));
            assert_json(&form_request_of(&remembered(&redis)).map(|request| request.source), &json!({}));
        }
    }

    #[test]
    fn reads_a_request_kept_and_leaves_out_what_is_not_one() {
        assert_eq!(form_request_of(&json!("task.edit")), None);
        assert_eq!(form_request_of(&json!({ "task": "t-1" })), None);
        let request = form_request_of(&json!({ "asked": 5, "task": "", "source": [], "folder": 3 })).unwrap();
        assert_json(&request, &json!({ "asked": 5, "source": {}, "folder": "" }));
        let collection = form_request_of(&json!({ "asked": 5, "source": { "collection": "orders" } })).unwrap();
        assert_eq!(collection.source, TaskSource::default());
    }

    #[test]
    fn takes_the_source_from_the_arguments_before_the_target() {
        let mut context = context_of("task.edit", app_state_with(tasks_with(vec![], vec![], vec![])), 0.0);
        context.target = Target::Collection {
            connection: ConnectionId::from("c-local"),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
        };
        assert_json(
            &requested_source(&context, &answers(json!({ "args": null }))),
            &json!({ "connection": "c-local", "database": "shop", "collection": "orders" }),
        );
        let given = answers(json!({ "args": { "connection": "c-local", "database": "crm" } }));
        assert_json(&requested_source(&context, &given), &json!({ "connection": "c-local", "database": "crm" }));
        let gone = answers(json!({ "args": { "connection": "c-gone" } }));
        assert_json(&requested_source(&context, &gone), &json!({}));
    }

    #[test]
    fn answers_the_default_folder_and_the_folder_chosen() {
        let replies = [Reply::App(json!("D:\\backups"))];
        assert_eq!(default_folder_parse(&replies, &Json::Null).unwrap(), json!("D:\\backups"));
        assert_eq!(default_folder_parse(&[Reply::App(json!(null))], &Json::Null).unwrap(), json!(""));
        assert_eq!((FOLDER_DIALOG.parse)(&[Reply::App(json!(""))], &Json::Null).unwrap(), Json::Null);
        let context = context_of("task.edit", app_state_with(tasks_with(vec![], vec![], vec![])), 0.0);
        let request = |start: ReadStart| match start {
            ReadStart::Request(request) => to_json(&request),
            ReadStart::Outcome(_) => Json::Null,
        };
        assert_json(
            &request((FOLDER_DIALOG.request)(&context, &json!({ "mode": "folder" })).unwrap()),
            &json!({ "kind": "app", "action": "backup.choose-path", "args": { "mode": "folder" } }),
        );
        assert_json(
            &request((DEFAULT_FOLDER_READ.request)(&context, &Json::Null).unwrap()),
            &json!({ "kind": "app", "action": "task.default-folder", "args": null }),
        );
    }
}
