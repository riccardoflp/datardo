//! Ported from `src/features/mcp/data-tools.ts`
//! Feature: mcp.data-tools
//!
//! The basic tools: what is saved in Datardo (`list_connections`, both engines), what each MongoDB deployment holds
//! (`list_databases`, `list_collections`), the shape of a collection (`describe_collection`), and documents found with
//! a query (`find_documents`) or an aggregation (`aggregate`). None of them writes: they send only `listDatabases`,
//! `listCollections`, `$sample`, `listIndexes`, `$listSearchIndexes`, `find`, `countDocuments` and `aggregate` without
//! the stages of `mcp.refuse-write-stages`, never on a `system.*` collection, and `find` skips at most 1,000,000
//! documents. No connection string, password, SSH passphrase or user name is ever returned. The three lists leave out
//! what is excluded from searches by an entry of its own (`tree.excluded`); a tool given its name answers for it.

use super::arguments::{collection_args, int_arg, required_arg, tool_connection};
use super::output_limits::{BOUNDS, COUNT_CAP, MOST_FIELDS, SKIP_MAX, counted};
use super::read_data::{definition_text, mcp_settings};
use super::tool::fields::{field_line, sampled_fields};
use super::tool::mongo::{
    MongoPlace, documents_text, list_of, mongo_call, mongo_command, number_in, record_of, shell_text, text_in,
};
use super::tool::program::{ToolResult, ToolSession, reply_at, reply_or_problem};
use super::tool::query::{pipeline_arg, query_args};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, collection_prop, connection_prop, database_prop, end_of, filter_prop, group_of,
    integer_prop, pipeline_prop, projection_prop, sort_prop, step_in,
};
use super::types::{PropertySchema, PropertyType, ToolCall, ToolEnd, ToolGroup, ToolStep, is_failed};
use crate::tree::excluded::{Exclusion, ExclusionTarget, exclusion_of};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::state::connections::connection_state;
use datardo_shared::text_units::{group_thousands, js_number_text};
use serde_json::json;
use std::cmp::Ordering;

/// `JSON.stringify(value, null, 2)` of a value made of texts, switches, whole numbers, lists and objects.
fn pretty_json(value: &Json) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn engine_word(engine: EngineName) -> &'static str {
    match engine {
        EngineName::Mongodb => "mongodb",
        EngineName::Redis => "redis",
    }
}

fn list_connections(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connections = &session.context.state.connections;
    if connections.saved.is_empty() {
        return Ok("No connections are saved in Datardo.".to_owned());
    }
    let kept: Vec<_> = connections.saved.iter().filter(|each| each.saved.excluded.is_none()).collect();
    if kept.is_empty() {
        return Ok("The user excluded every connection saved in Datardo from searches.".to_owned());
    }
    let listed: Vec<Json> = kept
        .iter()
        .map(|each| {
            let mut entry = JsonObject::new();
            entry.insert("name".to_owned(), json!(each.saved.name));
            entry.insert("id".to_owned(), json!(each.saved.id.as_str()));
            entry.insert("engine".to_owned(), json!(engine_word(each.saved.engine)));
            if let Some(folder) = &each.saved.folder {
                entry.insert("folder".to_owned(), json!(folder));
            }
            if each.saved.read_only {
                entry.insert("readOnly".to_owned(), json!(true));
            }
            let connected = connection_state(connections, &each.saved.id) == ConnectionStateName::Connected;
            entry.insert("connected".to_owned(), json!(connected));
            Json::Object(entry)
        })
        .collect();
    Ok(pretty_json(&Json::Array(listed)))
}

fn list_databases(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let place = MongoPlace::database(&connection.saved.id, "admin");
    let command = json!({ "listDatabases": 1, "nameOnly": false }).as_object().cloned().unwrap_or_default();
    let replies = session.send(vec![mongo_command(&place, command)])?;
    let reply = record_of(Some(reply_or_problem(reply_at(&replies, 0), "")?));
    let databases: Vec<Json> = list_of(reply.get("databases"))
        .iter()
        .map(|each| {
            let database = record_of(Some(each));
            let name = text_in(database.get("name")).unwrap_or_default().to_owned();
            let size = number_in(database.get("sizeOnDisk")).unwrap_or(0.0);
            let empty = database.get("empty") == Some(&Json::Bool(true));
            (name, size, empty)
        })
        .filter(|(name, _, _)| {
            exclusion_of(&connection, &ExclusionTarget::Database { database: name.clone() }) != Exclusion::Own
        })
        .map(|(name, size, empty)| json!({ "name": name, "sizeOnDisk": js_number(size), "empty": empty }))
        .collect();
    Ok(pretty_json(&Json::Array(databases)))
}

/// Two texts compared as JavaScript's `<` compares them: by UTF-16 code units.
fn js_order(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

fn list_collections(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let database = required_arg(session.args, "database")?;
    let place = MongoPlace::database(&connection.saved.id, &database);
    let replies = session.send(vec![mongo_call(&place, "listCollections", vec![json!({}), json!({})], None)])?;
    let entries: Vec<JsonObject> =
        list_of(Some(reply_or_problem(reply_at(&replies, 0), "")?)).iter().map(|each| record_of(Some(each))).collect();
    if entries.is_empty() {
        return Ok(format!("{database} has no collections."));
    }
    let mut listed: Vec<(String, Json)> = entries
        .iter()
        .map(|entry| {
            let name = text_in(entry.get("name")).unwrap_or_default().to_owned();
            let mut listed = JsonObject::new();
            listed.insert("name".to_owned(), json!(name));
            listed.insert("type".to_owned(), json!(text_in(entry.get("type")).unwrap_or("collection")));
            if let Some(view_on) = text_in(record_of(entry.get("options")).get("viewOn")) {
                listed.insert("viewOn".to_owned(), json!(view_on));
            }
            (name, Json::Object(listed))
        })
        .filter(|(name, _)| {
            let target = ExclusionTarget::Collection { database: database.clone(), collection: name.clone() };
            exclusion_of(&connection, &target) != Exclusion::Own
        })
        .collect();
    listed.sort_by(|(one, _), (other, _)| js_order(one, other));
    if listed.is_empty() {
        return Ok(format!("The user excluded every collection of {database} from searches."));
    }
    Ok(pretty_json(&Json::Array(listed.into_iter().map(|(_, each)| each).collect())))
}

/// `- name: { key } unique sparse TTL 3600s partial { … } hidden`; without `readData` the partial filter expression is
/// its shape, `partial { status: ? }`.
#[must_use]
pub fn index_line(index: &JsonObject, read_data: bool) -> String {
    let key = index.get("key").filter(|key| !key.is_null()).cloned().unwrap_or_else(|| json!({}));
    let mut parts = vec![format!("- {}: {}", text_in(index.get("name")).unwrap_or_default(), shell_text(Some(&key)))];
    if index.get("unique") == Some(&Json::Bool(true)) {
        parts.push("unique".to_owned());
    }
    if index.get("sparse") == Some(&Json::Bool(true)) {
        parts.push("sparse".to_owned());
    }
    if let Some(ttl) = number_in(index.get("expireAfterSeconds")) {
        parts.push(format!("TTL {}s", js_number_text(ttl)));
    }
    if let Some(partial) = index.get("partialFilterExpression") {
        parts.push(format!("partial {}", definition_text(partial, read_data)));
    }
    if index.get("hidden") == Some(&Json::Bool(true)) {
        parts.push("hidden".to_owned());
    }
    parts.join(" ")
}

fn search_index_lines(reply: &Json) -> Vec<String> {
    let indexes: Vec<JsonObject> =
        if is_failed(reply) { vec![] } else { list_of(Some(reply)).iter().map(|each| record_of(Some(each))).collect() };
    if indexes.is_empty() {
        return vec![];
    }
    let mut lines = vec![
        String::new(),
        "Search indexes (the `index` of $search and $vectorSearch, which must be the first stage):".to_owned(),
    ];
    lines.extend(indexes.iter().map(|index| {
        let status = text_in(index.get("status")).map_or_else(String::new, |status| format!(" {status}"));
        let kind = text_in(index.get("type")).unwrap_or("search");
        let definition =
            index.get("latestDefinition").filter(|each| !each.is_null()).cloned().unwrap_or_else(|| json!({}));
        format!(
            "- {}: {kind}{status} {}",
            text_in(index.get("name")).unwrap_or_default(),
            shell_text(Some(&definition))
        )
    }));
    lines
}

/// A count of the arguments as a request carries it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(value: f64) -> u64 {
    value.max(0.0) as u64
}

fn collection_place(target: &super::arguments::CollectionArgs) -> MongoPlace {
    MongoPlace::collection(&target.connection.saved.id, &target.database, &target.collection)
}

#[allow(clippy::cast_precision_loss)]
fn describe_collection(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let sample = int_arg(session.args, "sample", [200.0, 1.0, 1000.0])?;
    let target = collection_args(session)?;
    let place = collection_place(&target);
    let replies = session.send(vec![
        mongo_call(&place, "estimatedDocumentCount", vec![json!({})], None),
        mongo_call(
            &place,
            "aggregate",
            vec![json!([{ "$sample": { "size": js_number(sample) } }]), json!({})],
            Some(whole(sample)),
        ),
        mongo_call(&place, "listIndexes", vec![json!({})], None),
        mongo_call(&place, "aggregate", vec![json!([{ "$listSearchIndexes": {} }]), json!({})], None),
    ])?;
    let (estimate, documents, indexes, search) =
        (reply_at(&replies, 0), reply_at(&replies, 1), reply_at(&replies, 2), reply_at(&replies, 3));
    let count = if is_failed(estimate) { None } else { number_in(Some(estimate)) };
    let sampled = list_of(Some(reply_or_problem(documents, "")?));
    let fields = sampled_fields(sampled);
    let index_list: Vec<JsonObject> = if is_failed(indexes) {
        vec![]
    } else {
        list_of(Some(indexes)).iter().map(|each| record_of(Some(each))).collect()
    };
    let is_view = target.entry.get("type").and_then(Json::as_str) == Some("view");
    let estimated = count
        .map_or_else(|| "unknown number of".to_owned(), |count| format!("about {},", counted(count, "document", None)));
    let mut lines = vec![
        format!(
            "{}.{}: {estimated} {} sampled.",
            target.database,
            target.collection,
            counted(sampled.len() as f64, "document", None)
        ),
        String::new(),
        "Indexes:".to_owned(),
    ];
    if index_list.is_empty() || is_view {
        lines.push("- none (a view)".to_owned());
    } else {
        let read_data = mcp_settings(&session.context.state.settings).read_data;
        lines.extend(index_list.iter().map(|index| index_line(index, read_data)));
    }
    lines.extend(search_index_lines(search));
    lines.push(String::new());
    lines.push("Fields (path: types, % of documents that have it):".to_owned());
    lines.extend(fields.iter().take(MOST_FIELDS).map(|field| field_line(field, sampled.len())));
    if fields.len() > MOST_FIELDS {
        lines.push("- … more fields were not listed".to_owned());
    }
    Ok(lines.join("\n"))
}

#[allow(clippy::cast_precision_loss)]
fn matching_text(total: &Json) -> String {
    let count = if is_failed(total) { None } else { number_in(Some(total)) };
    match count {
        None => "An unknown number of documents match".to_owned(),
        Some(count) if count >= COUNT_CAP as f64 => {
            format!("At least {} match", counted(COUNT_CAP as f64, "document", None))
        }
        Some(count) => format!("{} match", counted(count, "document", None)),
    }
}

fn bound(range: [u32; 3]) -> [f64; 3] {
    range.map(f64::from)
}

#[allow(clippy::cast_precision_loss)]
fn find_documents(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let query = query_args(session)?;
    let skip = int_arg(session.args, "skip", [0.0, 0.0, SKIP_MAX as f64])?;
    let limit = int_arg(session.args, "limit", bound(BOUNDS.documents))?;
    let target = collection_args(session)?;
    let place = collection_place(&target);
    let mut options = JsonObject::new();
    if let Some(sort) = &query.sort {
        options.insert("sort".to_owned(), Json::Object(sort.clone()));
    }
    if let Some(projection) = &query.projection {
        options.insert("projection".to_owned(), Json::Object(projection.clone()));
    }
    options.insert("skip".to_owned(), js_number(skip));
    options.insert("limit".to_owned(), js_number(limit));
    let filter = Json::Object(query.filter.clone());
    let replies = session.send(vec![
        mongo_call(&place, "find", vec![filter.clone(), Json::Object(options)], Some(whole(limit))),
        mongo_call(&place, "countDocuments", vec![filter, json!({ "limit": COUNT_CAP })], None),
    ])?;
    let documents = list_of(Some(reply_or_problem(reply_at(&replies, 0), "")?));
    let shown = if documents.is_empty() {
        "none returned".to_owned()
    } else {
        format!("showing {}–{}", group_thousands(skip + 1.0), group_thousands(skip + documents.len() as f64))
    };
    Ok(format!(
        "{}.{}: {}, {shown}.\n\n{}",
        target.database,
        target.collection,
        matching_text(reply_at(&replies, 1)),
        documents_text(documents)
    ))
}

#[allow(clippy::cast_precision_loss)]
fn aggregate(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let pipeline = pipeline_arg(session)?;
    let limit = int_arg(session.args, "limit", bound(BOUNDS.documents))?;
    let target = collection_args(session)?;
    let place = collection_place(&target);
    let replies = session.send(vec![mongo_call(
        &place,
        "aggregate",
        vec![Json::Array(pipeline.pipeline), json!({})],
        Some(whole(limit + 1.0)),
    )])?;
    let results = list_of(Some(reply_or_problem(reply_at(&replies, 0), "")?));
    let more = results.len() as f64 > limit;
    let shown: Vec<Json> = results.iter().take(whole(limit).try_into().unwrap_or(usize::MAX)).cloned().collect();
    let first = if more { format!(" (the first {}; there are more)", js_number_text(limit)) } else { String::new() };
    let head =
        format!("{}.{}: {}{first}.", target.database, target.collection, counted(shown.len() as f64, "result", None));
    Ok(format!("{head}\n\n{}", documents_text(&shown)))
}

#[allow(clippy::cast_precision_loss)]
fn declarations() -> Vec<ToolDeclaration> {
    let documents_limit = integer_prop(1.0, 100.0, 20.0, "Documents returned.");
    let skip = PropertySchema {
        kind: PropertyType::Integer,
        description: Some("Documents skipped.".to_owned()),
        minimum: Some(json!(0)),
        maximum: Some(json!(SKIP_MAX)),
        default: Some(json!(0)),
        allowed: None,
        items: None,
    };
    vec![
        ToolDeclaration {
            name: "list_connections",
            title: "List connections".to_owned(),
            description: "The connections saved in Datardo, MongoDB and Redis: name, id, engine, folder, whether they are read-only and connected. Connection strings and passwords are never returned.".to_owned(),
            properties: vec![],
            required: vec![],
            reads_data: false,
            run: list_connections,
        },
        ToolDeclaration {
            name: "list_databases",
            title: "List databases".to_owned(),
            description: "The databases of a MongoDB connection, with their size on disk.".to_owned(),
            properties: vec![("connection", connection_prop())],
            required: vec!["connection"],
            reads_data: false,
            run: list_databases,
        },
        ToolDeclaration {
            name: "list_collections",
            title: "List collections".to_owned(),
            description: "The collections and views of a MongoDB database.".to_owned(),
            properties: vec![("connection", connection_prop()), ("database", database_prop())],
            required: vec!["connection", "database"],
            reads_data: false,
            run: list_collections,
        },
        ToolDeclaration {
            name: "describe_collection",
            title: "Describe a collection".to_owned(),
            description: "The structure of a collection: estimated number of documents, indexes, and the fields found in a random sample of documents with their BSON types and how often they are present. Use it to write correct filters and pipelines.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("sample", integer_prop(1.0, 1000.0, 200.0, "Documents sampled.")),
            ],
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: describe_collection,
        },
        ToolDeclaration {
            name: "find_documents",
            title: "Find documents".to_owned(),
            description: "Runs a find query and returns the matching documents in mongosh syntax (ObjectId(…), ISODate(…), NumberLong(…)), with how many match in total. Read only.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("filter", filter_prop()),
                ("sort", sort_prop()),
                ("projection", projection_prop()),
                ("skip", skip),
                ("limit", documents_limit),
            ],
            required: vec!["connection", "database", "collection"],
            reads_data: true,
            run: find_documents,
        },
        ToolDeclaration {
            name: "aggregate",
            title: "Run an aggregation".to_owned(),
            description: "Runs an aggregation pipeline and returns its first results in mongosh syntax. Pipelines that write ($out, $merge), that are not a plain read of the collection or that read a system.* collection are refused. Read only.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", database_prop()),
                ("collection", collection_prop()),
                ("pipeline", pipeline_prop()),
                ("limit", integer_prop(1.0, 100.0, 20.0, "Results returned.")),
            ],
            required: vec!["connection", "database", "collection", "pipeline"],
            reads_data: true,
            run: aggregate,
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
    group_of(ToolGroup::DataTools, &declarations(), step)
}

/// Feature: mcp.data-tools — what the tool of a call sends next, given the replies of its rounds so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.data-tools — the text of the answer once every round's replies are in; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_data_tools {
        use super::super::*;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, drive, failed, failure_of, long, mcp_state, name_of,
        };
        use datardo_shared::engine_request::{EngineRequest, MongoRequest};
        use datardo_shared::state::AppState;

        fn orders() -> Json {
            json!({ "name": "orders", "type": "collection", "options": {} })
        }

        fn view() -> Json {
            json!({ "name": "paid", "type": "view", "options": { "viewOn": "orders", "pipeline": [] } })
        }

        /// The replies of a database `shop` with `orders` and the view `paid`, those of `overrides` first.
        fn shop(overrides: impl Fn(&MongoRequest) -> Option<Json>) -> impl Fn(&MongoRequest) -> Option<Json> {
            move |request| {
                if let Some(given) = overrides(request) {
                    return Some(given);
                }
                if request.method == "listCollections" {
                    let name = request.arguments.first().and_then(|first| first.get("name")).and_then(Json::as_str);
                    let listed: Vec<Json> = [orders(), view()]
                        .into_iter()
                        .filter(|each| name.is_none() || each.get("name").and_then(Json::as_str) == name)
                        .collect();
                    return Some(Json::Array(listed));
                }
                Some(json!({ "kind": "error", "message": format!("unexpected {}", name_of(request)) }))
            }
        }

        const ALLOWED: [&str; 8] = [
            "listDatabases",
            "listCollections",
            "aggregate",
            "listIndexes",
            "find",
            "countDocuments",
            "estimatedDocumentCount",
            "runCommand:listDatabases",
        ];

        fn state() -> AppState {
            mcp_state(StateOptions::default())
        }

        fn run(tool: &str, args: Json, replies: &Replies<'_>) -> Driven {
            drive(step, tool, args, replies, state())
        }

        fn first_line(text: &str) -> &str {
            text.split('\n').next().unwrap_or_default()
        }

        #[test]
        fn lists_both_engines_each_with_its_engine_and_never_a_connection_string_a_password_or_a_user() {
            let text = answer_of(&run("list_connections", json!({}), &Replies::default()));
            assert!(text.contains("\"name\": \"Local\""));
            assert!(text.contains("\"engine\": \"mongodb\""));
            assert!(text.contains("\"name\": \"Cache local\""));
            assert!(text.contains("\"engine\": \"redis\""));
            assert!(!text.contains("mongodb://"));
            assert!(!text.contains("ada"));
            assert!(!text.contains("redis://"));
        }

        #[test]
        fn describes_a_collection_the_estimate_the_sample_the_indexes_and_the_fields() {
            let replies = Replies::mongo(shop(|request| match request.method.as_str() {
                "estimatedDocumentCount" => Some(json!(1234)),
                "listIndexes" => Some(json!([
                    { "v": 2, "key": { "_id": 1 }, "name": "_id_" },
                    { "v": 2, "key": { "email": 1 }, "name": "email_1", "unique": true, "sparse": true },
                ])),
                "aggregate" => {
                    let first = request.arguments.first().and_then(|stages| stages.get(0));
                    if first.is_some_and(|stage| stage.get("$listSearchIndexes").is_some()) {
                        Some(failed("$listSearchIndexes is only valid on Atlas", None))
                    } else {
                        Some(Json::Array(
                            (0..200)
                                .map(|index| {
                                    let city = if index % 50 == 0 { Json::Null } else { json!("Paris") };
                                    json!({ "_id": index, "address": { "city": city } })
                                })
                                .collect(),
                        ))
                    }
                }
                _ => None,
            }));
            let driven = run(
                "describe_collection",
                json!({ "connection": "Local", "database": "shop", "collection": "orders" }),
                &replies,
            );
            let text = answer_of(&driven);
            assert_eq!(first_line(&text), "shop.orders: about 1,234 documents, 200 documents sampled.");
            assert!(text.contains("- email_1: { email: 1 } unique sparse"));
            assert!(text.contains("- address.city: string 98%, null 2% (100%)"));
            assert!(!text.contains("Search indexes"));
            for each in &driven.sent {
                let EngineRequest::Mongodb(request) = &each.request else {
                    panic!("Expected a request to MongoDB");
                };
                assert!(ALLOWED.contains(&name_of(request).as_str()));
            }
        }

        #[test]
        fn says_an_unknown_number_when_the_estimate_fails_and_no_index_for_a_view() {
            let replies = Replies::mongo(shop(|request| match request.method.as_str() {
                "estimatedDocumentCount" => Some(failed("no", None)),
                "aggregate" | "listIndexes" => Some(json!([])),
                _ => None,
            }));
            let text = answer_of(&run(
                "describe_collection",
                json!({ "connection": "Local", "database": "shop", "collection": "paid" }),
                &replies,
            ));
            assert_eq!(first_line(&text), "shop.paid: unknown number of 0 documents sampled.");
            assert!(text.contains("- none (a view)"));
        }

        #[test]
        fn writes_an_index_with_all_its_options() {
            let index = json!({
                "name": "ttl",
                "key": { "at": 1 },
                "unique": true,
                "sparse": true,
                "expireAfterSeconds": 3600,
                "partialFilterExpression": { "a": 1 },
                "hidden": true,
            });
            assert_eq!(
                index_line(index.as_object().unwrap(), true),
                "- ttl: { at: 1 } unique sparse TTL 3600s partial { a: 1 } hidden"
            );
        }

        #[test]
        fn writes_a_partial_filter_expression_as_its_shape_with_datardo_mcp_read_data_off() {
            let index =
                json!({ "name": "active", "key": { "status": 1 }, "partialFilterExpression": { "status": "active" } });
            assert_eq!(index_line(index.as_object().unwrap(), false), "- active: { status: 1 } partial { status: ? }");
        }

        #[test]
        fn finds_documents_with_their_bson_types_kept() {
            let found = json!({
                "_id": { "$oid": "65f1a2b3c4d5e6f708192a3b" },
                "at": { "$date": "2026-01-01T00:00:00Z" },
                "n": long(5),
                "price": { "$numberDecimal": "9.99" },
            });
            let replies = Replies::mongo(shop(move |request| match request.method.as_str() {
                "find" => Some(json!([found.clone(), {}, {}])),
                "countDocuments" => Some(json!(3)),
                _ => None,
            }));
            let text = answer_of(&run(
                "find_documents",
                json!({ "connection": "Local", "database": "shop", "collection": "orders" }),
                &replies,
            ));
            assert_eq!(first_line(&text), "shop.orders: 3 documents match, showing 1–3.");
            assert!(text.contains("ObjectId(\"65f1a2b3c4d5e6f708192a3b\")"));
            assert!(text.contains("ISODate(\"2026-01-01T00:00:00"));
            assert!(text.contains("NumberLong"));
            // The card says Decimal128(…); the formatter of the query area writes NumberDecimal(…), which mongosh also
            // reads.
            assert!(text.contains("NumberDecimal(\"9.99\")"));
        }

        #[test]
        fn says_at_least_100_000_an_unknown_number_or_none_returned() {
            let orders_args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            let many = answer_of(&run(
                "find_documents",
                orders_args.clone(),
                &Replies::mongo(shop(|request| match request.method.as_str() {
                    "find" => Some(json!([{}])),
                    "countDocuments" => Some(json!(100_000)),
                    _ => None,
                })),
            ));
            assert_eq!(first_line(&many), "shop.orders: At least 100,000 documents match, showing 1–1.");
            let unknown = answer_of(&run(
                "find_documents",
                orders_args,
                &Replies::mongo(shop(|request| match request.method.as_str() {
                    "find" => Some(json!([])),
                    "countDocuments" => Some(failed("slow", None)),
                    _ => None,
                })),
            ));
            assert_eq!(unknown, "shop.orders: An unknown number of documents match, none returned.\n\n[]");
        }

        #[test]
        fn aggregates_saying_when_there_are_more_results_than_the_limit() {
            let replies = Replies::mongo(shop(|request| {
                (request.method == "aggregate")
                    .then(|| Json::Array((0..21).map(|index| json!({ "index": index })).collect()))
            }));
            let text = answer_of(&run(
                "aggregate",
                json!({ "connection": "Local", "database": "shop", "collection": "paid", "pipeline": "[ { $match: {} } ]" }),
                &replies,
            ));
            assert_eq!(first_line(&text), "shop.paid: 20 results (the first 20; there are more).");
        }

        #[test]
        fn refuses_list_databases_on_a_redis_connection() {
            assert_eq!(
                failure_of(&run("list_databases", json!({ "connection": "Cache local" }), &Replies::default())),
                "Cache local is a Redis connection: use the redis_ tools (redis_scan_keys, redis_key_details)."
            );
        }

        mod what_is_excluded_from_searches {
            use super::*;
            use crate::connection::testing::{mongo_connection, redis_connection};
            use datardo_shared::connection::ConnectionView;

            fn staging() -> ConnectionView {
                mongo_connection(&json!({ "id": "c-staging", "name": "Staging", "excluded": true }))
            }

            fn excluding_state() -> AppState {
                let excluding = mongo_connection(&json!({ "exclusions": ["logs", "shop.audit"] }));
                mcp_state(StateOptions {
                    connections: Some(vec![excluding, staging(), redis_connection(&json!({}))]),
                    ..StateOptions::default()
                })
            }

            fn with(connections: Vec<ConnectionView>) -> AppState {
                mcp_state(StateOptions { connections: Some(connections), ..StateOptions::default() })
            }

            fn databases(_: &MongoRequest) -> Option<Json> {
                Some(json!({
                    "databases": [
                        { "name": "logs", "sizeOnDisk": 10, "empty": false },
                        { "name": "shop", "sizeOnDisk": 20, "empty": false },
                    ],
                    "ok": 1,
                }))
            }

            fn collections(names: &'static [&'static str]) -> impl Fn(&MongoRequest) -> Option<Json> {
                move |_| {
                    Some(Json::Array(
                        names.iter().map(|name| json!({ "name": name, "type": "collection", "options": {} })).collect(),
                    ))
                }
            }

            #[test]
            fn leaves_out_the_connection_staging_the_database_logs_and_the_collection_shop_audit() {
                let connections =
                    answer_of(&drive(step, "list_connections", json!({}), &Replies::default(), excluding_state()));
                assert!(connections.contains("\"name\": \"Local\""));
                assert!(!connections.contains("Staging"));
                let listed = answer_of(&drive(
                    step,
                    "list_databases",
                    json!({ "connection": "Local" }),
                    &Replies::mongo(databases),
                    excluding_state(),
                ));
                assert!(listed.contains("\"name\": \"shop\""));
                assert!(!listed.contains("\"name\": \"logs\""));
                let shop = answer_of(&drive(
                    step,
                    "list_collections",
                    json!({ "connection": "Local", "database": "shop" }),
                    &Replies::mongo(collections(&["audit", "orders"])),
                    excluding_state(),
                ));
                assert!(shop.contains("\"name\": \"orders\""));
                assert!(!shop.contains("\"name\": \"audit\""));
            }

            #[test]
            fn still_lists_every_collection_of_an_excluded_database_that_has_no_exclusion_of_its_own() {
                let shop_excluded = with(vec![mongo_connection(&json!({ "exclusions": ["shop", "shop.audit"] }))]);
                let shop = answer_of(&drive(
                    step,
                    "list_collections",
                    json!({ "connection": "Local", "database": "shop" }),
                    &Replies::mongo(collections(&["audit", "orders", "users"])),
                    shop_excluded,
                ));
                assert_eq!(
                    serde_json::from_str::<Json>(&shop).unwrap(),
                    json!([{ "name": "orders", "type": "collection" }, { "name": "users", "type": "collection" }])
                );
            }

            #[test]
            fn says_when_every_connection_or_every_collection_of_shop_is_excluded() {
                let none = with(vec![staging(), redis_connection(&json!({ "excluded": true }))]);
                assert_eq!(
                    answer_of(&drive(step, "list_connections", json!({}), &Replies::default(), none)),
                    "The user excluded every connection saved in Datardo from searches."
                );
                let all = with(vec![mongo_connection(&json!({ "exclusions": ["shop.audit", "shop.orders"] }))]);
                assert_eq!(
                    answer_of(&drive(
                        step,
                        "list_collections",
                        json!({ "connection": "Local", "database": "shop" }),
                        &Replies::mongo(collections(&["audit", "orders"])),
                        all,
                    )),
                    "The user excluded every collection of shop from searches."
                );
            }

            #[test]
            fn answers_for_what_is_excluded_when_it_is_named() {
                let staged = answer_of(&drive(
                    step,
                    "list_databases",
                    json!({ "connection": "Staging" }),
                    &Replies::mongo(databases),
                    excluding_state(),
                ));
                assert!(staged.contains("\"name\": \"logs\""));
                let found = drive(
                    step,
                    "find_documents",
                    json!({ "connection": "Local", "database": "logs", "collection": "events" }),
                    &Replies::mongo(|request| {
                        Some(match request.method.as_str() {
                            "listCollections" => json!([{ "name": "events", "type": "collection", "options": {} }]),
                            "countDocuments" | "count" => json!(0),
                            _ => json!([]),
                        })
                    }),
                    excluding_state(),
                );
                assert!(answer_of(&found).contains("logs.events"));
            }
        }
    }
}
