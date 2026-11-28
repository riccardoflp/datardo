//! Ported from `src/features/tree/refresh.ts`
//! Feature: tree.refresh
//!
//! Reads again what the tree shows, for the whole connection or for one database: the databases, and for each
//! database that is expanded what is under it (its collections, or the first keys of its scan from the cursor `0`). A
//! database that is collapsed is not read; the open tabs are not read again. The read goes on in the core (D84): once
//! the lists of collections have arrived and been sent, their counts are read in a second call (`tree.count`); a scan
//! goes on call after call in its own read (`tree.scan-namespaces`).

use super::scan_namespaces::{self, ScanPage, after_page, cancelled, fresh_scan};
use super::types::DatabaseContents;
use super::types::{Loadable, ScanState, Scanning, TreeIsland, arg, text_arg, whole_arg};
use super::{count, list_collections, list_databases, redis_databases};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Context, ContinuingRead, Decided, FailedRequests, NO_DANGER, Plan, ReadFeature, ReadNext, ReadRequest,
    ReadStart, ReadStep, Reply, Undo, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::{js_number_text, string_to_number};
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::target::Target;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Feature: tree.refresh, as the runner starts it: the reads of the tree, then the counts of the collections listed.
pub const REFRESH: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "tree.refresh", request: call_request, parse: call_parse, after: None },
    next,
};

/// What is refreshed: the whole connection, or one database of it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RefreshScope {
    /// The whole connection.
    Connection,
    /// A MongoDB database.
    Database {
        /// Its name.
        database: String,
    },
    /// A Redis database.
    RedisDatabase {
        /// Its number.
        #[serde(serialize_with = "serialize_js_number")]
        database: f64,
    },
}

/// The reads of the tree a refresh makes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum TreeReadName {
    /// The databases of a MongoDB connection.
    #[serde(rename = "tree.list-databases")]
    ListDatabases,
    /// What a MongoDB database holds.
    #[serde(rename = "tree.list-collections")]
    ListCollections,
    /// The databases of a Redis connection.
    #[serde(rename = "tree.redis-databases")]
    RedisDatabases,
    /// A scan of a Redis database.
    #[serde(rename = "tree.scan-namespaces")]
    ScanNamespaces,
}

/// One read a refresh makes, as the window could also start it on its own.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TreeRead {
    /// The read.
    pub read: TreeReadName,
    /// Its arguments.
    pub args: Json,
}

/// The databases of a MongoDB tree that are expanded, by the identifiers of their nodes.
fn expanded_mongo(island: &TreeIsland) -> Vec<Json> {
    island.expanded.iter().filter_map(|id| id.strip_prefix("database:")).map(|name| json!(name)).collect()
}

fn expanded_redis(island: &TreeIsland) -> Vec<Json> {
    island
        .expanded
        .iter()
        .filter_map(|id| id.strip_prefix("redis-database:"))
        .map(string_to_number)
        .filter(|number| number.is_finite() && number.fract() == 0.0)
        .map(datardo_shared::json::js_number)
        .collect()
}

/// The arguments of a refresh of a connection's tree island: `{ connection, engine, scope, expanded, fallback }`.
#[must_use]
pub fn refresh_args(state: &AppState, island: &TreeIsland, connection: &ConnectionId, scope: &RefreshScope) -> Json {
    let engine = saved_connection(&state.connections, connection).map_or(EngineName::Mongodb, |view| view.saved.engine);
    let fallback = text_arg(&list_databases::list_databases_args(state, connection), "fallback", "test");
    let expanded = if engine == EngineName::Mongodb { expanded_mongo(island) } else { expanded_redis(island) };
    let in_scope: Vec<Json> = match scope {
        RefreshScope::Connection => expanded,
        RefreshScope::Database { database } => expanded.into_iter().filter(|each| each == database).collect(),
        RefreshScope::RedisDatabase { database } => {
            expanded.into_iter().filter(|each| each.as_f64() == Some(*database)).collect()
        }
    };
    json!({ "connection": connection, "engine": engine, "scope": scope, "expanded": in_scope, "fallback": fallback })
}

/// The scope of a refresh, from its arguments or those of a control that starts it: the whole connection by default.
#[must_use]
pub fn scope_of(args: &Json) -> RefreshScope {
    let scope = arg(args, "scope").unwrap_or(&Json::Null);
    let kind = arg(scope, "kind").and_then(Json::as_str);
    let database = arg(scope, "database");
    match (kind, database) {
        (Some("database"), Some(Json::String(database))) => RefreshScope::Database { database: database.clone() },
        (Some("redis-database"), Some(Json::Number(number))) => {
            number.as_f64().map_or(RefreshScope::Connection, |database| RefreshScope::RedisDatabase { database })
        }
        _ => RefreshScope::Connection,
    }
}

fn engine_of(args: &Json) -> EngineName {
    if arg(args, "engine").and_then(Json::as_str) == Some("redis") { EngineName::Redis } else { EngineName::Mongodb }
}

fn expanded_of(args: &Json) -> Vec<Json> {
    arg(args, "expanded")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter(|each| each.is_string() || each.is_number()).cloned().collect())
        .unwrap_or_default()
}

/// The reads of a refresh, in order: the databases for the whole connection, then each expanded database.
#[must_use]
pub fn refresh_reads(args: &Json) -> Vec<TreeRead> {
    let connection = text_arg(args, "connection", "");
    let whole = scope_of(args) == RefreshScope::Connection;
    let (databases, under): (TreeRead, Vec<TreeRead>) = if engine_of(args) == EngineName::Mongodb {
        let databases = TreeRead {
            read: TreeReadName::ListDatabases,
            args: json!({ "connection": connection, "fallback": text_arg(args, "fallback", "test") }),
        };
        let under = expanded_of(args)
            .into_iter()
            .map(|database| TreeRead {
                read: TreeReadName::ListCollections,
                args: json!({ "connection": connection, "database": database }),
            })
            .collect();
        (databases, under)
    } else {
        let databases = TreeRead { read: TreeReadName::RedisDatabases, args: json!({ "connection": connection }) };
        let under = expanded_of(args)
            .into_iter()
            .map(|database| TreeRead {
                read: TreeReadName::ScanNamespaces,
                args: json!({ "connection": connection, "database": database, "cursor": "0" }),
            })
            .collect();
        (databases, under)
    };
    if whole { std::iter::once(databases).chain(under).collect() } else { under }
}

/// The request of one read of a refresh.
fn read_request(read: &TreeRead, context: &Context) -> ReadRequest {
    match read.read {
        TreeReadName::ListDatabases => list_databases::request(context, &read.args),
        TreeReadName::ListCollections => list_collections::request(context, &read.args),
        TreeReadName::RedisDatabases => redis_databases::request(context, &read.args),
        TreeReadName::ScanNamespaces => scan_namespaces::request(context, &read.args),
    }
}

/// The result of one read of a refresh, as JSON.
fn read_parse(read: &TreeRead, replies: &[Reply]) -> Decided<Json> {
    match read.read {
        TreeReadName::ListDatabases => Ok(to_json(&list_databases::parse(replies, &read.args))),
        TreeReadName::ListCollections => list_collections::parse(replies, &read.args).map(|value| to_json(&value)),
        TreeReadName::RedisDatabases => redis_databases::parse(replies, &read.args).map(|value| to_json(&value)),
        TreeReadName::ScanNamespaces => scan_namespaces::parse(replies, &read.args).map(|value| to_json(&value)),
    }
}

/// How many requests a read sends: every read of the tree sends one, `tree.redis-databases` two.
fn request_count(read: &TreeRead) -> usize {
    if read.read == TreeReadName::RedisDatabases { redis_databases::redis_databases_requests().len() } else { 1 }
}

/// Feature: tree.refresh — the requests of every read of [`refresh_reads`], one after the other. A connection that is
/// not connected is connected first (`connection.connect`), which reads the tree anew.
///
/// # Errors
/// None: every read of the tree builds its request.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    if connection_state(&context.state.connections, &connection) != ConnectionStateName::Connected {
        let target = Target::Connection { connection: connection.clone() };
        return Ok(ReadStart::Outcome(run(Plan {
            title: "Refresh the tree".to_owned(),
            steps: Vec::new(),
            danger: NO_DANGER,
            touches: None,
            undo: Undo::Cannot { cannot: "Nothing is changed.".to_owned() },
            publishes: false,
            after: vec![After::Start {
                feature: FeatureId::from("connection.connect"),
                target,
                args: Some(json!({ "connection": connection })),
            }],
        })));
    }
    let requests = refresh_reads(args)
        .iter()
        .flat_map(|read| match read_request(read, context) {
            ReadRequest::Engine { requests, .. } => requests,
            ReadRequest::App { .. } => Vec::new(),
        })
        .collect();
    // A read that fails is a failure under its node; the other reads of the refresh go on (`parse`).
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: Some(FailedRequests::AreReplies) }))
}

/// What one read of a refresh gave: its result, or the message of its failure.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RefreshedRead {
    /// The read.
    pub read: TreeRead,
    /// Its result.
    pub result: Loadable<Json>,
}

/// Feature: tree.refresh — the result of each read, in the order of [`refresh_reads`], from the replies split back
/// by read. A read that failed is a failure with its message; the others are not touched by it.
#[must_use]
pub fn parse(replies: &[Reply], args: &Json) -> Vec<RefreshedRead> {
    let mut at = 0;
    refresh_reads(args)
        .into_iter()
        .map(|read| {
            let count = request_count(&read);
            let own = replies.get(at..).unwrap_or_default();
            let own = own.get(..count).unwrap_or(own);
            at += count;
            // A read that failed becomes the message shown under its node (`tree.node-states`); the others go on.
            let result = match read_parse(&read, own) {
                Ok(value) => Loadable::Loaded { value },
                Err(failure) => Loadable::Failed { message: failure.message },
            };
            RefreshedRead { read, result }
        })
        .collect()
}

#[allow(clippy::unnecessary_wraps)]
fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse(replies, args)))
}

/// Whether a call of the refresh is the second, the counts of the collections listed (`step: "counts"`).
fn is_counts(args: &Json) -> bool {
    args.get("step").and_then(Json::as_str) == Some("counts")
}

/// The databases whose counts the second call reads, as `tree.count` is started with: `{ connection, database,
/// collections }`.
fn counted_of(args: &Json) -> Vec<Json> {
    args.get("counted").and_then(Json::as_array).cloned().unwrap_or_default()
}

/// Feature: tree.refresh — a call: the reads of [`refresh_reads`], or the counts of the collections they listed.
///
/// # Errors
/// As [`request`].
pub fn call_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    if !is_counts(args) {
        return request(context, args);
    }
    let requests = counted_of(args)
        .iter()
        .flat_map(|each| match count::request(context, each) {
            ReadRequest::Engine { requests, .. } => requests,
            ReadRequest::App { .. } => Vec::new(),
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: Some(FailedRequests::AreReplies) }))
}

/// Feature: tree.refresh — what a call gave: the result of each read, or the counts that arrived, by database.
///
/// # Errors
/// Never.
pub fn call_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if !is_counts(args) {
        return parse_json(replies, args);
    }
    let mut at = 0;
    let mut counts = serde_json::Map::new();
    for each in counted_of(args) {
        let sent = each.get("collections").and_then(Json::as_array).map_or(0, Vec::len).min(count::MOST_COUNTED);
        let own = replies.get(at..).unwrap_or_default();
        let own = own.get(..sent).unwrap_or(own);
        at += sent;
        let database = text_arg(&each, "database", "");
        counts.insert(database, to_json(&count::parse(own, &each)));
    }
    Ok(Json::Object(counts))
}

/// Feature: tree.refresh — what a call sends and what follows it. The first sends the result of each read
/// (`step: "reads"`, `results`); when it listed collections, a second call reads their counts and sends them by
/// database (`step: "counts"`, `counts`). Each delta carries `call`, from 1, and the window's `refreshRun`.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let call = args.get("call").and_then(Json::as_f64).unwrap_or(1.0);
    let mut delta = serde_json::Map::new();
    delta.insert("call".to_owned(), js_number(call));
    if let Some(run) = args.get("refreshRun") {
        delta.insert("refreshRun".to_owned(), run.clone());
    }
    if is_counts(args) {
        delta.insert("step".to_owned(), Json::from("counts"));
        delta.insert("counts".to_owned(), result.clone());
        return ReadStep { delta: Json::Object(delta), next: ReadNext::End };
    }
    delta.insert("step".to_owned(), Json::from("reads"));
    delta.insert("results".to_owned(), result.clone());
    let results: Vec<RefreshedRead> = serde_json::from_value(result.clone()).unwrap_or_default();
    let connection = text_arg(args, "connection", "");
    let counted: Vec<Json> = results
        .iter()
        .filter(|each| each.read.read == TreeReadName::ListCollections)
        .filter_map(|each| match &each.result {
            Loadable::Loaded { value } => {
                let contents: DatabaseContents = serde_json::from_value(value.clone()).ok()?;
                let collections = count::counted_collections(&contents);
                let database = text_arg(&each.read.args, "database", "");
                (!collections.is_empty())
                    .then(|| json!({ "connection": connection, "database": database, "collections": collections }))
            }
            _ => None,
        })
        .collect();
    let next = if counted.is_empty() {
        ReadNext::End
    } else {
        let mut following = args.as_object().cloned().unwrap_or_default();
        following.insert("step".to_owned(), Json::from("counts"));
        following.insert("counted".to_owned(), Json::Array(counted));
        following.insert("call".to_owned(), js_number(call + 1.0));
        ReadNext::Continue(Json::Object(following))
    };
    ReadStep { delta: Json::Object(delta), next }
}

/// What a read of the tree changes in the island: the databases, what one database holds, or its scan.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Slot {
    MongoDatabases,
    Contents(String),
    RedisDatabases,
    Scan(String),
}

fn slot_of(read: &TreeRead) -> Slot {
    match read.read {
        TreeReadName::ListDatabases => Slot::MongoDatabases,
        TreeReadName::ListCollections => Slot::Contents(text_arg(&read.args, "database", "")),
        TreeReadName::RedisDatabases => Slot::RedisDatabases,
        TreeReadName::ScanNamespaces => Slot::Scan(js_number_text(whole_arg(&read.args, "database", 0.0))),
    }
}

/// A loadable being read again: what was read stays shown meanwhile.
fn reading<T: Clone>(loadable: Option<&Loadable<T>>, now: f64) -> Loadable<T> {
    let previous = match loadable {
        Some(Loadable::Loaded { value }) => Some(value.clone()),
        Some(Loadable::Loading { previous, .. }) => previous.clone(),
        _ => None,
    };
    Loadable::Loading { since: now, previous }
}

/// A loadable whose read did not end with a result: failed with the message, or back to what was shown before.
fn unread<T: Clone>(loadable: Option<&Loadable<T>>, message: Option<&str>) -> Loadable<T> {
    if let Some(message) = message {
        return Loadable::Failed { message: message.to_owned() };
    }
    match loadable {
        Some(Loadable::Loading { previous: Some(previous), .. }) => Loadable::Loaded { value: previous.clone() },
        Some(Loadable::Loading { previous: None, .. }) | None => Loadable::Idle,
        Some(other) => other.clone(),
    }
}

/// How a slot of the island changes.
enum Change<'a> {
    /// It is being read, since `now`.
    Reading(f64),
    /// Its read gave this result.
    Refreshed(&'a Loadable<Json>),
    /// Its read ended without a result, with this message or none.
    NotRefreshed(Option<&'a str>),
}

impl Change<'_> {
    fn loadable<T: Clone + DeserializeOwned>(&self, before: Option<&Loadable<T>>) -> Loadable<T> {
        match self {
            Self::Reading(now) => reading(before, *now),
            Self::Refreshed(Loadable::Loaded { value }) => match T::deserialize(value) {
                Ok(value) => Loadable::Loaded { value },
                Err(error) => Loadable::Failed { message: error.to_string() },
            },
            Self::Refreshed(Loadable::Failed { message }) => unread(before, Some(message)),
            Self::Refreshed(_) => unread(before, Some("")),
            Self::NotRefreshed(message) => unread(before, *message),
        }
    }

    fn scan(&self, before: Option<&ScanState>) -> ScanState {
        let before_scan = || before.map_or_else(fresh_scan, |state| state.scan.clone());
        match self {
            Self::Reading(now) => {
                ScanState { scan: fresh_scan(), scanning: Some(Scanning { since: *now }), failed: None }
            }
            Self::Refreshed(Loadable::Loaded { value }) => match ScanPage::deserialize(value) {
                Ok(page) => {
                    let scan = after_page(&fresh_scan(), &page);
                    let since = before.and_then(|state| state.scanning).map_or(0.0, |scanning| scanning.since);
                    let scanning = scan.ended.is_none().then_some(Scanning { since });
                    ScanState { scan, scanning, failed: None }
                }
                Err(error) => ScanState { scan: before_scan(), scanning: None, failed: Some(error.to_string()) },
            },
            Self::Refreshed(result) => {
                let failed = match result {
                    Loadable::Failed { message } => Some(message.clone()),
                    _ => None,
                };
                ScanState { scan: before_scan(), scanning: None, failed }
            }
            Self::NotRefreshed(message) => {
                ScanState { scan: cancelled(&before_scan()), scanning: None, failed: message.map(str::to_owned) }
            }
        }
    }
}

/// The island with one slot changed.
fn with_slot(mut island: TreeIsland, slot: &Slot, change: &Change<'_>) -> TreeIsland {
    match slot {
        Slot::MongoDatabases => island.mongodb.databases = change.loadable(Some(&island.mongodb.databases)),
        Slot::Contents(database) => {
            let contents = change.loadable(island.mongodb.contents.get(database));
            island.mongodb.contents.insert(database.clone(), contents);
        }
        Slot::RedisDatabases => island.redis.databases = change.loadable(Some(&island.redis.databases)),
        Slot::Scan(database) => {
            let scan = change.scan(island.redis.scans.get(database));
            island.redis.scans.insert(database.clone(), scan);
        }
    }
    island
}

/// The island while the reads of a refresh are made: each one being read, with what it showed kept meanwhile; a scan
/// forgets the keys it had seen and starts again from the cursor `0`. A refresh of the whole connection forgets what
/// the collapsed databases held: it is read when each one is next expanded.
#[must_use]
pub fn while_refreshing(island: &TreeIsland, reads: &[TreeRead], now: f64) -> TreeIsland {
    let slots: Vec<Slot> = reads.iter().map(slot_of).collect();
    let whole = slots.contains(&Slot::MongoDatabases) || slots.contains(&Slot::RedisDatabases);
    let mut kept = island.clone();
    if whole {
        kept.mongodb.contents.retain(|database, _| slots.contains(&Slot::Contents(database.to_owned())));
        kept.redis.scans.retain(|database, _| slots.contains(&Slot::Scan(database.to_owned())));
    }
    slots.iter().fold(kept, |changed, slot| with_slot(changed, slot, &Change::Reading(now)))
}

/// The island once the reads of a refresh answered: each result, or the message of its failure, under its node. A
/// scan that has not reached the end of its run stays scanning: its next call goes on from the cursor kept.
#[must_use]
pub fn refreshed(island: &TreeIsland, results: &[RefreshedRead]) -> TreeIsland {
    results.iter().fold(island.clone(), |changed, each| {
        with_slot(changed, &slot_of(&each.read), &Change::Refreshed(&each.result))
    })
}

/// The island when a refresh ended without results (cancelled, or connecting first): each read fails with `message`
/// when there is one, or shows again what it showed before; a scan keeps what it saw and offers **Load more**.
#[must_use]
pub fn not_refreshed(island: &TreeIsland, reads: &[TreeRead], message: Option<&str>) -> TreeIsland {
    reads
        .iter()
        .fold(island.clone(), |changed, read| with_slot(changed, &slot_of(read), &Change::NotRefreshed(message)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{bytes_value, context_of, default_state, failed, recorded, redis_connection, state_of};
    use crate::tree::types::{DatabaseContents, ScanEnd, fresh_island};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::Outcome;

    fn local() -> ConnectionId {
        ConnectionId::from("c-local")
    }

    fn island() -> TreeIsland {
        TreeIsland {
            expanded: ["database:shop", "database:media", "collection:shop.orders"].map(str::to_owned).to_vec(),
            ..fresh_island()
        }
    }

    fn reads_json(reads: &[TreeRead]) -> Json {
        to_json(reads)
    }

    mod tree_refresh {
        use super::*;

        #[test]
        fn for_the_whole_connection_reads_the_databases_then_what_is_under_each_expanded_database_a_collapsed_one_is_not_read()
         {
            let args = refresh_args(&default_state(), &island(), &local(), &RefreshScope::Connection);
            assert_eq!(
                reads_json(&refresh_reads(&args)),
                json!([
                    { "read": "tree.list-databases", "args": { "connection": "c-local", "fallback": "app" } },
                    { "read": "tree.list-collections", "args": { "connection": "c-local", "database": "shop" } },
                    { "read": "tree.list-collections", "args": { "connection": "c-local", "database": "media" } },
                ])
            );
        }

        #[test]
        fn refreshing_one_database_reads_nothing_about_the_others() {
            let scope = RefreshScope::Database { database: "shop".into() };
            let args = refresh_args(&default_state(), &island(), &local(), &scope);
            assert_eq!(
                reads_json(&refresh_reads(&args)),
                json!([{ "read": "tree.list-collections", "args": { "connection": "c-local", "database": "shop" } }])
            );
        }

        #[test]
        fn redis_refreshing_a_database_scans_it_again_from_the_cursor_0() {
            let cache = redis_connection(json!({}));
            let state = state_of(std::slice::from_ref(&cache), "connected");
            let expanded = TreeIsland {
                expanded: vec!["redis-database:0".to_owned(), "redis-database:2".to_owned()],
                ..fresh_island()
            };
            let scope = RefreshScope::RedisDatabase { database: 2.0 };
            let args = refresh_args(&state, &expanded, &cache.saved.id, &scope);
            assert_eq!(
                reads_json(&refresh_reads(&args)),
                json!([{ "read": "tree.scan-namespaces", "args": { "connection": "c-cache", "database": 2, "cursor": "0" } }])
            );
            let whole = refresh_reads(&refresh_args(&state, &expanded, &cache.saved.id, &RefreshScope::Connection));
            assert_eq!(
                whole.iter().map(|each| each.read).collect::<Vec<_>>(),
                [TreeReadName::RedisDatabases, TreeReadName::ScanNamespaces, TreeReadName::ScanNamespaces]
            );
        }

        #[test]
        fn sends_the_requests_of_every_read_one_after_the_other() {
            let args = refresh_args(&default_state(), &island(), &local(), &RefreshScope::Connection);
            let read = request(&context_of("tree.refresh", default_state()), &args);
            let (requests, failed_requests) = match read {
                Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests })) => {
                    (requests, failed_requests)
                }
                _ => (Vec::new(), None),
            };
            let methods: Vec<&str> = requests
                .iter()
                .map(|each| match &each.request {
                    EngineRequest::Mongodb(mongo) => mongo.method.as_str(),
                    EngineRequest::Redis(_) => "",
                })
                .collect();
            assert_eq!(methods, ["runCommand", "listCollections", "listCollections"]);
            assert_eq!(failed_requests, Some(FailedRequests::AreReplies));
        }

        #[test]
        fn refreshing_a_connection_that_is_not_connected_connects_it_first() {
            let state = state_of(&[crate::tree::testing::mongo_connection(json!({}))], "not-connected");
            let args = refresh_args(&state, &island(), &local(), &RefreshScope::Connection);
            let outcome = request(&context_of("tree.refresh", state), &args);
            let plan = match outcome {
                Ok(ReadStart::Outcome(Outcome::Run { plan })) => Some(plan),
                _ => None,
            };
            assert_eq!(
                plan.as_ref().map(|plan| to_json(&plan.after)).unwrap_or_default(),
                json!([{
                    "kind": "start",
                    "feature": "connection.connect",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": { "connection": "c-local" },
                }])
            );
            assert_eq!(plan.map(|plan| plan.steps.len()), Some(0));
        }

        #[test]
        fn gives_each_read_its_own_result_one_that_fails_does_not_touch_the_others() {
            let args = refresh_args(&default_state(), &island(), &local(), &RefreshScope::Connection);
            let message = "not authorized on media to execute command { listCollections: 1, … }";
            let results = parse(
                &[
                    recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-listDatabases-sizes.json")),
                    recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-tree-listCollections.json")),
                    failed(message),
                ],
                &args,
            );
            let kinds: Vec<Json> =
                results.iter().map(|each| to_json(&each.result).get("kind").cloned().unwrap_or_default()).collect();
            assert_eq!(kinds, [json!("loaded"), json!("loaded"), json!("failed")]);
            assert_eq!(
                results.get(2).map(|each| to_json(&each.result)),
                Some(json!({ "kind": "failed", "message": message }))
            );
        }

        #[test]
        fn goes_on_in_the_core_with_the_counts_of_the_collections_listed_once_their_list_was_sent() {
            let args = refresh_args(&default_state(), &island(), &local(), &RefreshScope::Connection);
            let args = {
                let mut with_run = args.as_object().cloned().unwrap_or_default();
                with_run.insert("refreshRun".to_owned(), json!(3));
                Json::Object(with_run)
            };
            let replies = [
                recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-listDatabases-sizes.json")),
                recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-tree-listCollections.json")),
                failed("not authorized on media"),
            ];
            let context = context_of("tree.refresh", default_state());
            let results = call_parse(&replies, &args).unwrap();
            let step = next(&context, &results, &args);
            assert_eq!(
                (step.delta["step"].clone(), step.delta["call"].clone(), step.delta["refreshRun"].clone()),
                (json!("reads"), json!(1), json!(3))
            );
            assert_eq!(step.delta["results"], results);
            let ReadNext::Continue(counts) = step.next else { panic!("Expected the counts to follow") };
            // Only shop was listed: media failed, and its collections are not counted.
            let counted = counts["counted"].as_array().cloned().unwrap_or_default();
            assert_eq!(counted.len(), 1);
            assert_eq!(counted[0]["database"], "shop");
            let ReadStart::Request(ReadRequest::Engine { requests, .. }) = call_request(&context, &counts).unwrap()
            else {
                panic!("Expected the counts' requests")
            };
            let names: Vec<&str> =
                counted[0]["collections"].as_array().unwrap().iter().filter_map(Json::as_str).collect();
            assert_eq!(requests.len(), names.len());
            assert!(requests.iter().all(
                |each| matches!(&each.request, EngineRequest::Mongodb(sent) if sent.method == "estimatedDocumentCount")
            ));
            let replies: Vec<Reply> = names.iter().enumerate().map(|(at, _)| Reply::Mongo(json!(at * 10))).collect();
            let arrived = call_parse(&replies, &counts).unwrap();
            let last = next(&context, &arrived, &counts);
            assert_eq!((last.delta["step"].clone(), last.delta["call"].clone()), (json!("counts"), json!(2)));
            assert_eq!(last.delta["counts"]["shop"][names[1]], json!(10));
            assert_eq!(last.next, ReadNext::End);
        }

        #[test]
        fn ends_after_the_reads_when_no_collection_was_listed() {
            let args = refresh_args(&default_state(), &fresh_island(), &local(), &RefreshScope::Connection);
            let replies =
                [recorded(include_str!("../../../../test/fixtures/replies/mongodb-8.2-listDatabases-sizes.json"))];
            let results = call_parse(&replies, &args).unwrap();
            assert_eq!(next(&context_of("tree.refresh", default_state()), &results, &args).next, ReadNext::End);
        }

        #[test]
        fn the_args_name_the_engine_of_the_connection_and_its_expanded_databases_only() {
            let args = refresh_args(&default_state(), &island(), &local(), &RefreshScope::Connection);
            assert_eq!(args.get("engine"), Some(&json!("mongodb")));
            assert_eq!(args.get("expanded"), Some(&json!(["shop", "media"])));
        }

        #[test]
        fn the_scope_comes_from_the_args_of_the_control_that_starts_it_anything_else_refreshes_the_whole_connection() {
            assert_eq!(
                scope_of(&json!({ "scope": { "kind": "database", "database": "shop" } })),
                RefreshScope::Database { database: "shop".into() }
            );
            assert_eq!(
                scope_of(&json!({ "scope": { "kind": "redis-database", "database": 3 } })),
                RefreshScope::RedisDatabase { database: 3.0 }
            );
            assert_eq!(scope_of(&json!({ "scope": { "kind": "database", "database": 3 } })), RefreshScope::Connection);
            assert_eq!(scope_of(&Json::Null), RefreshScope::Connection);
        }
    }

    mod tree_refresh_in_the_island {
        use super::*;

        fn shop() -> DatabaseContents {
            serde_json::from_value(
                json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "collection", "system": false }] }),
            )
            .unwrap_or_default()
        }

        fn databases() -> Json {
            json!([{ "name": "shop" }, { "name": "media" }, { "name": "logs" }])
        }

        fn loaded() -> TreeIsland {
            let mut loaded = island();
            loaded.mongodb.databases =
                Loadable::Loaded { value: serde_json::from_value(databases()).unwrap_or_default() };
            loaded.mongodb.contents.insert("shop", Loadable::Loaded { value: shop() });
            loaded.mongodb.contents.insert("logs", Loadable::Loaded { value: DatabaseContents::default() });
            loaded
        }

        fn reads() -> Vec<TreeRead> {
            refresh_reads(&refresh_args(&default_state(), &loaded(), &local(), &RefreshScope::Connection))
        }

        fn result(read: Option<&TreeRead>, result: Json) -> RefreshedRead {
            RefreshedRead {
                read: read.cloned().unwrap_or(TreeRead { read: TreeReadName::ListDatabases, args: Json::Null }),
                result: serde_json::from_value(result).unwrap_or_default(),
            }
        }

        #[test]
        fn while_it_reads_what_was_shown_stays_what_a_collapsed_database_held_is_forgotten() {
            let during = while_refreshing(&loaded(), &reads(), 1000.0);
            assert_eq!(
                to_json(&during.mongodb.databases),
                json!({ "kind": "loading", "since": 1000, "previous": databases() })
            );
            assert_eq!(
                during.mongodb.contents.get("shop").map(to_json),
                Some(json!({ "kind": "loading", "since": 1000, "previous": to_json(&shop()) }))
            );
            assert_eq!(
                during.mongodb.contents.get("media").map(to_json),
                Some(json!({ "kind": "loading", "since": 1000 }))
            );
            assert_eq!(during.mongodb.contents.get("logs"), None);
        }

        #[test]
        fn each_result_goes_under_its_node_a_failed_read_shows_its_message_there_the_others_their_result() {
            let reads = reads();
            let during = while_refreshing(&loaded(), &reads, 1000.0);
            let after = refreshed(
                &during,
                &[
                    result(reads.first(), json!({ "kind": "loaded", "value": [{ "name": "shop" }] })),
                    result(reads.get(1), json!({ "kind": "loaded", "value": to_json(&shop()) })),
                    result(reads.get(2), json!({ "kind": "failed", "message": "not authorized on media" })),
                ],
            );
            assert_eq!(to_json(&after.mongodb.databases), json!({ "kind": "loaded", "value": [{ "name": "shop" }] }));
            assert_eq!(after.mongodb.contents.get("shop"), Some(&Loadable::Loaded { value: shop() }));
            assert_eq!(
                after.mongodb.contents.get("media").map(to_json),
                Some(json!({ "kind": "failed", "message": "not authorized on media" }))
            );
        }

        #[test]
        fn a_refresh_cancelled_shows_again_what_was_shown_one_that_failed_shows_its_message() {
            let reads = reads();
            let during = while_refreshing(&loaded(), &reads, 1000.0);
            let cancelled_one = not_refreshed(&during, &reads, None);
            assert_eq!(cancelled_one.mongodb.contents.get("shop"), Some(&Loadable::Loaded { value: shop() }));
            assert_eq!(cancelled_one.mongodb.contents.get("media"), Some(&Loadable::Idle));
            assert_eq!(
                to_json(&not_refreshed(&during, &reads, Some("connection refused")).mongodb.databases),
                json!({ "kind": "failed", "message": "connection refused" })
            );
        }

        #[test]
        fn redis_a_scan_starts_again_from_the_cursor_0_and_stays_scanning_until_its_run_ends() {
            let cache = redis_connection(json!({}));
            let state = state_of(std::slice::from_ref(&cache), "connected");
            let page = |cursor: &str, keys: &[&str]| ScanPage {
                cursor: cursor.to_owned(),
                keys: crate::tree::testing::bytes(keys),
            };
            let seen = after_page(&fresh_scan(), &page("88", &["old:1"]));
            let mut scanned = TreeIsland { expanded: vec!["redis-database:2".to_owned()], ..fresh_island() };
            scanned.redis.scans.insert("2", ScanState { scan: seen, scanning: None, failed: None });
            let scope = RefreshScope::RedisDatabase { database: 2.0 };
            let scans = refresh_reads(&refresh_args(&state, &scanned, &cache.saved.id, &scope));
            let during = while_refreshing(&scanned, &scans, 500.0);
            assert_eq!(
                during.redis.scans.get("2"),
                Some(&ScanState { scan: fresh_scan(), scanning: Some(Scanning { since: 500.0 }), failed: None })
            );
            let going = refreshed(
                &during,
                &[result(
                    scans.first(),
                    json!({ "kind": "loaded", "value": { "cursor": "12", "keys": [bytes_value("a:1")] } }),
                )],
            );
            let scan = going.redis.scans.get("2");
            assert_eq!(scan.and_then(|state| state.scanning), Some(Scanning { since: 500.0 }));
            assert_eq!(scan.map(|state| state.scan.keys.clone()), Some(crate::tree::testing::bytes(&["a:1"])));
            let ended = refreshed(
                &during,
                &[result(scans.first(), json!({ "kind": "loaded", "value": { "cursor": "0", "keys": [] } }))],
            );
            assert_eq!(
                ended.redis.scans.get("2"),
                Some(&ScanState { scan: after_page(&fresh_scan(), &page("0", &[])), scanning: None, failed: None })
            );
            let message = "LOADING Redis is loading the dataset in memory";
            let stopped = not_refreshed(&during, &scans, Some(message));
            let stopped = stopped.redis.scans.get("2");
            assert_eq!(stopped.and_then(|state| state.scan.ended), Some(ScanEnd::Paused));
            assert_eq!(stopped.and_then(|state| state.failed.as_deref()), Some(message));
        }
    }
}
