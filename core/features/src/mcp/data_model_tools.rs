//! Ported from `src/features/mcp/data-model-tools.ts`
//! Feature: mcp.data-model-tools
//!
//! Quick questions about the data model: counts (`count_documents`), the values of a field (`distinct_values`), the
//! references between collections (`describe_relations`), a collection's definition (`collection_options`), the
//! queries the user saved (`list_saved_queries`), and whether a MongoDB connection publishes for redis-oplog
//! (`redis_oplog_status`, which keeps Mongoster's name). None writes to MongoDB or to Redis; `check` sends only `PING`;
//! the linked connection's string is never returned.

use super::arguments::{
    CollectionArgs, bool_arg, collection_args, int_arg, refuse_system_collection, required_arg, string_arg,
    tool_connection,
};
use super::output_limits::{COUNT_CAP, LONGEST_LINE, clipped_line, counted};
use super::read_data::mcp_settings;
use super::tool::collection_options::options_text;
use super::tool::mongo::{MongoPlace, list_of, mongo_call, number_in, record_of, shell_text};
use super::tool::oplog_status::redis_oplog_status;
use super::tool::program::{ToolResult, ToolSession, problem, reply_at, reply_or_problem};
use super::tool::query::query_args;
use super::tool::saved_queries::saved_queries_text;
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, boolean_prop, collection_prop, connection_prop, database_prop, end_of, filter_prop,
    group_of, integer_prop, step_in, string_prop,
};
use super::types::{ToolCall, ToolEnd, ToolGroup, ToolStep, is_failed};
use crate::saved_query::list::{LIST_ACTION, collection_queries, request as queries_request};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure, ReadRequest, ReadStart, Reply};
use datardo_shared::js::{js_number_text, json_quoted, math_max, math_round, string_of};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde::Deserialize;
use serde_json::json;

#[allow(clippy::cast_precision_loss)]
const COUNT_CAP_NUMBER: f64 = COUNT_CAP as f64;

fn place_of(target: &CollectionArgs) -> MongoPlace {
    MongoPlace::collection(&target.connection.saved.id, &target.database, &target.collection)
}

fn count_documents(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let query = query_args(session)?;
    let exact = bool_arg(session.args, "exact", false)?;
    let empty = query.filter.is_empty();
    // A count per filter tells the values one question at a time ({ email: /^a/ }): without readData, only the total.
    if !empty && !mcp_settings(&session.context.state.settings).read_data {
        return Err(problem(
            "A filter is refused because datardo.mcp.readData is off: counting what matches a filter tells the values of the documents. Call it without a filter for the total, or use open_query to show the user the matching documents.",
        ));
    }
    let target = collection_args(session)?;
    let place = place_of(&target);
    let options = if exact { json!({}) } else { json!({ "limit": COUNT_CAP }) };
    let mut requests =
        vec![mongo_call(&place, "countDocuments", vec![Json::Object(query.filter.clone()), options], None)];
    if empty {
        requests.push(mongo_call(&place, "estimatedDocumentCount", vec![json!({})], None));
    }
    let replies = session.send(requests)?;
    let number = number_in(Some(reply_or_problem(reply_at(&replies, 0), "The count failed: ")?)).unwrap_or(0.0);
    let capped = !exact && number >= COUNT_CAP_NUMBER;
    let counting = if capped {
        format!("at least {}", counted(COUNT_CAP_NUMBER, "document", None))
    } else {
        counted(number, "document", None)
    };
    let name = format!("{}.{}", target.database, target.collection);
    #[allow(clippy::float_cmp)]
    let one = number == 1.0;
    let head = if empty {
        format!("{name} has {counting}")
    } else {
        format!("{name}: {counting} {} {}", if one && !capped { "matches" } else { "match" }, query.text.filter)
    };
    let estimated =
        replies.get(1).filter(|estimate| !is_failed(estimate)).and_then(|estimate| number_in(Some(estimate)));
    let mut lines = vec![format!(
        "{head}{}.",
        if capped { " (counting stopped there: pass exact: true for the exact number)" } else { "" }
    )];
    if let Some(estimated) = estimated {
        lines.push(format!("Estimate from the collection's metadata: {}.", counted(estimated, "document", None)));
    }
    Ok(lines.join("\n"))
}

/// The aggregation of `distinct_values`: an array's elements counted once per document, the most frequent first.
#[must_use]
pub fn distinct_pipeline(field: &str, filter: &Json, limit: f64) -> Vec<Json> {
    let path = format!("${field}");
    let present = json!({ "_id.missing": false, "_id.v": { "$ne": null } });
    let mut stages = Vec::new();
    if !record_of(Some(filter)).is_empty() {
        stages.push(json!({ "$match": filter }));
    }
    stages.push(
        json!({ "$project": { "_id": 0, "v": { "$cond": [{ "$isArray": path }, { "$setUnion": [path] }, path] } } }),
    );
    stages.push(json!({ "$unwind": { "path": "$v", "preserveNullAndEmptyArrays": true } }));
    stages.push(json!({
        "$group": {
            "_id": { "v": "$v", "missing": { "$eq": [{ "$type": "$v" }, "missing"] } },
            "n": { "$sum": 1 },
            "types": { "$addToSet": { "$type": "$v" } },
        },
    }));
    stages.push(json!({
        "$facet": {
            "values": [{ "$match": present }, { "$sort": { "n": -1, "_id.v": 1 } }, { "$limit": js_number(limit) }],
            "total": [{ "$match": present }, { "$count": "n" }],
            "nulls": [{ "$match": { "_id.missing": false, "_id.v": null } }, { "$group": { "_id": null, "n": { "$sum": "$n" } } }],
            "missing": [{ "$match": { "_id.missing": true } }, { "$group": { "_id": null, "n": { "$sum": "$n" } } }],
        },
    }));
    stages
}

fn facet_count(result: &JsonObject, name: &str) -> f64 {
    number_in(record_of(list_of(result.get(name)).first()).get("n")).unwrap_or(0.0)
}

fn types_of(value: &JsonObject) -> Vec<String> {
    list_of(value.get("types")).iter().map(|each| string_of(Some(each))).collect()
}

fn distinct_values(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let field = required_arg(session.args, "field")?;
    if field.starts_with('$') || field.split('.').any(str::is_empty) {
        return Err(problem(format!("field must be a field path like address.city, not {}.", json_quoted(&field))));
    }
    let query = query_args(session)?;
    let limit = int_arg(session.args, "limit", [50.0, 1.0, 500.0])?;
    let target = collection_args(session)?;
    let pipeline = distinct_pipeline(&field, &Json::Object(query.filter.clone()), limit);
    let replies = session.send(vec![mongo_call(
        &place_of(&target),
        "aggregate",
        vec![Json::Array(pipeline), json!({ "allowDiskUse": true })],
        Some(1),
    )])?;
    let reply = reply_or_problem(reply_at(&replies, 0), "The aggregation failed: ")?;
    let result = record_of(list_of(Some(reply)).first());
    let values: Vec<JsonObject> = list_of(result.get("values")).iter().map(|each| record_of(Some(each))).collect();
    let total = facet_count(&result, "total");
    let mut types: Vec<String> = values.iter().flat_map(types_of).collect();
    types.sort();
    types.dedup();
    let filtered =
        if query.text.filter.is_empty() { String::new() } else { format!(" (filter {})", query.text.filter) };
    let place = format!("{}.{}{filtered}", target.database, target.collection);
    let typed = match types.as_slice() {
        [] => String::new(),
        [only] => format!(" ({only})"),
        _ => format!(", of types {}", types.join(", ")),
    };
    let lines: Vec<String> = values
        .iter()
        .map(|value| {
            let id = record_of(value.get("_id"));
            let shown = clipped_line(&shell_text(Some(id.get("v").unwrap_or(&Json::Null))), LONGEST_LINE);
            let of_type = if types.len() > 1 { format!(" ({})", types_of(value).join(", ")) } else { String::new() };
            format!("- {shown}{of_type}: {}", counted(number_in(value.get("n")).unwrap_or(0.0), "document", None))
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let shown_count = values.len() as f64;
    let most = if total > shown_count {
        format!(", the {} most frequent shown", js_number_text(shown_count))
    } else {
        String::new()
    };
    let mut text = vec![format!("{place}, field {field}: {}{most}{typed}.", counted(total, "distinct value", None))];
    if !lines.is_empty() {
        text.push(String::new());
        text.extend(lines);
    }
    text.push(String::new());
    text.push(format!(
        "null: {}. Missing or an empty array: {}.",
        counted(facet_count(&result, "nulls"), "document", None),
        counted(facet_count(&result, "missing"), "document", None)
    ));
    Ok(text.join("\n"))
}

/// What a reference between collections is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationKind {
    /// A field holding the `_id` of another collection's documents.
    Reference,
    /// A DBRef.
    Dbref,
    /// A view on another collection.
    View,
}

/// A reference between collections as `relation.detect` finds it: the main process answers the app action
/// `relation.detect` with these (`src/main/relations.ts`), and the tool writes them.
#[derive(Clone, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedRelation {
    /// What it is.
    pub kind: RelationKind,
    /// The collection it is from.
    pub from: String,
    /// The field that refers.
    #[serde(default)]
    pub field: Option<String>,
    /// The collection it refers to.
    pub to: String,
    /// The field it refers to.
    #[serde(default)]
    pub to_field: Option<String>,
    /// Whether the field holds an array of references.
    #[serde(default)]
    pub many: Option<bool>,
    /// How many sampled values were found.
    #[serde(default)]
    pub matched: Option<f64>,
    /// How many were looked for.
    #[serde(default)]
    pub tested: Option<f64>,
}

/// `- orders.customerId → customers._id (one per document; 20 of 20 sampled values found, 100%)`.
#[must_use]
pub fn relation_line(relation: &DetectedRelation) -> String {
    if relation.kind == RelationKind::View {
        return format!("- {} is a view on {}", relation.from, relation.to);
    }
    let how = if relation.many == Some(true) { "an array of references" } else { "one per document" };
    let matched = relation.matched.unwrap_or(0.0);
    let tested = relation.tested.unwrap_or(0.0);
    let found = if relation.kind == RelationKind::Dbref {
        "DBRef".to_owned()
    } else {
        format!(
            "{} of {} sampled values found, {}%",
            js_number_text(matched),
            js_number_text(tested),
            js_number_text(math_round(matched / math_max(1.0, tested) * 100.0))
        )
    };
    format!(
        "- {}.{} → {}.{} ({how}; {found})",
        relation.from,
        relation.field.as_deref().unwrap_or("?"),
        relation.to,
        relation.to_field.as_deref().unwrap_or("_id")
    )
}

fn describe_relations(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let database = required_arg(session.args, "database")?;
    let collection = string_arg(session.args, "collection")?;
    if let Some(collection) = &collection {
        refuse_system_collection(&database, collection)?;
    }
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let sample = int_arg(session.args, "sample", [100.0, 1.0, 2000.0])?;
    let asked =
        json!({ "connection": connection.saved.id.as_str(), "database": database, "sample": js_number(sample) });
    let reply = session.app("relation.detect", asked)?.unwrap_or(Json::Null);
    let reply = record_of(Some(reply_or_problem(&reply, "")?));
    // A relation the main process wrote without its kind, its collection or the one it refers to is left out.
    let relations: Vec<DetectedRelation> =
        list_of(reply.get("relations")).iter().filter_map(|each| serde_json::from_value(each.clone()).ok()).collect();
    let collections: Vec<String> = list_of(reply.get("collections")).iter().map(|each| string_of(Some(each))).collect();
    if let Some(collection) = &collection
        && !collections.contains(collection)
    {
        return Err(problem(format!(
            "{database}.{collection} doesn't exist on {}: use list_collections.",
            connection.saved.name
        )));
    }
    #[allow(clippy::cast_precision_loss)]
    let sampled = collections.len() as f64;
    let mut lines = vec![format!(
        "{database}: {} sampled (up to {} each).",
        counted(sampled, "collection", None),
        counted(sample, "document", None)
    )];
    match &collection {
        None => {
            lines.push(String::new());
            if relations.is_empty() {
                lines.push("No field of the sampled documents refers to another collection.".to_owned());
            } else {
                lines.extend(relations.iter().map(relation_line));
            }
        }
        Some(collection) => {
            let out: Vec<&DetectedRelation> = relations.iter().filter(|each| &each.from == collection).collect();
            let into: Vec<&DetectedRelation> =
                relations.iter().filter(|each| &each.to == collection && &each.from != collection).collect();
            for (title, found) in [(format!("From {collection}:"), out), (format!("To {collection}:"), into)] {
                lines.push(String::new());
                lines.push(title);
                if found.is_empty() {
                    lines.push("- none found".to_owned());
                } else {
                    lines.extend(found.into_iter().map(relation_line));
                }
            }
        }
    }
    Ok(lines.join("\n"))
}

fn collection_options(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let target = collection_args(session)?;
    let namespace = format!("{}.{}", target.database, target.collection);
    let place = MongoPlace::collection(&target.connection.saved.id, "config", "collections");
    let replies = session.send(vec![mongo_call(
        &place,
        "findOne",
        vec![json!({ "_id": namespace, "dropped": { "$ne": true } })],
        None,
    )])?;
    let sharded = reply_at(&replies, 0);
    let read_data = mcp_settings(&session.context.state.settings).read_data;
    Ok(options_text(&namespace, &target.entry, if is_failed(sharded) { None } else { Some(sharded) }, read_data))
}

fn list_saved_queries(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let target = collection_args(session)?;
    let args = json!({
        "connection": target.connection.saved.id.as_str(),
        "database": target.database,
        "collection": target.collection,
    });
    let asked = match queries_request(session.context, &args)? {
        ReadStart::Request(ReadRequest::App { args, .. }) => args,
        _ => args.clone(),
    };
    let reply = session.app(LIST_ACTION, asked)?.unwrap_or(Json::Null);
    let queries = collection_queries(&[Reply::App(reply_or_problem(&reply, "")?.clone())], &args);
    Ok(saved_queries_text(&queries, mcp_settings(&session.context.state.settings).read_data)?)
}

fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "count_documents",
            title: "Count documents".to_owned(),
            description: "The number of documents that match a filter (counting stops at 100,000 unless exact is true); with no filter, also the estimate from the collection's metadata. With datardo.mcp.readData off only the total is given: a filter is refused.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("filter", filter_prop()),
                ("exact", boolean_prop(false, Some("Count past 100,000 (slower on big collections)."))),
            ],
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: count_documents,
        },
        ToolDeclaration {
            name: "distinct_values",
            title: "Distinct values of a field".to_owned(),
            description: "The distinct values of a field in mongosh syntax, with how many documents have each, most frequent first; their types when mixed; the documents with null and without the field.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("field", string_prop("Field path, e.g. status or address.city.")),
                ("filter", filter_prop()),
                ("limit", integer_prop(1.0, 500.0, 50.0, "Values returned (the most frequent).")),
            ],
            required: vec!["connection", "database", "collection", "field"],
            reads_data: true,
            run: distinct_values,
        },
        ToolDeclaration {
            name: "describe_relations",
            title: "Describe the relations between collections".to_owned(),
            description: "The fields that reference other collections in a database, DBRefs and views, found by sampling every collection. With collection, only the references from and to it.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", string_prop("Only the references from and to this collection.")),
                ("sample", integer_prop(1.0, 2000.0, 100.0, "Documents sampled per collection.")),
            ],
            required: vec!["connection", "database"],
            reads_data: false,
            run: describe_relations,
        },
        ToolDeclaration {
            name: "collection_options",
            title: "Collection options".to_owned(),
            description: "A collection's definition: kind, validator with its level and action, a view's source and pipeline, capped size, time series options, clustered index, expireAfterSeconds, collation, pre- and post-images, shard key.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
            ],
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: collection_options,
        },
        ToolDeclaration {
            name: "list_saved_queries",
            title: "List saved queries".to_owned(),
            description: "The queries the user saved for a collection, those in the queries folder with their file and those for the user, and the recent ones, newest first.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
            ],
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: list_saved_queries,
        },
        ToolDeclaration {
            name: "redis_oplog_status",
            title: "redis-oplog status of a MongoDB connection".to_owned(),
            description: "Whether a MongoDB connection publishes Datardo's writes to Redis for redis-oplog: the linked connection, the channel prefix, what is published, the channels of a collection, the last error, and with check whether Redis answers.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("check", boolean_prop(false, Some("Send PING to the linked Redis connection."))),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: redis_oplog_status,
        },
    ]
}

/// The step of a call of a tool of this group.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step_in(&declarations(), context, call)
}

/// The tools of this group.
#[must_use]
pub fn group() -> ToolGroupOf {
    group_of(ToolGroup::DataModelTools, &declarations(), step)
}

/// Feature: mcp.data-model-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.data-model-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_data_model_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, drive, failed, failure_of, mcp_state, name_of, ported_step,
        };
        use datardo_shared::engine_request::{EngineRequest, MongoRequest};

        /// The replies of a collection that exists, those of `overrides` next, any other request failing.
        fn items(overrides: impl Fn(&MongoRequest) -> Option<Json>) -> impl Fn(&MongoRequest) -> Option<Json> {
            move |request| {
                if request.method == "listCollections" {
                    let name = request.arguments.first().and_then(|first| first.get("name")).cloned();
                    return Some(json!([{ "name": name, "type": "collection", "options": {} }]));
                }
                Some(overrides(request).unwrap_or_else(|| failed(&format!("unexpected {}", name_of(request)), None)))
            }
        }

        /// A call of `tool` on a collection that exists, answered by `overrides`.
        fn drive_items(tool: &str, args: Json, overrides: impl Fn(&MongoRequest) -> Option<Json>) -> Driven {
            drive(ported_step, tool, args, &Replies::mongo(items(overrides)), mcp_state(StateOptions::default()))
        }

        /// 2026-11-17T10:20:30Z.
        const AT: f64 = 1_794_910_830_000.0;

        #[test]
        fn counts_a_collection_without_a_filter_with_the_estimate() {
            let text = answer_of(&drive_items(
                "count_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "items" }),
                |request| match request.method.as_str() {
                    "countDocuments" | "estimatedDocumentCount" => Some(json!(5)),
                    _ => None,
                },
            ));
            assert_eq!(text, "shop.items has 5 documents.\nEstimate from the collection's metadata: 5 documents.");
        }

        #[test]
        fn counts_the_documents_of_a_filter_one_in_the_singular() {
            let count = |number: i64| {
                answer_of(&drive_items(
                    "count_documents",
                    json!({
                        "connection": "Local",
                        "database": "shop",
                        "collection": "items",
                        "filter": "{ status: \"active\" }",
                    }),
                    move |request| (request.method == "countDocuments").then(|| json!(number)),
                ))
            };
            assert_eq!(count(2), "shop.items: 2 documents match { status: \"active\" }.");
            assert_eq!(count(1), "shop.items: 1 document matches { status: \"active\" }.");
        }

        #[test]
        fn stops_counting_at_100_000_without_exact_and_says_a_failed_count() {
            let capped = answer_of(&drive_items(
                "count_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "items", "filter": "{ a: 1 }" }),
                |request| (request.method == "countDocuments").then(|| json!(100_000)),
            ));
            assert!(capped.contains("at least 100,000 documents"));
            assert!(capped.contains("(counting stopped there: pass exact: true for the exact number)"));
            let failing = drive_items(
                "count_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "items" }),
                |request| {
                    Some(if request.method == "countDocuments" {
                        failed("operation exceeded time limit", None)
                    } else {
                        json!(5)
                    })
                },
            );
            assert_eq!(failure_of(&failing), "The count failed: operation exceeded time limit");
        }

        #[test]
        fn counts_an_array_element_once_per_document_and_refuses_a_field_that_is_not_a_path() {
            let pipeline = serde_json::to_string(&distinct_pipeline("tags", &json!({}), 50.0)).unwrap();
            assert!(pipeline.contains("$setUnion"));
            let refused = |field: &str| {
                failure_of(&drive(
                    ported_step,
                    "distinct_values",
                    json!({ "connection": "Local", "database": "shop", "collection": "items", "field": field }),
                    &Replies::default(),
                    mcp_state(StateOptions::default()),
                ))
            };
            assert_eq!(refused("$status"), "field must be a field path like address.city, not \"$status\".");
            assert_eq!(refused("a..b"), "field must be a field path like address.city, not \"a..b\".");
            let failing = drive_items(
                "distinct_values",
                json!({ "connection": "Local", "database": "shop", "collection": "items", "field": "status" }),
                |_| Some(failed("too big", None)),
            );
            assert_eq!(failure_of(&failing), "The aggregation failed: too big");
        }

        #[test]
        fn cuts_each_distinct_value_at_300_characters() {
            let text = answer_of(&drive_items(
                "distinct_values",
                json!({ "connection": "Local", "database": "shop", "collection": "items", "field": "note" }),
                |_| {
                    Some(json!([{
                        "values": [{ "_id": { "v": "n".repeat(400), "missing": false }, "n": 3, "types": ["string"] }],
                        "total": [{ "n": 1 }],
                        "nulls": [],
                        "missing": [],
                    }]))
                },
            ));
            assert!(text.contains(&format!("- \"{}…: 3 documents", "n".repeat(299))));
        }

        #[test]
        fn writes_a_relation_between_collections() {
            let relation = DetectedRelation {
                kind: RelationKind::Reference,
                from: "orders".to_owned(),
                field: Some("customerId".to_owned()),
                to: "customers".to_owned(),
                to_field: None,
                many: None,
                matched: Some(20.0),
                tested: Some(20.0),
            };
            assert_eq!(
                relation_line(&relation),
                "- orders.customerId → customers._id (one per document; 20 of 20 sampled values found, 100%)"
            );
        }

        #[test]
        fn lists_the_saved_queries_those_of_the_folder_first_and_checks_the_collection_when_there_are_none() {
            let reply = json!({
                "connectionName": "Local",
                "folder": null,
                "mine": [{
                    "name": "Open orders",
                    "database": "shop",
                    "collection": "orders",
                    "at": AT,
                    "query": {
                        "kind": "find",
                        "filter": "{ status: \"paid\", total: { $gt: 100 } }",
                        "sort": "{ at: -1 }",
                        "projection": "",
                    },
                }],
                "recent": [],
            });
            let args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            let replies = |reply: Json| Replies {
                mongo: Some(Box::new(items(|_| None))),
                app: Some(Box::new(move |_: &str, _: &Json| Some(reply.clone()))),
                ..Replies::default()
            };
            let text = answer_of(&drive(
                ported_step,
                "list_saved_queries",
                args.clone(),
                &replies(reply.clone()),
                mcp_state(StateOptions::default()),
            ));
            assert!(text.contains("- \"Open orders\", saved for the user 2026-11-17T10:20:30Z"));
            assert!(text.contains("  filter: { status: \"paid\", total: { $gt: 100 } }"));
            assert!(text.contains("  sort: { at: -1 }"));
            let hidden = answer_of(&drive(
                ported_step,
                "list_saved_queries",
                args.clone(),
                &replies(reply),
                mcp_state(StateOptions {
                    settings: Some(json!({ "datardo.mcp.readData": false })),
                    ..StateOptions::default()
                }),
            ));
            assert!(hidden.contains("  filter: { status: ?, total: { $gt: ? } }"));
            let none = drive(
                ported_step,
                "list_saved_queries",
                args,
                &replies(json!({ "connectionName": "Local", "folder": null, "mine": [], "recent": [] })),
                mcp_state(StateOptions::default()),
            );
            let methods: Vec<String> = none
                .sent
                .iter()
                .map(|each| match &each.request {
                    EngineRequest::Mongodb(request) => request.method.clone(),
                    EngineRequest::Redis(_) => String::new(),
                })
                .collect();
            assert_eq!(methods, vec!["listCollections"]);
            assert_eq!(answer_of(&none), "No saved or recent queries for shop.orders on Local.");
        }
    }
}
