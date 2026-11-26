//! Ported from `src/features/field/type-counts.ts`
//! Feature: field.type-counts
//!
//! The pipeline that counts the BSON types of a field, shown in the list of **Convert type…**: one row per type, most
//! frequent first, as `<type> <n>` joined by ` · `. `field.convert-type` reads it through the runner, so this module
//! also gives the request and the reading of its reply; a count that fails or takes more than 30 seconds gives no row,
//! and the list opens without its *now:* part.

use super::array_guard::{and, no_array_parents};
use super::types::{JsonDocument, document_of, number_of};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use serde::Serialize;
use serde_json::json;

/// How long the count of the types may take, in ms (the card's 30 seconds).
pub const TYPE_COUNTS_TIME_LIMIT_MS: u64 = 30_000;

/// One row of the count: a BSON type as `$type` names it, and how many values have it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct TypeCount {
    /// The BSON type.
    #[serde(rename = "type")]
    pub type_: String,
    /// How many values have it.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
}

/// Feature: field.type-counts — the pipeline counting the types of `field` in the documents of `filter` that have it.
#[must_use]
pub fn type_counts_pipeline(filter: &JsonDocument, field: &str) -> Vec<JsonDocument> {
    let mut matched = vec![filter.clone()];
    matched.extend(no_array_parents(field));
    matched.push(JsonDocument::from_iter([(field.to_owned(), json!({ "$exists": true }))]));
    let stages = [
        json!({ "$match": and(matched) }),
        json!({ "$group": { "_id": { "$type": format!("${field}") }, "n": { "$sum": 1 } } }),
        json!({ "$sort": { "n": -1 } }),
    ];
    stages.into_iter().filter_map(|stage| stage.as_object().cloned()).collect()
}

/// What the count is started with.
struct TypeCountsArgs {
    connection: String,
    database: String,
    collection: String,
    filter: JsonDocument,
    field: String,
}

fn args_of(args: &Json) -> TypeCountsArgs {
    let fields = document_of(args);
    let text_of = |name: &str| -> String {
        fields.and_then(|fields| fields.get(name)).and_then(Json::as_str).unwrap_or_default().to_owned()
    };
    TypeCountsArgs {
        connection: text_of("connection"),
        database: text_of("database"),
        collection: text_of("collection"),
        filter: fields.and_then(|fields| fields.get("filter")).and_then(document_of).cloned().unwrap_or_default(),
        field: text_of("field"),
    }
}

/// `db.people.aggregate([…], { maxTimeMS: 30000 })`.
#[must_use]
pub fn type_counts_request(args: &Json) -> MongoRequest {
    let asked = args_of(args);
    let pipeline: Vec<Json> = type_counts_pipeline(&asked.filter, &asked.field).into_iter().map(Json::Object).collect();
    MongoRequest {
        database: asked.database,
        collection: Some(asked.collection),
        method: "aggregate".to_owned(),
        arguments: vec![Json::Array(pipeline), json!({ "maxTimeMS": TYPE_COUNTS_TIME_LIMIT_MS })],
        limit: Some(100),
        time_limit_ms: Some(TYPE_COUNTS_TIME_LIMIT_MS),
        session: None,
    }
}

/// Feature: field.type-counts — the request, for `{ connection, database, collection, filter, field }`.
///
/// # Errors
/// Never: the request is always made.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(args_of(args).connection),
            request: EngineRequest::Mongodb(type_counts_request(args)),
        }],
        // A count that fails gives no row: the list opens without its *now:* part.
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

/// The rows of the reply, most frequent first; none when the count failed.
#[must_use]
pub fn type_counts_of(replies: &[Json]) -> Vec<TypeCount> {
    let Some(Json::Array(rows)) = replies.first() else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let row = document_of(row)?;
            let type_ = row.get("_id")?.as_str()?;
            let count = number_of(row.get("n"))?;
            Some(TypeCount { type_: type_.to_owned(), count })
        })
        .collect()
}

/// Feature: field.type-counts — the rows of the reply, most frequent first; none when the count failed.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&type_counts_of(&replies)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::field::convert_type::convert_question;
    use crate::field::testing::{Start, doc, field_context, not_array, started};
    use crate::field::types::place_of;
    use datardo_shared::question::Field;

    mod field_type_counts {
        use super::*;

        #[test]
        fn matches_the_filter_the_guard_and_the_field_and_groups_by_type() {
            assert_json(
                &type_counts_pipeline(&doc(json!({ "x": 1 })), "a.b"),
                &json!([
                    { "$match": { "$and": [{ "x": 1 }, not_array("a"), { "a.b": { "$exists": true } }] } },
                    { "$group": { "_id": { "$type": "$a.b" }, "n": { "$sum": 1 } } },
                    { "$sort": { "n": -1 } },
                ]),
            );
        }

        #[test]
        fn counts_for_at_most_30_seconds() {
            let sent = type_counts_request(
                &json!({ "connection": "c-local", "database": "shop", "collection": "people", "field": "v" }),
            );
            assert_eq!(sent.method, "aggregate");
            assert_eq!(sent.time_limit_ms, Some(30_000));
            assert_json(&sent.arguments[1], &json!({ "maxTimeMS": 30_000 }));
        }

        #[test]
        fn gives_a_count_that_fails_to_parse_so_that_the_list_still_opens() {
            let read = request(
                &field_context("field.convert-type", json!({})),
                &json!({ "connection": "c-local", "field": "v" }),
            );
            let Ok(ReadStart::Request(read)) = read else { panic!("no request: {read:?}") };
            assert_match(&read, &json!({ "kind": "engine", "failedRequests": "are-replies" }));
        }

        #[test]
        fn shows_now_string_2_double_1_null_1_in_the_list_of_convert_type() {
            let rows = type_counts_of(&[json!([
                { "_id": "string", "n": { "$numberInt": "2" } },
                { "_id": "double", "n": { "$numberInt": "1" } },
                { "_id": "null", "n": { "$numberInt": "1" } },
            ])]);
            let context = field_context("field.convert-type", json!({}));
            let place = place_of(&context, &started(&Start::field("v"), json!({}))).expect("No place.");
            let question = convert_question(&place, &rows);
            let Some(Field::PickOne(field)) = question.fields.first() else { panic!("no list") };
            assert_eq!(field.label, "Type to convert the values to · now: string 2 · double 1 · null 1");
        }

        #[test]
        fn gives_the_first_row_id_int_n_3_once_v_is_converted_and_nothing_for_a_failed_count() {
            let parsed = parse(&[Reply::Mongo(json!([{ "_id": "int", "n": { "$numberInt": "3" } }]))], &Json::Null);
            assert_eq!(parsed, Ok(json!([{ "type": "int", "count": 3 }])));
            let failed = Reply::Failed { message: "operation exceeded time limit".to_owned(), code: None };
            assert_eq!(parse(&[failed], &Json::Null), Ok(json!([])));
        }
    }
}
