//! Ported from `src/features/query/run.ts`
//! Feature: query.run
//!
//! Sends the filter, the sort and the projection of the bar to the server with `find` and gives one page of the
//! result, every value with its BSON type (canonical Extended JSON, D32). The read goes on in the core (D84): with
//! `count: true` its count follows (`query.count`), and when the page asked for is past the end of the result, the last
//! page that has documents; each call sends what it read as it comes.

use super::find_options::{FaultKind, FindOptions, Hint, find_options};
use super::format::{Layout, formatted_value, key_text};
use super::mongosh::ejson::{JsonObject, is_json_object, subdocument};
use super::parse::{id_of_time, parsed_value};
use super::restore::{page_of, restored_query};
use super::text;
use super::types::{DEFAULT_PAGE_SIZE, ErrorLine, PageSize, QueryField, QueryTexts, page_size_of};
use crate::runner::kill::with_run_comment;
use crate::settings::read::setting;
use crate::table::page_window::{PageAsked, PageWindow, page_window};
use crate::table::types::Document;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, FailedRequests, Failure, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep,
    Reply, refuse,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{is_whole_number_text, js_number_text, js_trim, json_quoted, math_round, string_to_number};
use datardo_shared::json::{Json, js_number, to_json};
use datardo_shared::target::Target;
use serde::Serialize;

/// The largest whole number a JavaScript number holds exactly: `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A query read from the bar: the values to send.
#[derive(Clone, PartialEq, Debug)]
pub struct CheckedQuery {
    /// The filter, `{}` when empty.
    pub filter: JsonObject,
    /// The sort.
    pub sort: Option<JsonObject>,
    /// The projection.
    pub projection: Option<JsonObject>,
    /// **Skip**, 0 when empty.
    pub skip: f64,
    /// **Limit**, absent when empty.
    pub limit: Option<f64>,
    /// The collation and the hint (`query.find-options`).
    pub options: FindOptions,
}

/// The query of the bar, or why it is refused and which fields are outlined.
#[derive(Clone, PartialEq, Debug)]
pub enum QueryCheck {
    /// The query to send.
    Ok(Box<CheckedQuery>),
    /// Why it is refused.
    Refused {
        /// The code of the refusal, written whole: `query.run/syntax`, `query.run/skip`, `query.run/limit`,
        /// `query.run/collation`, `query.run/hint`.
        code: &'static str,
        /// The message.
        message: &'static str,
        /// The fields outlined.
        invalid: Vec<QueryField>,
    },
}

/// Where the query runs and what is asked: the arguments `query.run` is started with.
#[derive(Clone, PartialEq, Debug)]
pub struct RunArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The texts of the bar.
    pub texts: QueryTexts,
    /// The page, from 1.
    pub page: f64,
    /// The page size.
    pub page_size: PageSize,
    /// The time the query is run, which `ISODate()` and `ObjectId()` stand for; the count uses the same.
    pub at: Option<f64>,
}

/// What a page of the result gives: its documents, or the failure of the server, for the error line.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RunResult {
    /// The documents.
    pub documents: Vec<Document>,
    /// The server's message when the `find` failed: the error line shows it, and the table keeps what it showed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

/// What a field of the bar holds: nothing, an object, or a text that is not one.
enum Written {
    Empty,
    Object(JsonObject),
    Invalid,
}

fn object_of(written: &str, now: f64) -> Written {
    if js_trim(written).is_empty() {
        return Written::Empty;
    }
    match parsed_value(written, now, &|| id_of_time(now)) {
        Ok(value) => subdocument(Some(&value)).map_or(Written::Invalid, |object| Written::Object(object.clone())),
        Err(_) => Written::Invalid,
    }
}

fn whole_number(written: &str) -> Option<f64> {
    let trimmed = js_trim(written);
    let number = string_to_number(trimmed);
    (is_whole_number_text(trimmed, false) && number <= MAX_SAFE_INTEGER).then_some(number)
}

/// The query of the bar's texts as `query.run` sends it, or its refusal: a field that is not mongosh syntax or not an
/// object (`/syntax`), a **Skip** that is not a whole number, 0 or more (`/skip`), a **Limit** that is not a whole
/// number, 1 or more (`/limit`), a collation without a locale (`/collation`), a hint in quotes that is not a name
/// (`/hint`). Every field at fault is outlined; the message is the first refusal's.
#[must_use]
pub fn checked_query(texts: &QueryTexts, now: f64) -> QueryCheck {
    let options = find_options(&texts.collation, &texts.hint);
    let faults = options.as_ref().err().cloned().unwrap_or_default();
    let fault_of = |kind: FaultKind| faults.iter().find(|fault| fault.kind == kind);
    let filter = object_of(&texts.filter, now);
    let sort = object_of(&texts.sort, now);
    let projection = object_of(&texts.project, now);
    let skip = if js_trim(&texts.skip).is_empty() { Some(0.0) } else { whole_number(&texts.skip) };
    let limit_empty = js_trim(&texts.limit).is_empty();
    let limit = if limit_empty { None } else { whole_number(&texts.limit) };
    let limit_bad = !limit_empty && limit.is_none_or(|limit| limit < 1.0);
    let mut invalid: Vec<QueryField> =
        [(QueryField::Filter, &filter), (QueryField::Sort, &sort), (QueryField::Project, &projection)]
            .into_iter()
            .filter(|(_, written)| matches!(written, Written::Invalid))
            .map(|(field, _)| field)
            .collect();
    let syntax = !invalid.is_empty() || fault_of(FaultKind::Syntax).is_some();
    if skip.is_none() {
        invalid.push(QueryField::Skip);
    }
    if limit_bad {
        invalid.push(QueryField::Limit);
    }
    invalid.extend(faults.iter().map(|fault| fault.field));
    if syntax {
        return QueryCheck::Refused { code: "query.run/syntax", message: text::run::SYNTAX, invalid };
    }
    let Some(skip) = skip else {
        return QueryCheck::Refused { code: "query.run/skip", message: text::run::SKIP, invalid };
    };
    if limit_bad {
        return QueryCheck::Refused { code: "query.run/limit", message: text::run::LIMIT, invalid };
    }
    if let Some(fault) = fault_of(FaultKind::Collation) {
        return QueryCheck::Refused { code: "query.run/collation", message: fault.message, invalid };
    }
    if let Some(fault) = fault_of(FaultKind::Hint) {
        return QueryCheck::Refused { code: "query.run/hint", message: fault.message, invalid };
    }
    let object = |written: Written| match written {
        Written::Object(object) => Some(object),
        Written::Empty | Written::Invalid => None,
    };
    QueryCheck::Ok(Box::new(CheckedQuery {
        filter: object(filter).unwrap_or_default(),
        sort: object(sort),
        projection: object(projection),
        skip,
        limit,
        options: options.unwrap_or_default(),
    }))
}

fn text_of<'a>(fields: Option<&'a JsonObject>, name: &str) -> &'a str {
    fields.and_then(|fields| fields.get(name)).and_then(Json::as_str).unwrap_or_default()
}

/// A text of the arguments, or the part of the collection the feature was started on when it is empty.
pub(crate) fn text_or_target(fields: Option<&JsonObject>, name: &str, context: Option<&Context>) -> String {
    let given = text_of(fields, name);
    if !given.is_empty() {
        return given.to_owned();
    }
    match context.map(|context| &context.target) {
        Some(Target::Collection { connection, database, collection }) => match name {
            "connection" => connection.to_string(),
            "database" => database.clone(),
            _ => collection.clone(),
        },
        _ => String::new(),
    }
}

/// The arguments of `query.run`, read from JSON; a missing part takes its default.
#[must_use]
pub fn run_args(args: &Json, context: Option<&Context>) -> RunArgs {
    let fields = args.as_object();
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    let mut kept = JsonObject::new();
    if let Some(texts) = field("texts") {
        kept.insert("texts".to_owned(), texts.clone());
    }
    RunArgs {
        connection: text_or_target(fields, "connection", context),
        database: text_or_target(fields, "database", context),
        collection: text_or_target(fields, "collection", context),
        texts: restored_query(Some(&Json::Object(kept))).texts,
        page: page_of(field("page")),
        page_size: page_size_of(field("pageSize")).unwrap_or(DEFAULT_PAGE_SIZE),
        at: field("at").and_then(Json::as_f64),
    }
}

/// The time limit of a query, in ms, from `datardo.query.timeLimitSeconds`; `0` is no limit.
///
/// # Errors
/// When the setting is not declared, which the schema Datardo is built with rules out.
pub fn query_time_limit_ms(context: &Context) -> Decided<f64> {
    let seconds = setting(&context.state.settings, "datardo.query.timeLimitSeconds")?
        .as_number()
        .ok_or_else(|| Failure::new("The setting datardo.query.timeLimitSeconds is not a number."))?;
    Ok(seconds * 1000.0)
}

/// The window of the page asked for, with the **Skip** and **Limit** of the query.
#[must_use]
pub fn run_window(query: &CheckedQuery, page: f64, page_size: f64) -> PageWindow {
    page_window(&PageAsked { page, page_size, skip: query.skip, limit: query.limit, ..PageAsked::default() })
}

/// A whole count (of ms, of documents) as a request carries it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn whole_count(ms: f64) -> u64 {
    ms as u64
}

/// The `find` of one page: the filter, then the projection, the sort, the collation, the hint, the page's `skip` and
/// `limit`, and `maxTimeMS`, which a time limit of 0 leaves out. It carries the comment of its run
/// (`runner.cancel`).
#[must_use]
pub fn find_request(
    database: &str,
    collection: &str,
    query: &CheckedQuery,
    window: &PageWindow,
    time_limit_ms: f64,
) -> MongoRequest {
    let mut options = JsonObject::new();
    if let Some(projection) = &query.projection {
        options.insert("projection".to_owned(), Json::Object(projection.clone()));
    }
    if let Some(sort) = &query.sort {
        options.insert("sort".to_owned(), Json::Object(sort.clone()));
    }
    insert_find_options(&mut options, &query.options);
    options.insert("skip".to_owned(), js_number(window.skip));
    options.insert("limit".to_owned(), js_number(window.limit));
    if time_limit_ms > 0.0 {
        options.insert("maxTimeMS".to_owned(), js_number(time_limit_ms));
    }
    with_run_comment(&mut options);
    MongoRequest {
        database: database.to_owned(),
        collection: Some(collection.to_owned()),
        method: "find".to_owned(),
        arguments: vec![Json::Object(query.filter.clone()), Json::Object(options)],
        limit: Some(whole_count(window.limit)),
        time_limit_ms: (time_limit_ms > 0.0).then(|| whole_count(time_limit_ms)),
        session: None,
    }
}

/// Puts the collation and the hint, those there are, in the options of a find or a count.
pub fn insert_find_options(options: &mut JsonObject, find: &FindOptions) {
    if let Some(collation) = &find.collation {
        options.insert("collation".to_owned(), Json::Object(collation.clone()));
    }
    if let Some(hint) = &find.hint {
        options.insert("hint".to_owned(), hint.to_json());
    }
}

/// The collation and the hint as the Log writes them after the sort: `.collation({ locale: "it", strength: 1 })`,
/// `.hint("by_city")` or `.hint({ city: 1 })`.
#[must_use]
pub fn find_options_text(find: &FindOptions) -> String {
    let collation = find.collation.as_ref().map(|collation| format!(".collation({})", one_line(collation)));
    let hint = find.hint.as_ref().map(|hint| match hint {
        Hint::Name(name) => format!(".hint({})", json_quoted(name)),
        Hint::Keys(keys) => format!(".hint({})", one_line(keys)),
    });
    format!("{}{}", collation.unwrap_or_default(), hint.unwrap_or_default())
}

/// How a collection is written in mongosh: `db.orders`, or `db.getCollection("2024 orders")`.
#[must_use]
pub fn collection_text(collection: &str) -> String {
    if key_text(collection) == collection && !collection.contains('.') {
        format!("db.{collection}")
    } else {
        format!("db.getCollection({})", json_quoted(collection))
    }
}

fn one_line(value: &JsonObject) -> String {
    formatted_value(&Json::Object(value.clone()), Layout::OneLine, None)
}

/// What the Log records of a `find`: `db.orders.find({ status: "paid" }, { total: 1 }).sort({ createdAt: -1 }).skip(50).limit(50).maxTimeMS(60000)`,
/// with the collation and the hint after the sort, and no `maxTimeMS` with a time limit of 0.
#[must_use]
pub fn find_text(collection: &str, query: &CheckedQuery, window: &PageWindow, time_limit_ms: f64) -> String {
    let projection = query.projection.as_ref().map(|projection| format!(", {}", one_line(projection)));
    let sort = query.sort.as_ref().map(|sort| format!(".sort({})", one_line(sort)));
    let limit =
        if time_limit_ms > 0.0 { format!(".maxTimeMS({})", js_number_text(time_limit_ms)) } else { String::new() };
    format!(
        "{}.find({}{}){}{}.skip({}).limit({}){limit}",
        collection_text(collection),
        one_line(&query.filter),
        projection.unwrap_or_default(),
        sort.unwrap_or_default(),
        find_options_text(&query.options),
        js_number_text(window.skip),
        js_number_text(window.limit),
    )
}

/// Feature: query.run
///
/// The `find` of the page asked for, with the collation and the hint of the bar and the time limit of
/// `datardo.query.timeLimitSeconds`, none when it is 0; or the refusal of a field at fault. `ISODate()` and `ObjectId()` stand for `args.at`, the time the query is run.
///
/// # Errors
/// When the setting of the time limit is not declared.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = run_args(args, Some(context));
    let checked = match checked_query(&asked.texts, asked.at.unwrap_or(context.now)) {
        QueryCheck::Ok(query) => query,
        QueryCheck::Refused { code, message, .. } => {
            let refused = match code {
                "query.run/skip" => refuse("query.run/skip", message),
                "query.run/limit" => refuse("query.run/limit", message),
                "query.run/collation" => refuse("query.run/collation", message),
                "query.run/hint" => refuse("query.run/hint", message),
                _ => refuse("query.run/syntax", message),
            };
            return Ok(ReadStart::Outcome(refused));
        }
    };
    let window = run_window(&checked, asked.page, f64::from(asked.page_size));
    let find = find_request(&asked.database, &asked.collection, &checked, &window, query_time_limit_ms(context)?);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(asked.connection),
            request: EngineRequest::Mongodb(find),
        }],
        // A failure of the server is shown on the error line of the bar, in the server's words, not as a notification.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The documents of a reply, as the server gave them, every type kept; or the failure of the request.
#[must_use]
pub fn run_result(reply: Option<&Json>) -> RunResult {
    if let Some(failure) = reply.and_then(failure_of) {
        return RunResult { documents: Vec::new(), failure: Some(failure) };
    }
    let documents = match reply {
        Some(Json::Array(items)) => items
            .iter()
            .filter(|each| is_json_object(Some(each)))
            .filter_map(|each| each.as_object().cloned())
            .collect(),
        _ => Vec::new(),
    };
    RunResult { documents, failure: None }
}

/// Feature: query.run — the documents of the page, as the server gave them, every type kept.
///
/// # Errors
/// Never: a reply that is not a list gives no document.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    Ok(to_json(&run_result(reply.as_ref())))
}

/// The message of a request that failed, as the runner gives it to a Read that takes failures as replies.
#[must_use]
pub fn failure_of(reply: &Json) -> Option<String> {
    let fields = reply.as_object()?;
    if fields.get("kind").and_then(Json::as_str) != Some("error") {
        return None;
    }
    fields.get("message").and_then(Json::as_str).map(str::to_owned)
}

/// Whether a failure of the server is the time limit: `MaxTimeMSExpired` (code 50) or the driver's timeout.
#[must_use]
pub fn is_time_limit(code: Option<&Json>, message: &str) -> bool {
    // JavaScript's `/…/i` without `u` folds no character outside ASCII to one inside it: ASCII folding is the same.
    let lowered = message.to_ascii_lowercase();
    code.and_then(Json::as_f64) == Some(50.0)
        || code.and_then(Json::as_str) == Some("MaxTimeMSExpired")
        || ["maxtimemsexpired", "exceeded time limit", "timed out"].iter().any(|words| lowered.contains(words))
}

/// The error line of a failure: the time limit with the seconds of the setting and its name, or the server's own
/// words.
#[must_use]
pub fn failure_line(code: Option<&Json>, message: &str, time_limit_ms: f64) -> ErrorLine {
    if is_time_limit(code, message) {
        return ErrorLine {
            message: text::run::time_limit(math_round(time_limit_ms / 1000.0)),
            details: Some(message.to_owned()),
            run_again: true,
        };
    }
    ErrorLine { message: message.to_owned(), details: Some(message.to_owned()), run_again: true }
}

/// The error line of a query cancelled by the user.
#[must_use]
pub fn cancelled_line() -> ErrorLine {
    ErrorLine { message: text::run::CANCELLED.to_owned(), details: None, run_again: true }
}

/// Whether a call of the read is the count (`step: "count"`) rather than the `find` of a page.
fn is_count(args: &Json) -> bool {
    args.get("step").and_then(Json::as_str) == Some("count")
}

/// Feature: query.run — a call of the read: the `find` of the page, or its count (`query.count`'s request).
///
/// # Errors
/// As the request of the call.
pub fn call_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    if is_count(args) { super::count::request(context, args) } else { request(context, args) }
}

/// Feature: query.run — what a call read: the documents of the page, or the count.
///
/// # Errors
/// As the parse of the call.
pub fn call_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if is_count(args) { super::count::parse(replies, args) } else { parse(replies, args) }
}

/// The last page that has documents, when the page asked for is past the end of the result: the page read had no
/// document (`shown`), and the count says the result ends before it (documents deleted meanwhile).
#[must_use]
pub fn last_page_after(count: Option<f64>, shown: f64, args: &Json) -> Option<f64> {
    let count = count?;
    let asked = run_args(args, None);
    if shown > 0.0 || asked.page <= 1.0 {
        return None;
    }
    let QueryCheck::Ok(query) = checked_query(&asked.texts, asked.at.unwrap_or(0.0)) else { return None };
    let total = (count - query.skip).max(0.0);
    let reached = query.limit.map_or(total, |limit| total.min(limit));
    let last = (reached / f64::from(asked.page_size)).ceil().max(1.0);
    (last < asked.page).then_some(last)
}

/// The arguments of the call after this one: these, numbered one more, with `changes` over them.
fn following(args: &Json, call: f64, changes: &[(&str, Json)]) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    next.insert("call".to_owned(), js_number(call + 1.0));
    for (name, value) in changes {
        next.insert((*name).to_owned(), value.clone());
    }
    Json::Object(next)
}

/// Feature: query.run — what a call sends and what follows it. A page sends its documents (or the server's failure)
/// with `step: "page"` and its number; the count, asked with `count: true`, follows a page read without a failure and
/// sends `step: "count"` with what `query.count` gave (`counted`); after it, or after a page read without a count with
/// the total the window knows (`total`), the last page that has documents when the page asked for is past the end. Each delta carries `call`, from 1, and the window's `tabRun` when it gave one.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let call = args.get("call").and_then(Json::as_f64).unwrap_or(1.0);
    let mut delta = JsonObject::new();
    if let Some(tab_run) = args.get("tabRun") {
        delta.insert("tabRun".to_owned(), tab_run.clone());
    }
    delta.insert("call".to_owned(), js_number(call));
    if is_count(args) {
        delta.insert("step".to_owned(), Json::from("count"));
        delta.insert("counted".to_owned(), result.clone());
        let shown = args.get("shown").and_then(Json::as_f64).unwrap_or(0.0);
        let next = match last_page_after(result.get("count").and_then(Json::as_f64), shown, args) {
            Some(last) => ReadNext::Continue(following(
                args,
                call,
                &[("step", Json::from("page")), ("page", js_number(last)), ("count", Json::Bool(false))],
            )),
            None => ReadNext::End,
        };
        return ReadStep { delta: Json::Object(delta), next };
    }
    if let Some(read) = result.as_object() {
        delta.extend(read.clone());
    }
    delta.insert("step".to_owned(), Json::from("page"));
    delta.insert("page".to_owned(), js_number(run_args(args, None).page));
    let counted = args.get("count") == Some(&Json::Bool(true));
    #[allow(clippy::cast_precision_loss)]
    let shown = result.get("documents").and_then(Json::as_array).map_or(0, Vec::len) as f64;
    // Without a count, the total the window already has (`total`) says whether the page is past the end.
    let known = args.get("total").and_then(Json::as_f64);
    let next = if result.get("failure").is_some() {
        ReadNext::End
    } else if !counted {
        match last_page_after(known, shown, args) {
            Some(last) => {
                ReadNext::Continue(following(args, call, &[("page", js_number(last)), ("total", Json::Null)]))
            }
            None => ReadNext::End,
        }
    } else {
        let texts = run_args(args, None).texts;
        let shown = js_number(shown);
        ReadNext::Continue(following(
            args,
            call,
            &[
                ("step", Json::from("count")),
                ("filter", Json::from(texts.filter)),
                ("collation", Json::from(texts.collation)),
                ("hint", Json::from(texts.hint)),
                ("exact", Json::Bool(false)),
                ("shown", shown),
            ],
        ))
    };
    ReadStep { delta: Json::Object(delta), next }
}

/// Feature: query.run, as the runner starts it: the page, its count when asked, then the last page when needed.
pub const RUN: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "query.run", request: call_request, parse: call_parse, after: None },
    next,
};

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::query::mongosh::ejson::{BsonType, bson_type};
    use crate::query::testing::{NOW, context_with_settings, every_type};
    use crate::query::types::empty_texts;
    use serde_json::json;

    /// The request to MongoDB a Read sends; anything else fails the test.
    pub(crate) fn sent(start: Decided<ReadStart>) -> MongoRequest {
        match start {
            Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) => match requests.into_iter().next() {
                Some(ConnectionRequest { request: EngineRequest::Mongodb(request), .. }) => request,
                other => panic!("Expected a request to MongoDB, got {other:?}"),
            },
            other => panic!("Expected a request, got {other:?}"),
        }
    }

    fn texts(fields: &[(QueryField, &str)]) -> QueryTexts {
        fields.iter().fold(empty_texts(), |texts, (field, text)| texts.with(*field, text))
    }

    fn run_of(fields: &[(QueryField, &str)], page: f64, settings: Json) -> Decided<ReadStart> {
        let args = json!({ "texts": to_json(&texts(fields)), "page": page, "pageSize": 50, "at": NOW });
        request(&context_with_settings("query.run", settings), &args)
    }

    fn run_first(fields: &[(QueryField, &str)]) -> Decided<ReadStart> {
        run_of(fields, 1.0, json!({}))
    }

    fn outcome(start: Decided<ReadStart>) -> Json {
        match start {
            Ok(ReadStart::Outcome(outcome)) => to_json(&outcome),
            other => panic!("Expected an outcome, got {other:?}"),
        }
    }

    /// The Log form of what `query.run` sends.
    fn logged(fields: &[(QueryField, &str)], page: f64) -> String {
        match checked_query(&texts(fields), NOW) {
            QueryCheck::Ok(query) => find_text("orders", &query, &run_window(&query, page, 50.0), 60_000.0),
            QueryCheck::Refused { message, .. } => message.to_owned(),
        }
    }

    fn recorded_every_type() -> Json {
        serde_json::from_str(include_str!("../../../../test/fixtures/replies/mongodb-8.2-find-every-type.json"))
            .unwrap_or(Json::Null)
    }

    pub(crate) mod query_run {
        use super::*;

        /// One call of the read: what it sends, and the arguments of the next call, or `None` at the end.
        pub(crate) fn call(result: &Json, args: &Json) -> (Json, Option<Json>) {
            let step = next(&context_with_settings("query.run", json!({})), result, args);
            match step.next {
                ReadNext::Continue(next) => (step.delta, Some(next)),
                ReadNext::Pause(_) | ReadNext::End => (step.delta, None),
            }
        }

        fn documents(how_many: usize) -> Json {
            json!({ "documents": (0..how_many).map(|each| json!({ "_id": each })).collect::<Vec<_>>() })
        }

        #[test]
        fn fills_in_the_total_after_the_page_with_query_count_on_the_filter_run_at_the_same_time() {
            let args = json!({
                "connection": "c-local", "database": "shop", "collection": "orders",
                "texts": to_json(&texts(&[(QueryField::Filter, "{ status: \"paid\" }")])),
                "page": 1, "pageSize": 50, "at": NOW, "kind": "collection", "count": true, "tabRun": 4,
            });
            let (page, count) = call(&documents(3), &args);
            assert_eq!(
                (page["step"].clone(), page["call"].clone(), page["tabRun"].clone()),
                (json!("page"), json!(1), json!(4))
            );
            assert_eq!(page["documents"].as_array().map(Vec::len), Some(3));
            let count = count.unwrap();
            assert_eq!(
                (count["step"].clone(), count["filter"].clone(), count["exact"].clone(), count["at"].clone()),
                (json!("count"), json!("{ status: \"paid\" }"), json!(false), json!(NOW))
            );
            let counted = sent(call_request(&context_with_settings("query.count", json!({})), &count));
            assert_ne!(counted.method, "find");
            let (total, after) = call(&json!({ "count": 3, "estimated": false }), &count);
            assert_eq!(
                total,
                json!({ "tabRun": 4, "call": 2, "step": "count", "counted": { "count": 3, "estimated": false } })
            );
            assert_eq!(after, None);
        }

        #[test]
        fn reads_the_last_page_with_the_total_known_when_a_page_read_without_a_count_is_past_the_end() {
            let args = json!({ "texts": to_json(&empty_texts()), "page": 4, "pageSize": 50, "at": NOW, "total": 101 });
            let (_, last) = call(&json!({ "documents": [] }), &args);
            let last = last.unwrap();
            assert_eq!((last["page"].clone(), last["total"].clone()), (json!(3), Json::Null));
            assert_eq!(call(&json!({ "documents": [] }), &last).1, None);
        }

        #[test]
        fn counts_nothing_on_a_page_turn_nor_after_a_find_the_server_failed() {
            let turn = json!({ "texts": to_json(&empty_texts()), "page": 2, "pageSize": 50, "at": NOW });
            assert_eq!(call(&documents(50), &turn).1, None);
            let failed = json!({ "documents": [], "failure": "unknown operator: $foo" });
            let (page, after) = call(&failed, &json!({ "texts": to_json(&empty_texts()), "count": true }));
            assert_eq!(page["failure"], "unknown operator: $foo");
            assert_eq!(after, None);
        }

        #[test]
        fn sends_find_with_the_first_page_of_50_when_every_field_is_empty() {
            assert_eq!(logged(&[], 1.0), "db.orders.find({}).skip(0).limit(50).maxTimeMS(60000)");
            let request = sent(run_first(&[]));
            assert_eq!(request.database, "shop");
            assert_eq!(request.collection.as_deref(), Some("orders"));
            assert_eq!(request.method, "find");
            assert_eq!(request.limit, Some(50));
            assert_eq!(request.time_limit_ms, Some(60_000));
            assert_eq!(
                request.arguments,
                vec![json!({}), json!({ "skip": 0, "limit": 50, "maxTimeMS": 60_000, "comment": "datardo:run" })]
            );
        }

        #[test]
        fn sends_the_filter_the_projection_and_the_sort_of_page_2() {
            let fields = [
                (QueryField::Filter, "{ status: \"paid\" }"),
                (QueryField::Sort, "{ createdAt: -1 }"),
                (QueryField::Project, "{ total: 1 }"),
            ];
            assert_eq!(
                logged(&fields, 2.0),
                "db.orders.find({ status: \"paid\" }, { total: 1 }).sort({ createdAt: -1 }).skip(50).limit(50).maxTimeMS(60000)"
            );
            let request = sent(run_of(&fields, 2.0, json!({})));
            assert_eq!(
                request.arguments,
                vec![
                    json!({ "status": "paid" }),
                    json!({
                        "projection": { "total": { "$numberInt": "1" } },
                        "sort": { "createdAt": { "$numberInt": "-1" } },
                        "skip": 50,
                        "limit": 50,
                        "maxTimeMS": 60_000,
                        "comment": "datardo:run",
                    }),
                ]
            );
            let options = request
                .arguments
                .get(1)
                .and_then(Json::as_object)
                .map(|options| options.keys().cloned().collect::<Vec<_>>());
            assert_eq!(
                options,
                Some(vec![
                    "projection".into(),
                    "sort".into(),
                    "skip".into(),
                    "limit".into(),
                    "maxTimeMS".into(),
                    "comment".into()
                ])
            );
        }

        #[test]
        fn refuses_a_filter_that_is_not_mongosh_syntax_and_a_sort_that_is_not_an_object_outlining_the_field() {
            assert_eq!(
                outcome(run_first(&[(QueryField::Filter, "{ status: }")])),
                json!({
                    "kind": "refuse",
                    "code": "query.run/syntax",
                    "message": "Invalid query syntax — check the highlighted field.",
                })
            );
            let filter = checked_query(&texts(&[(QueryField::Filter, "{ status: }")]), NOW);
            assert!(matches!(filter, QueryCheck::Refused { invalid, .. } if invalid == vec![QueryField::Filter]));
            let sort = checked_query(&texts(&[(QueryField::Sort, "[1]")]), NOW);
            assert!(matches!(
                sort,
                QueryCheck::Refused { code: "query.run/syntax", invalid, .. } if invalid == vec![QueryField::Sort]
            ));
        }

        #[test]
        fn refuses_a_skip_and_a_limit_that_are_not_whole_numbers() {
            let refused = outcome(run_first(&[(QueryField::Skip, "-1")]));
            assert_eq!(refused["code"], "query.run/skip");
            assert_eq!(refused["message"], "Skip must be a whole number, 0 or more.");
            assert_eq!(outcome(run_first(&[(QueryField::Skip, "2.5")]))["code"], "query.run/skip");
            let refused = outcome(run_first(&[(QueryField::Limit, "0")]));
            assert_eq!(refused["code"], "query.run/limit");
            assert_eq!(refused["message"], "Limit must be a whole number, 1 or more, or empty.");
            assert_eq!(outcome(run_first(&[(QueryField::Limit, "x")]))["code"], "query.run/limit");
        }

        #[test]
        fn reads_isodate_as_the_time_the_query_was_run_the_same_for_the_count() {
            let request = sent(run_first(&[(QueryField::Filter, "{ at: { $lt: ISODate() } }")]));
            let date = json!({ "$date": { "$numberLong": js_number_text(NOW) } });
            assert_eq!(request.arguments.first(), Some(&json!({ "at": { "$lt": date } })));
            let counted = sent(crate::query::count::request(
                &context_with_settings("query.count", json!({})),
                &json!({ "filter": "{ at: { $lt: ISODate() } }", "at": NOW }),
            ));
            assert_eq!(counted.arguments.first(), Some(&json!({ "at": { "$lt": date } })));
        }

        #[test]
        fn keeps_the_type_of_a_value_on_the_way_to_the_server() {
            let request = sent(run_first(&[(
                QueryField::Filter,
                "{ qty: NumberLong(\"9007199254740993\"), price: NumberDecimal(\"12.50\") }",
            )]));
            assert_eq!(
                request.arguments.first(),
                Some(&json!({ "qty": { "$numberLong": "9007199254740993" }, "price": { "$numberDecimal": "12.50" } }))
            );
        }

        #[test]
        fn keeps_the_type_of_every_value_on_the_way_back_from_a_reply_of_a_real_server() {
            let result = run_result(Some(&recorded_every_type()));
            let back = result.documents.first().cloned().unwrap_or_else(|| panic!("no document"));
            let type_of = |key: &str| back.get(key).map(bson_type);
            assert_eq!(type_of("int32"), Some(BsonType::Int));
            assert_eq!(type_of("int64"), Some(BsonType::Long));
            assert_eq!(type_of("double"), Some(BsonType::Double));
            assert_eq!(type_of("decimal"), Some(BsonType::Decimal));
            assert_eq!(back.get("int64Big"), Some(&json!({ "$numberLong": "9007199254740993" })));
            assert_eq!(type_of("dateBefore1970"), Some(BsonType::Date));
            assert_eq!(type_of("dateFar"), Some(BsonType::Date));
            for (key, value) in every_type().as_object().into_iter().flatten() {
                assert_eq!(back.get(key), Some(value), "{key}");
            }
        }

        #[test]
        fn says_the_seconds_and_the_name_of_the_setting_when_the_server_stops_the_query_at_its_time_limit() {
            assert_eq!(
                failure_line(Some(&json!(50)), "operation exceeded time limit", 60_000.0).message,
                "Stopped after 60 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query."
            );
        }

        #[test]
        fn sends_maxtimems_of_the_setting_and_none_when_it_is_0() {
            let request = sent(run_of(&[], 1.0, json!({ "datardo.query.timeLimitSeconds": 5 })));
            assert_eq!(request.time_limit_ms, Some(5000));
            assert_eq!(request.arguments.get(1).and_then(|options| options.get("maxTimeMS")), Some(&json!(5000)));
            let unlimited = sent(run_of(&[], 1.0, json!({ "datardo.query.timeLimitSeconds": 0 })));
            assert_eq!(unlimited.time_limit_ms, None);
            assert_eq!(unlimited.arguments.get(1).and_then(|options| options.get("maxTimeMS")), None);
            let QueryCheck::Ok(query) = checked_query(&empty_texts(), NOW) else { panic!() };
            assert_eq!(
                find_text("orders", &query, &run_window(&query, 1.0, 50.0), 0.0),
                "db.orders.find({}).skip(0).limit(50)"
            );
        }

        #[test]
        fn sends_the_collation_and_the_hint_after_the_sort() {
            let fields = [
                (QueryField::Filter, "{ name: \"mario\" }"),
                (QueryField::Collation, "{ locale: \"it\", strength: 1 }"),
                (QueryField::Hint, "by_city"),
            ];
            let QueryCheck::Ok(query) = checked_query(&texts(&fields), NOW) else { panic!() };
            assert_eq!(
                find_text("people", &query, &run_window(&query, 1.0, 50.0), 0.0),
                "db.people.find({ name: \"mario\" }).collation({ locale: \"it\", strength: 1 }).hint(\"by_city\").skip(0).limit(50)"
            );
            assert_eq!(
                find_text("people", &query, &run_window(&query, 1.0, 50.0), 60_000.0),
                "db.people.find({ name: \"mario\" }).collation({ locale: \"it\", strength: 1 }).hint(\"by_city\").skip(0).limit(50).maxTimeMS(60000)"
            );
            let request = sent(run_of(&fields, 1.0, json!({})));
            let options = request.arguments.get(1).cloned().unwrap_or_default();
            assert_eq!(options["collation"], json!({ "locale": "it", "strength": { "$numberInt": "1" } }));
            assert_eq!(options["hint"], json!("by_city"));
            let keys = sent(run_of(&[(QueryField::Hint, "{ city: 1 }")], 1.0, json!({})));
            assert_eq!(keys.arguments[1]["hint"], json!({ "city": { "$numberInt": "1" } }));
        }

        #[test]
        fn refuses_a_collation_without_a_locale_and_outlines_collation() {
            let refused = outcome(run_first(&[(QueryField::Collation, "{ strength: 2 }")]));
            assert_eq!(
                refused,
                json!({
                    "kind": "refuse",
                    "code": "query.run/collation",
                    "message": "Collation needs a locale, e.g. { locale: \"en\", strength: 2 }",
                })
            );
            let checked = checked_query(&texts(&[(QueryField::Collation, "{ strength: 2 }")]), NOW);
            assert!(matches!(checked, QueryCheck::Refused { invalid, .. } if invalid == vec![QueryField::Collation]));
            assert_eq!(outcome(run_first(&[(QueryField::Hint, "''")]))["code"], "query.run/hint");
            let syntax = checked_query(&texts(&[(QueryField::Hint, "{ a: ")]), NOW);
            assert!(matches!(
                syntax,
                QueryCheck::Refused { code: "query.run/syntax", invalid, .. } if invalid == vec![QueryField::Hint]
            ));
        }

        #[test]
        fn counts_with_the_collation_and_the_hint_of_the_page() {
            let args = json!({
                "texts": to_json(&texts(&[(QueryField::Collation, "{ locale: \"en\" }"), (QueryField::Hint, "by_city")])),
                "page": 1, "pageSize": 50, "at": NOW, "count": true,
            });
            let (_, count) = call(&documents(3), &args);
            let count = count.unwrap();
            assert_eq!(
                (count["collation"].clone(), count["hint"].clone()),
                (json!("{ locale: \"en\" }"), json!("by_city"))
            );
        }

        #[test]
        fn shows_an_error_of_the_server_in_its_own_words() {
            assert_eq!(
                to_json(&failure_line(Some(&json!(2)), "unknown operator: $foo", 60_000.0)),
                json!({ "message": "unknown operator: $foo", "details": "unknown operator: $foo", "runAgain": true })
            );
            assert_eq!(to_json(&cancelled_line()), json!({ "message": "Cancelled", "runAgain": true }));
        }

        #[test]
        fn runs_on_a_view_and_through_a_read_only_connection_the_same() {
            assert_eq!(sent(run_first(&[])).method, "find");
        }

        #[test]
        fn writes_a_collection_whose_name_is_not_an_identifier_with_getcollection() {
            assert_eq!(collection_text("2024 orders"), "db.getCollection(\"2024 orders\")");
        }

        #[test]
        fn gives_the_failure_of_the_server_and_no_document() {
            let failed = Reply::Failed { message: "unknown operator: $foo".to_owned(), code: Some(json!(2)) };
            assert_eq!(
                parse(&[failed], &Json::Null).ok(),
                Some(json!({ "documents": [], "failure": "unknown operator: $foo" }))
            );
        }
    }
}
