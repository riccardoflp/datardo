//! Ported from `src/features/index/list.ts`
//! Feature: index.list
//!
//! Everything the Indexes section shows about the indexes of a collection: what the server reports about each, its
//! size, how often it was used, and how far a build in progress is. Only a failure of `getIndexes` is an error: without
//! the privilege for `$indexStats`, `$collStats` or `currentOp`, the indexes come back without usage, sizes or progress.
//!
//! The arguments are `{ connection, database, collection }`, with `building: true` once a read showed a build in
//! progress: `currentOp` is sent only then (the section reads the list again every second while a build runs), and
//! with `definitionsOnly: true` to send `getIndexes` alone (`index.edit`, when saving).

use crate::index::types::{
    BuildProgress, IndexInfo, IndexList, IndexTotals, JsonDocument, MemberUsage, ReadTarget, as_document, date_of,
    document_of, failure_of, json_text_of, number_of, read_target, relaxed_document,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::string_of;
use datardo_shared::json::{Json, to_json};
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// How long the server may take on each request of the list, in ms (R9.2; Datardo's choice).
pub const LIST_TIME_LIMIT_MS: u64 = 20_000;

/// How many indexes, statistics and operations are read at most (R9.2; MongoDB allows 64 indexes a collection).
pub const MOST_ENTRIES: u64 = 1000;

fn collection_request(target: &ReadTarget, method: &str, args: Vec<Json>) -> MongoRequest {
    MongoRequest {
        database: target.database.clone(),
        collection: Some(target.collection.clone()),
        method: method.to_owned(),
        arguments: args,
        limit: Some(MOST_ENTRIES),
        time_limit_ms: Some(LIST_TIME_LIMIT_MS),
        session: None,
    }
}

/// What `$collStats` is asked for: the sizes and the builds, not the storage engine's statistics.
fn storage_fields() -> Json {
    json!({
        "shard": 1,
        "host": 1,
        "storageStats.count": 1,
        "storageStats.size": 1,
        "storageStats.totalIndexSize": 1,
        "storageStats.indexSizes": 1,
        "storageStats.indexBuilds": 1,
    })
}

/// The requests of the list, in order: getIndexes, `$indexStats`, `$collStats`, and `currentOp` during a build.
#[must_use]
pub fn list_requests(args: &Json) -> Vec<MongoRequest> {
    let target = read_target(args);
    let flag = |name: &str| document_of(Some(args)).and_then(|object| object.get(name)) == Some(&Json::Bool(true));
    let indexes = collection_request(&target, "listIndexes", vec![]);
    if flag("definitionsOnly") {
        return vec![indexes];
    }
    let mut requests = vec![
        indexes,
        collection_request(&target, "aggregate", vec![json!([{ "$indexStats": {} }])]),
        collection_request(
            &target,
            "aggregate",
            vec![json!([{ "$collStats": { "storageStats": {} } }, { "$project": storage_fields() }])],
        ),
    ];
    if flag("building") {
        requests.push(MongoRequest {
            database: "admin".to_owned(),
            collection: None,
            method: "runCommand".to_owned(),
            arguments: vec![json!({
                "currentOp": 1,
                "command.createIndexes": target.collection,
                "command.$db": target.database,
            })],
            limit: None,
            time_limit_ms: Some(LIST_TIME_LIMIT_MS),
            session: None,
        });
    }
    requests
}

/// Feature: index.list — the requests for the collection of `args`.
///
/// # Errors
///
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(read_target(args).connection);
    // Only a failure of getIndexes is an error: `parse` reads the others as missing usage, sizes or progress.
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: list_requests(args)
            .into_iter()
            .map(|each| ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(each) })
            .collect(),
        failed_requests: Some(FailedRequests::AreReplies),
    }))
}

fn documents_of(reply: Option<&Json>) -> Vec<JsonDocument> {
    match reply {
        Some(Json::Array(items)) => items.iter().filter_map(as_document).cloned().collect(),
        _ => Vec::new(),
    }
}

fn member_usage(stat: &JsonDocument) -> Option<MemberUsage> {
    let accesses = document_of(stat.get("accesses"))?;
    let uses = number_of(accesses.get("ops"))?;
    Some(MemberUsage {
        shard: stat.get("shard").and_then(Json::as_str).map(str::to_owned),
        host: stat.get("host").and_then(Json::as_str).unwrap_or("").to_owned(),
        uses,
        since: date_of(accesses.get("since")),
    })
}

/// Whether a character ends a line, which `.` of a JavaScript pattern does not match.
fn is_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The phase of a build, the operation's message without the words `Index Build:` around it.
fn phase_of(message: Option<&Json>) -> Option<String> {
    let message = message?.as_str()?;
    let message = message.strip_prefix("Index Build: ").unwrap_or(message);
    // ` Index Build:.*$`: the first ` Index Build:` after which no line ends.
    const TAIL: &str = " Index Build:";
    let cut = message
        .match_indices(TAIL)
        .map(|(at, _)| at)
        .find(|at| !message.get(at + TAIL.len()..).unwrap_or("").chars().any(is_line_terminator));
    Some(match cut {
        Some(at) => message.get(..at).unwrap_or(message).to_owned(),
        None => message.to_owned(),
    })
}

/// How far each build in progress is, by index name, from the reply of `currentOp`.
fn progress_by_name(reply: Option<&Json>) -> HashMap<String, BuildProgress> {
    let mut result = HashMap::new();
    let operations = reply
        .filter(|reply| failure_of(reply).is_none())
        .and_then(as_document)
        .and_then(|reply| reply.get("inprog"))
        .and_then(Json::as_array);
    for operation in operations.into_iter().flatten().filter_map(as_document) {
        let empty = JsonDocument::new();
        let progress = document_of(operation.get("progress")).unwrap_or(&empty);
        let total = number_of(progress.get("total")).unwrap_or(0.0);
        if total <= 0.0 {
            continue;
        }
        let command = document_of(operation.get("command")).unwrap_or(&empty);
        let indexes = command.get("indexes").and_then(Json::as_array);
        let phase = phase_of(operation.get("msg")).filter(|phase| !phase.is_empty());
        let done = number_of(progress.get("done")).unwrap_or(0.0);
        for index in indexes.into_iter().flatten().filter_map(as_document) {
            result.insert(json_text_of(index.get("name")), BuildProgress { done, total, phase: phase.clone() });
        }
    }
    result
}

fn sum(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values.flatten().fold(None, |total, value| Some(total.unwrap_or(0.0) + value))
}

/// What the replies say, before the indexes are put together.
struct Reported {
    stats: Vec<JsonDocument>,
    storage: Vec<JsonDocument>,
    builds: HashSet<String>,
    progress: HashMap<String, BuildProgress>,
}

fn index_of(definition: &JsonDocument, reported: &Reported) -> IndexInfo {
    let mut options = relaxed_document(Some(&Json::Object(definition.clone())));
    let key = options.shift_remove("key");
    let raw_name = options.shift_remove("name");
    options.shift_remove("ns");
    let name = json_text_of(raw_name.as_ref());
    let usage: Vec<MemberUsage> = reported
        .stats
        .iter()
        .filter(|stat| stat.get("name").and_then(Json::as_str) == Some(name.as_str()))
        .filter_map(member_usage)
        .collect();
    let size = sum(reported
        .storage
        .iter()
        .map(|storage| number_of(document_of(storage.get("indexSizes")).and_then(|sizes| sizes.get(name.as_str())))));
    let since: Vec<f64> = usage.iter().filter_map(|each| each.since).collect();
    IndexInfo {
        key: key.as_ref().and_then(as_document).cloned().unwrap_or_default(),
        options,
        size,
        uses: (!usage.is_empty()).then(|| usage.iter().map(|each| each.uses).sum()),
        since: since.iter().copied().reduce(f64::max),
        members: (usage.len() > 1).then(|| usage.clone()),
        building: reported.builds.contains(&name),
        progress: reported.progress.get(&name).cloned(),
        name,
    }
}

fn totals_of(storage: &[JsonDocument]) -> IndexTotals {
    let total = |field: &str| sum(storage.iter().map(|each| number_of(each.get(field))));
    IndexTotals { documents: total("count"), data_size: total("size"), index_size: total("totalIndexSize") }
}

/// The indexes being built that getIndexes does not list yet, with the definition `$indexStats` has, once each.
fn missing_definitions(definitions: &[JsonDocument], stats: &[JsonDocument]) -> Vec<JsonDocument> {
    let mut names: Vec<Option<Json>> = definitions.iter().map(|definition| definition.get("name").cloned()).collect();
    let mut missing = Vec::new();
    for stat in stats {
        let name = Some(stat.get("name").cloned().unwrap_or(Json::Null));
        if stat.get("building") == Some(&Json::Bool(true))
            && let Some(spec) = document_of(stat.get("spec"))
            && !names.contains(&name)
        {
            names.push(name);
            missing.push(spec.clone());
        }
    }
    missing
}

/// Feature: index.list — the indexes with their sizes, uses and builds, and the totals of the collection, from the
/// replies as JSON.
///
/// # Errors
///
/// A failure of `getIndexes`, with the server's message.
pub fn parse_list(replies: &[Json]) -> Decided<IndexList> {
    let listed = replies.first();
    if let Some(failure) = listed.and_then(failure_of) {
        return Err(Failure::new(failure.message));
    }
    let definitions: Vec<JsonDocument> = listed
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(as_document).cloned().collect())
        .unwrap_or_default();
    let stats = documents_of(replies.get(1));
    let storage: Vec<JsonDocument> =
        documents_of(replies.get(2)).iter().filter_map(|each| document_of(each.get("storageStats")).cloned()).collect();
    let mut builds = HashSet::new();
    for each in &storage {
        for build in each.get("indexBuilds").and_then(Json::as_array).into_iter().flatten() {
            builds.insert(string_of(Some(build)));
        }
    }
    for stat in stats.iter().filter(|stat| stat.get("building") == Some(&Json::Bool(true))) {
        builds.insert(json_text_of(stat.get("name")));
    }
    let mut all = definitions.clone();
    all.extend(missing_definitions(&definitions, &stats));
    let reported = Reported { stats, storage, builds, progress: progress_by_name(replies.get(3)) };
    let totals = totals_of(&reported.storage);
    Ok(IndexList { indexes: all.iter().map(|definition| index_of(definition, &reported)).collect(), totals })
}

/// Feature: index.list — [`parse_list`] of the replies, as JSON.
///
/// # Errors
///
/// A failure of `getIndexes`, with the server's message.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    parse_list(&replies).map(|list| to_json(&list))
}

/// Whether a list shows a build in progress: the section reads it again every second, with `currentOp`.
#[must_use]
pub fn is_building(list: &IndexList) -> bool {
    list.indexes.iter().any(|index| index.building)
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "index.list", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod index_list {
        use super::super::*;
        use crate::connection::testing::{assert_json, merged};
        use crate::index::testing::recorded_replies;
        use datardo_shared::js::date_parse;

        fn long(value: f64) -> Json {
            json!({ "$numberLong": datardo_shared::js::js_number_text(value) })
        }

        fn date(iso: &str) -> Json {
            json!({ "$date": { "$numberLong": datardo_shared::js::js_number_text(date_parse(iso)) } })
        }

        fn status_index() -> Json {
            json!({ "v": { "$numberInt": "2" }, "key": { "status": { "$numberInt": "1" } }, "name": "status_1" })
        }

        fn stat(uses: f64, since: &str, host: &str, shard: Option<&str>) -> Json {
            let mut stat = json!({
                "name": "status_1",
                "key": { "status": { "$numberInt": "1" } },
                "host": host,
                "accesses": { "ops": long(uses), "since": date(since) },
                "spec": status_index(),
            });
            if let (Some(shard), Some(fields)) = (shard, stat.as_object_mut()) {
                fields.insert("shard".to_owned(), json!(shard));
            }
            stat
        }

        fn storage(size: f64, shard: &str, building: &[&str]) -> Json {
            json!({
                "shard": shard,
                "storageStats": {
                    "count": long(10.0),
                    "size": long(100.0),
                    "totalIndexSize": long(size),
                    "indexSizes": { "status_1": long(size) },
                    "indexBuilds": building,
                },
            })
        }

        fn failed(message: &str) -> Json {
            json!({ "kind": "error", "message": message })
        }

        #[track_caller]
        fn parsed(replies: &[Json]) -> IndexList {
            match parse_list(replies) {
                Ok(list) => list,
                Err(failure) => panic!("the list failed: {}", failure.message),
            }
        }

        #[test]
        fn asks_get_indexes_index_stats_and_coll_stats_and_current_op_only_during_a_build() {
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
            let requests = list_requests(&args);
            let methods: Vec<&str> = requests.iter().map(|request| request.method.as_str()).collect();
            assert_eq!(methods, ["listIndexes", "aggregate", "aggregate"]);
            assert_eq!(requests[0].time_limit_ms, Some(LIST_TIME_LIMIT_MS));
            let building = list_requests(&merged(args.clone(), &json!({ "building": true })));
            assert_json(
                &building[3].arguments,
                &json!([{ "currentOp": 1, "command.createIndexes": "orders", "command.$db": "shop" }]),
            );
            assert_eq!(list_requests(&merged(args, &json!({ "definitionsOnly": true }))).len(), 1);
        }

        #[test]
        fn returns_an_index_used_on_the_member_read_from_with_its_uses_and_no_list_of_members() {
            let list = parsed(&recorded_replies());
            let email = list.indexes.iter().find(|index| index.name == "email_1").unwrap();
            assert_eq!(email.uses, Some(1.0));
            assert!(email.members.is_none());
            assert_eq!(email.size, Some(4096.0));
            assert_json(&email.options, &json!({ "v": 2, "unique": true }));
            let names: Vec<&str> = list.indexes.iter().map(|index| index.name.as_str()).collect();
            assert_eq!(
                names,
                ["_id_", "email_1", "createdAt_1", "title_text_body_text", "status_1", "total_-1", "name_1"]
            );
            assert_json(&list.totals, &json!({ "documents": 2, "dataSize": 240, "indexSize": 28_672 }));
        }

        #[test]
        fn sums_the_uses_and_the_sizes_of_two_shards_and_lists_the_members() {
            let list = parsed(&[
                json!([status_index()]),
                json!([
                    stat(300.0, "2026-03-01T00:00:00Z", "db1:27018", Some("shard01")),
                    stat(500.0, "2026-03-05T00:00:00Z", "db2:27018", Some("shard02")),
                ]),
                json!([storage(1_048_576.0, "shard01", &[]), storage(2_097_152.0, "shard02", &[])]),
            ]);
            let index = &list.indexes[0];
            assert_eq!(index.uses, Some(800.0));
            assert_eq!(index.size, Some(3_145_728.0));
            let members: Vec<Json> = index
                .members
                .iter()
                .flatten()
                .map(|member| json!({ "shard": member.shard, "host": member.host, "uses": member.uses }))
                .collect();
            assert_eq!(
                members,
                [
                    json!({ "shard": "shard01", "host": "db1:27018", "uses": 300.0 }),
                    json!({ "shard": "shard02", "host": "db2:27018", "uses": 500.0 }),
                ]
            );
        }

        #[test]
        fn gives_since_the_most_recent_start_of_the_counters() {
            let list = parsed(&[
                json!([status_index()]),
                json!([
                    stat(1.0, "2026-03-01T00:00:00Z", "db1:27017", None),
                    stat(1.0, "2026-03-05T00:00:00Z", "db2:27017", None),
                ]),
                json!([]),
            ]);
            assert_eq!(list.indexes[0].since, Some(date_parse("2026-03-05T00:00:00Z")));
        }

        #[test]
        fn marks_building_without_a_progress_for_a_user_without_the_inprog_privilege() {
            let list = parsed(&[
                json!([status_index()]),
                json!([]),
                json!([storage(4096.0, "shard01", &["status_1"])]),
                failed("not authorized on admin"),
            ]);
            assert!(list.indexes[0].building);
            assert!(list.indexes[0].progress.is_none());
        }

        #[test]
        fn returns_the_indexes_with_no_size_and_unknown_totals_when_coll_stats_fails_and_no_error() {
            let replies = recorded_replies();
            let list = parsed(&[
                replies[0].clone(),
                replies[1].clone(),
                json!({ "ok": 0, "errmsg": "not authorized", "code": 13 }),
            ]);
            assert_eq!(list.indexes.len(), 7);
            assert!(list.indexes.iter().all(|index| index.size.is_none()));
            assert_json(&list.totals, &json!({}));
            match parse_list(&[failed("not authorized on shop")]) {
                Ok(_) => panic!("the list did not fail"),
                Err(failure) => assert!(failure.message.contains("not authorized on shop")),
            }
        }

        #[test]
        fn adds_an_index_being_built_that_get_indexes_does_not_list_marked_building() {
            let building = merged(stat(0.0, "2026-03-05T00:00:00Z", "db1:27017", None), &json!({ "building": true }));
            let list = parsed(&[json!([]), json!([building]), json!([])]);
            let names: Vec<(&str, bool)> =
                list.indexes.iter().map(|index| (index.name.as_str(), index.building)).collect();
            assert_eq!(names, [("status_1", true)]);
        }
    }
}
