//! Ported from `src/features/query/count.ts`
//! Feature: query.count
//!
//! Says how many documents the query matches, so that the paging and the status line can show *1–50 of 1,204*: the
//! count the collection keeps of itself for an empty filter on a collection, an exact count otherwise or on a click.
//! An exact count goes with the collation and the hint of the query (`query.find-options`); the estimate does not,
//! since they change neither which documents an empty filter matches nor how many.

use super::find_options::FindOptions;
use super::format::{Layout, formatted_value};
use super::mongosh::ejson::{JsonObject, number_of};
use super::run::{
    QueryCheck, checked_query, collection_text, failure_of, insert_find_options, query_time_limit_ms, text_or_target,
    whole_count,
};
use super::types::{QueryField, empty_texts};
use crate::runner::kill::with_run_comment;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// How long a count started with a query may take, in ms (Mongoster's 10 seconds).
pub const COUNT_TIME_LIMIT_MS: f64 = 10_000.0;

/// What the query runs on: a collection keeps a count of itself, a view and a time series collection do not.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CountedKind {
    Collection,
    View,
    Timeseries,
}

/// The arguments `query.count` is started with.
#[derive(Clone, PartialEq, Debug)]
pub struct CountArgs {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The text of **Filter** as `query.run` read it.
    pub filter: String,
    /// The texts of **Collation** and **Hint** as `query.run` read them.
    pub collation: String,
    /// The text of **Hint**.
    pub hint: String,
    /// The time the query was run, which `ISODate()` stands for.
    pub at: f64,
    /// What the query runs on.
    pub kind: CountedKind,
    /// A count asked for with a click: exact, with the time limit of `query.run`.
    pub exact: bool,
}

/// A total: how many documents, and whether it is the estimate a collection keeps of itself; or why it is not known.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Count {
    /// The total.
    Total {
        /// How many documents.
        #[serde(serialize_with = "serialize_js_number")]
        count: f64,
        /// Whether it is the estimate a collection keeps of itself.
        estimated: bool,
    },
    /// The server's message.
    Failed {
        /// The message.
        failure: String,
    },
}

/// The arguments of `query.count`, read from JSON.
#[must_use]
pub fn count_args(args: &Json, context: Option<&Context>) -> CountArgs {
    let fields = args.as_object();
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    CountArgs {
        connection: text_or_target(fields, "connection", context),
        database: text_or_target(fields, "database", context),
        collection: text_or_target(fields, "collection", context),
        filter: field("filter").and_then(Json::as_str).unwrap_or_default().to_owned(),
        collation: field("collation").and_then(Json::as_str).unwrap_or_default().to_owned(),
        hint: field("hint").and_then(Json::as_str).unwrap_or_default().to_owned(),
        at: field("at").and_then(Json::as_f64).unwrap_or_else(|| context.map_or(0.0, |context| context.now)),
        kind: match field("kind").and_then(Json::as_str) {
            Some("view") => CountedKind::View,
            Some("timeseries") => CountedKind::Timeseries,
            _ => CountedKind::Collection,
        },
        exact: field("exact") == Some(&Json::Bool(true)),
    }
}

/// Whether the count is the estimate a collection keeps of itself: an empty filter on a collection, not on a click.
#[must_use]
pub fn is_estimate(asked: &CountArgs, filter: &JsonObject) -> bool {
    filter.is_empty() && asked.kind == CountedKind::Collection && !asked.exact
}

/// The request of a count: `estimatedDocumentCount` for an empty filter on a collection, `countDocuments` otherwise,
/// with the collation and the hint of the query. A count beside a page has 10 seconds; one asked for with a click the
/// time limit of the query, none when it is 0. It carries the comment of its run (`runner.cancel`).
#[must_use]
pub fn count_request(asked: &CountArgs, filter: &JsonObject, find: &FindOptions, query_limit_ms: f64) -> MongoRequest {
    let time_limit_ms = if asked.exact { query_limit_ms } else { COUNT_TIME_LIMIT_MS };
    let estimate = is_estimate(asked, filter);
    let mut options = JsonObject::new();
    if !estimate {
        insert_find_options(&mut options, find);
    }
    if time_limit_ms > 0.0 {
        options.insert("maxTimeMS".to_owned(), js_number(time_limit_ms));
    }
    with_run_comment(&mut options);
    let (method, arguments) = if estimate {
        ("estimatedDocumentCount", vec![Json::Object(options)])
    } else {
        ("countDocuments", vec![Json::Object(filter.clone()), Json::Object(options)])
    };
    MongoRequest {
        database: asked.database.clone(),
        collection: Some(asked.collection.clone()),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: (time_limit_ms > 0.0).then(|| whole_count(time_limit_ms)),
        session: None,
    }
}

/// What the Log records of a count: `db.orders.countDocuments({ status: "paid" }, { maxTimeMS: 10000 })`, without the
/// comment of its run.
#[must_use]
pub fn count_text(request: &MongoRequest) -> String {
    let last = request.arguments.len().saturating_sub(1);
    let arguments: Vec<String> = request
        .arguments
        .iter()
        .enumerate()
        .filter_map(|(index, each)| {
            let mut shown = each.clone();
            if index == last
                && let Some(options) = shown.as_object_mut()
            {
                options.remove("comment");
                // Options left with nothing are not written: `countDocuments({})`.
                if options.is_empty() && index > 0 {
                    return None;
                }
            }
            Some(formatted_value(&shown, Layout::OneLine, None))
        })
        .collect();
    format!(
        "{}.{}({})",
        collection_text(request.collection.as_deref().unwrap_or_default()),
        request.method,
        arguments.join(", ")
    )
}

/// The filter, the collation and the hint of the arguments, as `query.run` read them.
fn checked_filter(asked: &CountArgs) -> Option<(JsonObject, FindOptions)> {
    let texts = empty_texts()
        .with(QueryField::Filter, &asked.filter)
        .with(QueryField::Collation, &asked.collation)
        .with(QueryField::Hint, &asked.hint);
    match checked_query(&texts, asked.at) {
        QueryCheck::Ok(query) => Some((query.filter, query.options)),
        QueryCheck::Refused { .. } => None,
    }
}

/// Feature: query.count
///
/// The count of the filter last run: the estimate of the collection for an empty filter on a collection, the exact
/// `countDocuments` with any filter, on a view or a time series collection, or on a click with the query's time limit.
///
/// # Errors
/// When the filter is not one `query.run` has read, and when the setting of the time limit is not declared.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = count_args(args, Some(context));
    let Some((filter, find)) = checked_filter(&asked) else {
        return Err(Failure::new("query.count is started only with a filter query.run has read."));
    };
    let count = count_request(&asked, &filter, &find, query_time_limit_ms(context)?);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(asked.connection),
            request: EngineRequest::Mongodb(count),
        }],
        // A count that fails shows the total as `?`, with no message: the documents stay.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The total of a reply, and whether it is an estimate.
///
/// # Errors
/// When the server answered with something that is not a number.
pub fn count_of(reply: Option<&Json>, args: &Json) -> Decided<Count> {
    if let Some(failure) = reply.and_then(failure_of) {
        return Ok(Count::Failed { failure });
    }
    let count = number_of(reply);
    let asked = count_args(args, None);
    let estimated = checked_filter(&asked).is_some_and(|(filter, _)| is_estimate(&asked, &filter));
    let Some(count) = count else {
        return Err(Failure::new("The server answered the count with something that is not a number."));
    };
    Ok(Count::Total { count, estimated })
}

/// Feature: query.count — the total of the reply, and whether it is an estimate.
///
/// # Errors
/// When the server answered with something that is not a number.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    Ok(to_json(&count_of(reply.as_ref(), args)?))
}

/// A count as the paging writes it: `1,204`. It puts a comma where `/\B(?=(\d{3})+(?!\d))/g` matches in the text of
/// the number, as the TypeScript does.
#[must_use]
pub fn count_written(count: f64) -> String {
    let written: Vec<char> = js_number_text(count).chars().collect();
    let is_word = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let mut result = String::new();
    for (index, character) in written.iter().enumerate() {
        if index > 0 && written.get(index - 1).is_some_and(|before| is_word(*before)) && is_word(*character) {
            let digits =
                written.get(index..).unwrap_or_default().iter().take_while(|each| each.is_ascii_digit()).count();
            if digits > 0 && digits % 3 == 0 {
                result.push(',');
            }
        }
        result.push(*character);
    }
    result
}

/// Feature: query.count.
pub const COUNT: ReadFeature = ReadFeature { id: "query.count", request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::run::tests::sent;
    use crate::query::testing::context_with_settings;
    use serde_json::json;

    fn counted(args: Json) -> MongoRequest {
        sent(request(&context_with_settings("query.count", json!({})), &args))
    }

    fn recorded(name: &str) -> Json {
        let text = match name {
            "estimated" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-query-estimatedDocumentCount.json")
            }
            _ => include_str!("../../../../test/fixtures/replies/mongodb-8.2-countDocuments.json"),
        };
        serde_json::from_str(text).unwrap_or(Json::Null)
    }

    fn parsed(reply: Json, args: Json) -> Json {
        parse(&[Reply::Mongo(reply)], &args).unwrap_or_else(|failure| panic!("{failure}"))
    }

    mod query_count {
        use super::*;

        #[test]
        fn sends_estimateddocumentcount_for_an_empty_filter_on_a_collection_and_not_countdocuments() {
            let request = counted(json!({ "filter": "" }));
            assert_eq!(request.method, "estimatedDocumentCount");
            assert_eq!(count_text(&request), "db.orders.estimatedDocumentCount({ maxTimeMS: 10000 })");
        }

        #[test]
        fn sends_countdocuments_with_the_filter() {
            assert_eq!(
                count_text(&counted(json!({ "filter": "{ status: \"paid\" }" }))),
                "db.orders.countDocuments({ status: \"paid\" }, { maxTimeMS: 10000 })"
            );
        }

        #[test]
        fn sends_countdocuments_for_an_empty_filter_on_a_view() {
            assert_eq!(
                count_text(&counted(json!({ "filter": "", "kind": "view" }))),
                "db.orders.countDocuments({}, { maxTimeMS: 10000 })"
            );
            assert_eq!(counted(json!({ "filter": "", "kind": "timeseries" })).method, "countDocuments");
        }

        #[test]
        fn counts_exactly_on_a_click_with_the_time_limit_of_the_query() {
            assert_eq!(
                count_text(&counted(json!({ "filter": "", "exact": true }))),
                "db.orders.countDocuments({}, { maxTimeMS: 60000 })"
            );
        }

        #[test]
        fn counts_with_the_collation_and_the_hint_of_the_query() {
            let request = counted(json!({
                "filter": "{ name: \"mario\" }",
                "collation": "{ locale: \"en\", strength: 2 }",
                "hint": "by_city",
            }));
            assert_eq!(
                count_text(&request),
                "db.orders.countDocuments({ name: \"mario\" }, { collation: { locale: \"en\", strength: 2 }, hint: \"by_city\", maxTimeMS: 10000 })"
            );
            assert_eq!(request.arguments[1]["comment"], json!(crate::runner::kill::RUN_COMMENT));
        }

        #[test]
        fn estimates_an_empty_filter_with_a_hint_without_it() {
            let with_filter = counted(json!({ "filter": "{ city: \"Rome\" }", "hint": "by_city" }));
            assert_eq!(with_filter.arguments[1]["hint"], json!("by_city"));
            let empty = counted(json!({ "filter": "", "hint": "by_city", "collation": "{ locale: \"en\" }" }));
            assert_eq!(empty.method, "estimatedDocumentCount");
            assert_eq!(count_text(&empty), "db.orders.estimatedDocumentCount({ maxTimeMS: 10000 })");
        }

        #[test]
        fn counts_on_a_click_without_maxtimems_when_the_setting_is_0_and_beside_a_page_with_its_10_seconds() {
            let context = context_with_settings("query.count", json!({ "datardo.query.timeLimitSeconds": 0 }));
            let clicked = sent(request(&context, &json!({ "filter": "", "exact": true })));
            assert_eq!(count_text(&clicked), "db.orders.countDocuments({})");
            assert_eq!(clicked.time_limit_ms, None);
            let beside = sent(request(&context, &json!({ "filter": "" })));
            assert_eq!(beside.time_limit_ms, Some(10_000));
        }

        #[test]
        fn reads_the_totals_of_real_replies_estimated_or_exact() {
            assert_eq!(
                parsed(recorded("estimated"), json!({ "filter": "" })),
                json!({ "count": 5, "estimated": true })
            );
            assert_eq!(
                parsed(recorded("countDocuments"), json!({ "filter": "{ status: \"paid\" }" })),
                json!({ "count": 3, "estimated": false })
            );
            assert_eq!(
                parsed(json!(1198), json!({ "filter": "", "exact": true })),
                json!({ "count": 1198, "estimated": false })
            );
        }

        #[test]
        fn writes_a_count_of_1_204_as_1_204() {
            assert_eq!(count_written(1204.0), "1,204");
            assert_eq!(count_written(1_000_000.0), "1,000,000");
            assert_eq!(count_written(12.0), "12");
        }

        #[test]
        fn shows_a_count_that_failed_as_its_failure_and_refuses_a_filter_query_run_did_not_read() {
            let failed = Reply::Failed { message: "not authorized".to_owned(), code: None };
            assert_eq!(parse(&[failed], &json!({})).ok(), Some(json!({ "failure": "not authorized" })));
            assert!(request(&context_with_settings("query.count", json!({})), &json!({ "filter": "{ a: }" })).is_err());
            assert!(parse(&[Reply::Mongo(json!("x"))], &json!({})).is_err());
            assert_eq!(count_written(-1204.5), "-1,204.5");
        }
    }
}
