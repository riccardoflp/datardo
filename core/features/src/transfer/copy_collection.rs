//! Ported from `src/features/transfer/copy-collection.ts`
//! Feature: transfer.copy-collection
//!
//! Copies the documents of a collection or view, optionally filtered, with its indexes and options, into a collection
//! of any database on any MongoDB connection. The documents are read with every value in its BSON type and inserted
//! batch by batch from a feed (`DocumentsFeed` of kind `query`), so that a copy of millions of documents is a plan of
//! a few steps.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use crate::task::types::nothing_to_do;
use crate::transfer::ask::destination::{Asked, Destination, DestinationAsk, ask_destination};
use crate::transfer::export::parse_query_text;
use crate::transfer::text::{copy_text as text, counted, destination_text};
use crate::transfer::types::{
    BatchKind, Fed, FedMethod, JsonDocument, Namespace, copied_options, create_collection_step, drop_step, fed_step,
    index_count, index_steps, insert_undo, is_plain_object,
};
use crate::tree::types::{arg, failure_of, is_object, number_of, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step,
    Undo, ask, need_read, refuse, run,
};
use datardo_shared::feed::{DocumentsFeed, FedWork};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, js_number, to_json};
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question, TextField};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How a copy writes into a collection that exists.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CopyMode {
    /// Insert the documents; those whose `_id` already exists are skipped.
    Append,
    /// Documents with the same `_id` are replaced, the others inserted.
    Replace,
    /// The collection is dropped and created again.
    Drop,
}

/// What the source is, read before the questions that depend on it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    /// `collection`, `view` or `timeseries`.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its options.
    pub options: JsonDocument,
    /// Its indexes.
    pub indexes: Vec<JsonDocument>,
    /// The documents of the destination, when it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_count: Option<Json>,
}

/// How long the count may take, in milliseconds (the card's `maxTimeMS: 60000`).
pub const COUNT_TIME_LIMIT_MS: u64 = 60_000;

/// The source's information of the answers, when it is one: a `type` and a list of `indexes`.
fn source_info(value: Option<&Json>) -> Option<SourceInfo> {
    let value = value.filter(|value| is_plain_object(value))?;
    let type_ = value.get("type")?.as_str()?.to_owned();
    let indexes = value.get("indexes")?.as_array()?;
    Some(SourceInfo {
        type_,
        options: value.get("options").and_then(Json::as_object).cloned().unwrap_or_default(),
        indexes: indexes.iter().filter_map(|index| index.as_object().cloned()).collect(),
        destination_count: value.get("destinationCount").cloned(),
    })
}

fn namespace_text(connection: &str, on: &Namespace) -> String {
    format!("{connection} › {}.{}", on.database, on.collection)
}

fn choice(value: &str, label: &str, description: Option<String>) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description, color: None, element: None }
}

fn question(title: String, question_text: Option<String>, field: Field) -> Outcome {
    ask(Question {
        title,
        text: question_text,
        button: destination_text::NEXT.to_owned(),
        fields: vec![field],
        element: None,
        about: None,
        key: None,
    })
}

/// The mode, when the destination exists: asked.
fn mode_of(
    answers: &Answers,
    destination: &Destination,
    info: &SourceInfo,
    title: &dyn Fn(&str) -> String,
) -> Result<Option<CopyMode>, Outcome> {
    let mode = match answers.get("mode").and_then(Json::as_str) {
        Some("append") => Some(CopyMode::Append),
        Some("replace") => Some(CopyMode::Replace),
        Some("drop") => Some(CopyMode::Drop),
        _ => None,
    };
    if !destination.exists {
        return Ok(None);
    }
    if mode.is_some() {
        return Ok(mode);
    }
    let count = group_thousands(info.destination_count.as_ref().and_then(Json::as_f64).unwrap_or(0.0));
    let on = &destination.namespace;
    let choices = vec![
        choice("append", text::MODES_APPEND_LABEL, Some(text::MODES_APPEND_DESCRIPTION.to_owned())),
        choice("replace", text::MODES_REPLACE_LABEL, Some(text::MODES_REPLACE_DESCRIPTION.to_owned())),
        choice("drop", text::MODES_DROP_LABEL, Some(text::modes_drop_description(&count, &on.collection))),
    ];
    let step = title(&text::exists_step(&on.collection, &destination.view.saved.name, &on.database));
    let field = Field::PickOne(PickOne { key: "mode".to_owned(), label: step.clone(), choices, default: None });
    Err(question(step, None, field))
}

/// A filter typed: its text, trimmed, and its value.
struct Filter {
    text: String,
    filter: Json,
}

/// The filter, parsed: asked once; asked again with the error while it does not parse.
fn filter_of(answers: &Answers, title: &dyn Fn(&str) -> String) -> Result<Filter, Outcome> {
    let ask_filter = |problem: Option<String>| {
        let step = title(text::FILTER_STEP);
        let field = Field::Text(TextField {
            key: "filter".to_owned(),
            label: step.clone(),
            default: None,
            placeholder: Some(text::FILTER_EXAMPLE.to_owned()),
            secret: None,
            selection: None,
            rules: None,
        });
        question(step, Some(problem.unwrap_or_else(|| text::FILTER_PROMPT.to_owned())), field)
    };
    let Some(typed) = answers.get("filter").and_then(Json::as_str) else {
        return Err(ask_filter(None));
    };
    if js_trim(typed).is_empty() {
        return Ok(Filter { text: String::new(), filter: json!({}) });
    }
    match parse_query_text(typed) {
        Ok(filter) => Ok(Filter { text: js_trim(typed).to_owned(), filter }),
        Err(failure) => Err(ask_filter(Some(failure.message))),
    }
}

/// What else is copied: the indexes, and for a new or recreated collection its options.
fn also_of(
    answers: &Answers,
    info: &SourceInfo,
    creates: bool,
    title: &dyn Fn(&str) -> String,
) -> Result<(bool, bool), Outcome> {
    let indexes = index_count(&info.indexes);
    let mut choices = Vec::new();
    if indexes > 0 {
        choices.push(choice("indexes", text::INDEXES, Some(text::indexes_besides(indexes as f64))));
    }
    if creates {
        choices.push(choice("options", text::OPTIONS, Some(text::OPTIONS_DESCRIPTION.to_owned())));
    }
    if info.type_ == "view" || choices.is_empty() {
        return Ok((false, false));
    }
    let Some(also) = answers.get("also").and_then(Json::as_array) else {
        let step = title(text::ALSO_STEP);
        let values = choices.iter().map(|choice| choice.value.clone()).collect();
        let field =
            Field::PickMany(PickMany { key: "also".to_owned(), label: step.clone(), choices, default: Some(values) });
        return Err(question(step, None, field));
    };
    let has = |value: &str| also.iter().any(|each| each.as_str() == Some(value));
    Ok((has("indexes") && indexes > 0, has("options") && creates))
}

/// How a copy is made, once everything is known.
struct How {
    mode: Option<CopyMode>,
    filter: Filter,
    indexes: bool,
    options: bool,
    info: SourceInfo,
    count: f64,
}

/// The steps: drop, create, the documents batch by batch, the indexes.
fn copy_steps(context: &Context, source: &Namespace, to: &Namespace, how: &How, destination: &str) -> Vec<Step> {
    let creates = matches!(how.mode, None | Some(CopyMode::Drop));
    let target = &context.target;
    let mut steps = Vec::new();
    if how.mode == Some(CopyMode::Drop) {
        steps.push(Step::Engine(drop_step(to, target)));
    }
    if creates {
        let options = if how.options { copied_options(Some(&how.info.options)) } else { JsonDocument::new() };
        steps.push(Step::Engine(create_collection_step(to, options, target)));
    }
    let feed = DocumentsFeed::Query {
        connection: source.connection.clone(),
        database: source.database.clone(),
        collection: source.collection.clone(),
        filter: how.filter.filter.clone(),
    };
    let fed = Fed {
        method: if how.mode == Some(CopyMode::Replace) { FedMethod::BulkWrite } else { FedMethod::InsertMany },
        options: json!({ "ordered": false }).as_object().cloned().unwrap_or_default(),
        from: format!("documents of {}", source.collection),
        feed,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let work = FedWork {
        title: text::progress_title(&format!("{}.{}", source.database, source.collection), destination),
        total: Some(how.count as u64),
        unit: Some("documents".to_owned()),
        before: None,
    };
    steps.push(Step::Engine(fed_step(to, fed, target, Some(work))));
    if how.indexes {
        steps.extend(index_steps(to, &how.info.indexes, target).into_iter().map(Step::Engine));
    }
    steps
}

/// The plan once everything is known.
fn copy_plan(context: &Context, source: &Namespace, source_name: &str, to: &Destination, how: &How) -> Decided<Plan> {
    let on = &to.namespace;
    let from = namespace_text(source_name, source);
    let destination = namespace_text(&to.view.saved.name, on);
    let verb = match how.mode {
        None => text::VERBS_NEW,
        Some(CopyMode::Append) => text::VERBS_APPEND,
        Some(CopyMode::Replace) => text::VERBS_REPLACE,
        Some(CopyMode::Drop) => text::VERBS_DROP,
    };
    let mut lines = vec![
        text::confirm(how.count, &from, &destination),
        text::destination_line(verb, &destination),
        if how.filter.text.is_empty() { text::ALL_DOCUMENTS.to_owned() } else { text::filter_line(&how.filter.text) },
    ];
    if how.indexes {
        lines.push(text::INDEXES_AFTER.to_owned());
    }
    if how.options {
        lines.push(text::WITH_OPTIONS.to_owned());
    }
    let title = if how.filter.text.is_empty() { text::undo_title(&from) } else { text::undo_title_filtered(&from) };
    let kind = if how.mode == Some(CopyMode::Replace) { BatchKind::Replaced } else { BatchKind::Inserted };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let undo = if how.mode == Some(CopyMode::Drop) {
        Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() }
    } else {
        insert_undo(context, &to.view, how.count as usize, on, &title, Some(kind))?
    };
    let steps = copy_steps(context, source, on, how, &destination);
    let danger = if how.mode == Some(CopyMode::Drop) {
        Danger::Destructive { text: lines.join("\n"), button: text::BUTTON.to_owned(), name: on.collection.clone() }
    } else {
        Danger::Confirm { text: lines.join("\n"), button: text::BUTTON.to_owned() }
    };
    Ok(Plan {
        title,
        steps,
        danger,
        touches: Some(counted(how.count, "document", None)),
        undo,
        publishes: false,
        after: vec![After::Refresh { connection: Some(on.connection.clone()) }],
    })
}

/// Feature: transfer.copy-collection — on a collection or view: the destination, the mode, the filter, what else.
///
/// # Errors
/// When a setting of the undo history is not declared, which the schema rules out.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Target::Collection { connection: on, database, collection } = &context.target else {
        return Ok(nothing_to_do(text::COMMAND.to_owned(), ""));
    };
    let Some(connection) = saved_connection(&context.state.connections, on) else {
        return Ok(nothing_to_do(text::COMMAND.to_owned(), ""));
    };
    let source = Namespace { connection: on.clone(), database: database.clone(), collection: collection.clone() };
    let namespace = format!("{}.{}", source.database, source.collection);
    let title = |step: &str| text::title(&namespace, step);
    let read_only = |name: &str| refuse("transfer.copy-collection/read-only", text::read_only(name));
    let not_connected = |message: &str| refuse("transfer.copy-collection/not-connected", message);
    let how = DestinationAsk {
        title: &title,
        where_: text::WHERE.to_owned(),
        collection_prompt: &text::collection_prompt,
        same_database_name: format!("{}_copy", source.collection),
        view_name: text::VIEW_NAME.to_owned(),
        refuse_source: Some(text::BEING_COPIED.to_owned()),
        read_only: &read_only,
        not_connected: &not_connected,
    };
    let destination = match ask_destination(context, &source, &how, answers) {
        Asked::Outcome(outcome) => return Ok(outcome),
        Asked::Destination(destination) => destination,
    };
    let Some(info) = source_info(answers.get("source")) else {
        let to = if destination.exists { to_json(&destination.namespace) } else { Json::Null };
        let args = json!({
            "connection": source.connection,
            "database": source.database,
            "collection": source.collection,
            "destination": to,
        });
        return Ok(need_read("source", "transfer.copy-collection:read", args));
    };
    let mode = match mode_of(answers, &destination, &info, &title) {
        Ok(mode) => mode,
        Err(outcome) => return Ok(outcome),
    };
    let filter = match filter_of(answers, &title) {
        Ok(filter) => filter,
        Err(outcome) => return Ok(outcome),
    };
    let (indexes, options) = match also_of(answers, &info, matches!(mode, None | Some(CopyMode::Drop)), &title) {
        Ok(also) => also,
        Err(outcome) => return Ok(outcome),
    };
    let Some(count) = answers.get("count").and_then(number_of) else {
        let args = json!({
            "connection": source.connection,
            "database": source.database,
            "collection": source.collection,
            "filter": filter.filter,
            "view": info.type_ == "view",
        });
        return Ok(need_read("count", "transfer.copy-collection:count", args));
    };
    let how = How { mode, filter, indexes, options, info, count };
    Ok(run(copy_plan(context, &source, &connection.saved.name, &destination, &how)?))
}

fn on_collection(on: &Namespace, method: &str, arguments: Vec<Json>, limit: Option<u64>) -> MongoRequest {
    MongoRequest {
        database: on.database.clone(),
        collection: Some(on.collection.clone()),
        method: method.to_owned(),
        arguments,
        limit,
        time_limit_ms: Some(COUNT_TIME_LIMIT_MS),
        session: None,
    }
}

/// `db.getCollectionInfos({ name: "<collection>" })`.
fn list_request(on: &Namespace) -> MongoRequest {
    MongoRequest {
        database: on.database.clone(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![json!({ "name": on.collection }), json!({})],
        limit: None,
        time_limit_ms: Some(COUNT_TIME_LIMIT_MS),
        session: None,
    }
}

fn namespace_arg(args: &Json, name: Option<&str>) -> Namespace {
    let of = match name {
        None => args.clone(),
        Some(name) => arg(args, name).cloned().unwrap_or(Json::Null),
    };
    Namespace {
        connection: ConnectionId::from(text_arg(&of, "connection", "").as_str()),
        database: text_arg(&of, "database", ""),
        collection: text_arg(&of, "collection", ""),
    }
}

fn checked(reply: Option<&Json>) -> Result<Option<&Json>, Failure> {
    match reply.and_then(failure_of) {
        Some(failure) => Err(Failure::new(failure)),
        None => Ok(reply),
    }
}

fn engine(connection: &ConnectionId, request: MongoRequest) -> ConnectionRequest {
    ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(request) }
}

fn source_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let source = namespace_arg(args, None);
    let mut requests = vec![
        engine(&source.connection, list_request(&source)),
        engine(&source.connection, on_collection(&source, "listIndexes", Vec::new(), Some(1000))),
    ];
    if arg(args, "destination").is_some_and(is_object) {
        let to = namespace_arg(args, Some("destination"));
        requests.push(engine(&to.connection, on_collection(&to, "estimatedDocumentCount", Vec::new(), None)));
    }
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn source_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    let entries = checked(replies.first())?;
    let entry = entries.and_then(Json::as_array).and_then(|entries| entries.first());
    let entry = entry.filter(|entry| is_object(entry));
    let type_ = entry.and_then(|entry| entry.get("type")).and_then(Json::as_str).unwrap_or("collection").to_owned();
    let options = entry
        .and_then(|entry| entry.get("options"))
        .filter(|options| is_plain_object(options))
        .and_then(Json::as_object)
        .cloned()
        .unwrap_or_default();
    let specs = if type_ == "view" { None } else { checked(replies.get(1))? };
    let indexes = specs
        .and_then(Json::as_array)
        .map(|specs| specs.iter().filter_map(|spec| spec.as_object().cloned()).collect())
        .unwrap_or_default();
    let destination_count = replies.get(2).map(|count| js_number(number_of(count).unwrap_or(0.0)));
    Ok(to_json(&SourceInfo { type_, options, indexes, destination_count }))
}

/// `transfer.copy-collection:read` (`sourceRead`): the source's type and options, its indexes, and the destination's
/// count.
pub const SOURCE_READ: ReadFeature =
    ReadFeature { id: "transfer.copy-collection:read", request: source_request, parse: source_parse, after: None };

fn count_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let source = namespace_arg(args, None);
    let filter = arg(args, "filter").cloned().unwrap_or_else(|| json!({}));
    let all = is_object(&filter)
        && filter.as_object().is_some_and(serde_json::Map::is_empty)
        && arg(args, "view") != Some(&Json::Bool(true));
    let request = if all {
        on_collection(&source, "estimatedDocumentCount", Vec::new(), None)
    } else {
        let limit = json!({ "maxTimeMS": { "$numberInt": COUNT_TIME_LIMIT_MS.to_string() } });
        on_collection(&source, "countDocuments", vec![filter, limit], None)
    };
    let requests = vec![engine(&source.connection, request)];
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn count_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    Ok(js_number(checked(reply.as_ref())?.and_then(number_of).unwrap_or(0.0)))
}

/// `transfer.copy-collection:count` (`countRead`): `countDocuments(<filter>)` with a filter or on a view, else the
/// estimate.
pub const COUNT_READ: ReadFeature =
    ReadFeature { id: "transfer.copy-collection:count", request: count_request, parse: count_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::transfer::testing::{
        context_on, local, mongo_of, next, orders_on, plan_of, production, staging, state_with,
    };
    use datardo_shared::feed::fed_step as fed_of;
    use datardo_shared::state::AppState;

    fn source() -> Json {
        json!({
            "type": "collection",
            "options": {
                "capped": true,
                "size": { "$numberInt": "4096" },
                "validator": { "qty": { "$gt": { "$numberInt": "0" } } },
                "comment": "x",
            },
            "indexes": [
                { "v": { "$numberInt": "2" }, "key": { "_id": { "$numberInt": "1" } }, "name": "_id_" },
                { "v": { "$numberInt": "2" }, "key": { "at": { "$numberInt": "1" } }, "name": "at_1", "ns": "shop.orders" },
            ],
        })
    }

    fn to_staging() -> Json {
        json!({
            "destination-connection": "c-staging",
            "destination-databases": [{ "name": "admin" }, { "name": "shop" }, { "name": "crm" }],
            "database": "shop",
            "destination-collections": { "buckets": [], "entries": [{ "name": "recent", "kind": "view", "system": false }] },
            "collection": "orders",
            "source": source(),
        })
    }

    /// The answers to staging, changed: a `null` removes an answer, as `undefined` did.
    fn with(more: Json) -> Answers {
        let mut answers = to_staging().as_object().cloned().unwrap();
        for (key, value) in more.as_object().cloned().unwrap() {
            if value.is_null() {
                answers.remove(&key);
            } else {
                answers.insert(key, value);
            }
        }
        answers
    }

    fn all_state() -> AppState {
        state_with(&[local(), production(), staging()], &[])
    }

    fn copying(answers: &Answers) -> Outcome {
        plan(&context_on(orders_on(&local()), "transfer.copy-collection", all_state()), answers).unwrap()
    }

    fn first_field(outcome: &Outcome) -> Json {
        let Outcome::Ask { question } = outcome else { panic!("Expected a question, got {outcome:?}") };
        to_json(&question.fields[0])
    }

    fn existing() -> Json {
        json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "collection", "system": false }] })
    }

    fn danger_text(plan: &Plan) -> String {
        match &plan.danger {
            Danger::Confirm { text, .. } | Danger::Destructive { text, .. } => text.clone(),
            Danger::None => String::new(),
        }
    }

    mod transfer_copy_collection {
        use super::*;

        #[test]
        fn offers_the_source_connection_first_marked_and_read_only_ones_marked() {
            let Outcome::Ask { question } = copying(&Answers::new()) else { panic!("Expected a question") };
            assert_eq!(question.title, "Copy shop.orders: destination connection");
            assert_eq!(question.text.as_deref(), Some("Where the copy goes"));
            let field = to_json(&question.fields[0]);
            assert_eq!(field["key"], "destination-connection");
            assert_eq!(
                field["choices"],
                json!([
                    { "value": "c-local", "label": "Local", "description": "same connection" },
                    { "value": "c-prod", "label": "Production", "description": "read-only" },
                    { "value": "c-staging", "label": "Staging" },
                ])
            );
        }

        #[test]
        fn refuses_a_destination_that_is_not_connected_with_its_error() {
            let offline = state_with(&[local(), production(), staging()], &["c-staging"]);
            let context = context_on(orders_on(&local()), "transfer.copy-collection", offline);
            let answers = json!({ "destination-connection": "c-staging" }).as_object().cloned().unwrap();
            assert_eq!(
                to_json(&plan(&context, &answers).unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "transfer.copy-collection/not-connected",
                    "message": "Could not connect to Staging: not connected",
                })
            );
        }

        #[test]
        fn refuses_a_read_only_destination_and_asks_nothing_more() {
            let answers = json!({ "destination-connection": "c-prod" }).as_object().cloned().unwrap();
            assert_eq!(
                to_json(&copying(&answers)),
                json!({
                    "kind": "refuse",
                    "code": "transfer.copy-collection/read-only",
                    "message": "The connection Production is read-only: it can't receive a copy.",
                })
            );
        }

        #[test]
        fn offers_the_source_database_first_not_admin_local_and_config_and_new_database() {
            let field = first_field(&copying(&with(json!({ "database": null }))));
            assert_eq!(field["key"], "database");
            let values: Vec<&Json> = field["choices"].as_array().unwrap().iter().map(|each| &each["value"]).collect();
            assert_eq!(values, [&json!("shop"), &json!("crm"), &json!("$new")]);
            assert_eq!(field["choices"][2]["label"], "New database…");
            let named = first_field(&copying(&with(json!({ "database": "$new" }))));
            assert_eq!(named["key"], "new-database");
            assert_eq!(
                named["rules"],
                json!([
                    { "kind": "not-empty", "message": "Enter a database name" },
                    { "kind": "not-one-of", "values": ["shop", "crm"], "message": "This database already exists" },
                ])
            );
        }

        #[test]
        fn proposes_collection_copy_in_the_same_database_and_refuses_the_source_and_a_view() {
            let same = first_field(&copying(&with(json!({ "destination-connection": "c-local", "collection": null }))));
            assert_eq!(same["key"], "collection");
            assert_eq!(same["default"], "orders_copy");
            assert_eq!(same["rules"][0]["kind"], "not-empty");
            assert_eq!(
                same["rules"][1],
                json!({ "kind": "not-one-of", "values": ["orders"], "message": "That is the collection being copied" })
            );
            assert_eq!(
                same["rules"][2],
                json!({ "kind": "not-one-of", "values": ["recent"], "message": "A view has this name" })
            );
            let elsewhere = first_field(&copying(&with(json!({ "collection": null }))));
            assert_eq!(elsewhere["default"], "orders");
        }

        #[test]
        fn asks_how_to_write_into_an_existing_collection_with_its_count() {
            let mut counted_source = source();
            counted_source["destinationCount"] = json!(1200);
            let field = first_field(&copying(&with(json!({
                "destination-collections": existing(),
                "source": counted_source,
            }))));
            assert_eq!(field["key"], "mode");
            assert_eq!(field["choices"][0]["value"], "append");
            assert_eq!(field["choices"][0]["label"], "Append");
            assert_eq!(field["choices"][1]["value"], "replace");
            assert_eq!(field["choices"][1]["label"], "Replace matching");
            assert_eq!(field["choices"][2]["value"], "drop");
            assert_eq!(
                field["choices"][2]["description"],
                "the 1,200 documents and indexes of orders are deleted first"
            );
        }

        #[test]
        fn copies_into_a_new_collection_create_with_the_options_the_documents_fed_by_the_query_then_the_indexes() {
            let copy =
                plan_of(Ok(copying(&with(json!({ "filter": "", "also": ["indexes", "options"], "count": 2500 })))));
            let texts: Vec<&str> = copy.steps.iter().map(Step::text).collect();
            assert_eq!(
                texts,
                [
                    "db.createCollection(\"orders\", { capped: true, size: 4096, validator: { qty: { $gt: 0 } } })",
                    "db.orders.insertMany([<documents of orders>], { ordered: false })",
                    "db.orders.createIndexes([{ key: { at: 1 }, name: \"at_1\" }])",
                ]
            );
            let (engine_step, fed) = fed_of(&copy.steps[1]).unwrap();
            assert_eq!(engine_step.connection.as_str(), "c-staging");
            assert_eq!(
                to_json(&fed.feed),
                json!({ "kind": "query", "connection": "c-local", "database": "shop", "collection": "orders", "filter": {} })
            );
            assert_eq!(to_json(&fed.batches), json!({ "documents": 1000 }));
            let text = [
                "Copy 2,500 documents of Local › shop.orders to Staging › shop.orders?",
                "Destination: into the new collection Staging › shop.orders.",
                "All documents.",
                "Indexes are created after the documents.",
                "The collection is created with the options of the source.",
            ]
            .join("\n");
            assert_eq!(to_json(&copy.danger), json!({ "kind": "confirm", "text": text, "button": "Copy" }));
            assert!(!copy.publishes);
            assert_eq!(to_json(&copy.after), json!([{ "kind": "refresh", "connection": "c-staging" }]));
        }

        #[test]
        fn drops_and_recreates_destructive_the_destination_collection_typed_not_undone() {
            let copy = plan_of(Ok(copying(&with(json!({
                "destination-collections": existing(),
                "mode": "drop",
                "filter": "",
                "also": ["options"],
                "count": 3,
            })))));
            assert_eq!(copy.steps[0].text(), "db.orders.drop()");
            let danger = to_json(&copy.danger);
            assert_eq!((danger["kind"].clone(), danger["name"].clone()), (json!("destructive"), json!("orders")));
            assert_eq!(danger["button"], "Copy");
            assert_eq!(to_json(&copy.undo), json!({ "cannot": "Dropping the destination can't be undone." }));
        }

        #[test]
        fn replaces_matching_documents_with_bulk_write_and_keeps_the_replaced_ones_for_the_undo() {
            let copy = plan_of(Ok(copying(&with(json!({
                "destination-collections": existing(),
                "mode": "replace",
                "filter": "",
                "also": [],
                "count": 3,
            })))));
            assert_eq!(mongo_of(copy.steps.first()).method, "bulkWrite");
            assert_eq!(
                to_json(&copy.undo),
                json!({ "keeps": {
                    "kind": "replaced",
                    "connection": "c-staging",
                    "database": "shop",
                    "collection": "orders",
                    "title": "Copy Local › shop.orders",
                } })
            );
        }

        #[test]
        fn copies_only_the_documents_matching_the_filter_and_says_it() {
            let copy =
                plan_of(Ok(copying(&with(json!({ "filter": "{ status: \"active\" }", "also": [], "count": 2 })))));
            let (_, fed) = fed_of(&copy.steps[1]).unwrap();
            assert_eq!(to_json(&fed.feed)["filter"], json!({ "status": "active" }));
            assert!(danger_text(&copy).contains("Filter: { status: \"active\" }"));
            assert_eq!(copy.title, "Copy filtered Local › shop.orders");
        }

        #[test]
        fn asks_the_filter_again_with_the_error_while_it_does_not_parse() {
            let Outcome::Ask { question } = copying(&with(json!({ "filter": "{ status: " }))) else {
                panic!("Expected a question");
            };
            assert_eq!(to_json(&question.fields[0])["key"], "filter");
            assert_ne!(
                question.text.as_deref(),
                Some("Only the documents matching this filter are copied; leave empty for all")
            );
        }

        #[test]
        fn copies_a_view_as_a_collection_offering_neither_indexes_nor_options() {
            let view = json!({ "type": "view", "options": { "viewOn": "x", "pipeline": [] }, "indexes": [] });
            let answers = with(json!({ "source": view, "filter": "" }));
            assert_eq!(
                to_json(&copying(&answers)),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "count",
                        "read": "transfer.copy-collection:count",
                        "args": { "connection": "c-local", "database": "shop", "collection": "orders", "filter": {}, "view": true },
                    },
                })
            );
            let mut counted = answers;
            counted.insert("count".to_owned(), json!(5));
            assert_eq!(next(&copying(&counted)), "run");
        }

        #[test]
        fn counts_with_count_documents_with_a_filter_or_on_a_view_the_estimate_otherwise() {
            let counted = |more: Json| {
                let mut args = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
                for (key, value) in more.as_object().cloned().unwrap() {
                    args[key] = value;
                }
                let context = context_on(orders_on(&local()), "x", all_state());
                let Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) =
                    (COUNT_READ.request)(&context, &args)
                else {
                    panic!("Expected an engine request");
                };
                to_json(&requests[0].request)
            };
            assert_eq!(counted(json!({ "filter": {}, "view": false }))["method"], "estimatedDocumentCount");
            let filtered = counted(json!({ "filter": { "a": 1 }, "view": false }));
            assert_eq!(filtered["method"], "countDocuments");
            assert_eq!(filtered["arguments"], json!([{ "a": 1 }, { "maxTimeMS": { "$numberInt": "60000" } }]));
            assert_eq!(counted(json!({ "filter": {}, "view": true }))["method"], "countDocuments");
            let parsed = (COUNT_READ.parse)(&[Reply::Mongo(json!({ "$numberLong": "2500" }))], &Json::Null).unwrap();
            assert_eq!(parsed, json!(2500));
        }

        #[test]
        fn reads_the_source_options_and_indexes_and_the_destination_count() {
            let replies = [
                Reply::Mongo(json!([{ "name": "orders", "type": "collection", "options": { "capped": true } }])),
                Reply::Mongo(json!([{ "name": "_id_" }])),
                Reply::Mongo(json!(7)),
            ];
            assert_eq!(
                (SOURCE_READ.parse)(&replies, &Json::Null).unwrap(),
                json!({
                    "type": "collection",
                    "options": { "capped": true },
                    "indexes": [{ "name": "_id_" }],
                    "destinationCount": 7,
                })
            );
        }

        #[test]
        fn reads_the_destination_before_asking_it_step_by_step() {
            let answers = json!({ "destination-connection": "c-staging" }).as_object().cloned().unwrap();
            assert_eq!(next(&copying(&answers)), "read:destination-databases");
            assert_eq!(
                next(&copying(&with(json!({ "destination-collections": null })))),
                "read:destination-collections"
            );
            assert_eq!(next(&copying(&with(json!({ "source": null })))), "read:source");
            assert_eq!(next(&copying(&with(json!({})))), "filter");
            assert_eq!(next(&copying(&with(json!({ "filter": "" })))), "also");
        }
    }
}
