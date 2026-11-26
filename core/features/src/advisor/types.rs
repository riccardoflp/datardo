//! Ported from `src/features/advisor/types.ts`
//! What the features of the Index advisor share: the scope of a page, the collections with their indexes as
//! `advisor.read-indexes` returns them, and the advices (glossary, "advice", "scope"). The indexes are read here with
//! their usage and sizes; `index.list` (M22) reads the same for the Indexes section, and these types are the advisor's
//! own until both are built.

use crate::monitor::parts::ejson::record_of;
use crate::monitor::parts::requests::namespace_of;
use crate::monitor::types::{IndexKey, SlowQuery, SuggestedIndex};
use datardo_shared::feature::{Answers, Context};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// The databases a scope of a connection never analyzes.
pub const SKIPPED_DATABASES: [&str; 3] = ["admin", "local", "config"];

/// What a page of the advisor works on: the connection, one database, or one collection (glossary, "scope").
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Scope {
    /// The whole connection.
    Connection,
    /// One database.
    Database {
        /// The database.
        database: String,
    },
    /// One collection.
    Collection {
        /// Its database.
        database: String,
        /// The collection.
        collection: String,
    },
}

/// An index of a collection, as the advisor needs it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorIndex {
    /// Its name.
    pub name: String,
    /// Its keys, in order.
    pub key: IndexKey,
    /// Whether it is unique.
    pub unique: bool,
    /// Whether it is sparse.
    pub sparse: bool,
    /// Whether it is hidden.
    pub hidden: bool,
    /// The seconds of a TTL index.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub expire_after_seconds: Option<f64>,
    /// Its partial filter, as relaxed Extended JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_filter_expression: Option<Json>,
    /// The locale of its collation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    /// Its size in bytes, when `$collStats` gave it.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub size: Option<f64>,
    /// Its uses (`accesses.ops`), when `$indexStats` gave them.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub uses: Option<f64>,
    /// When its uses started being counted (`accesses.since`), in milliseconds since 1970.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub since: Option<f64>,
    /// Whether it is being built.
    pub building: bool,
}

/// A collection of the scope with its indexes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct AdvisorCollection {
    /// Its database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Its indexes, in the server's order.
    pub indexes: Vec<AdvisorIndex>,
    /// Its number of documents (`estimatedDocumentCount`), when it could be read.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub documents: Option<f64>,
}

/// A collection whose indexes could not be read, with the server's message.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FailedCollection {
    /// `shop.orders`.
    pub namespace: String,
    /// The server's message.
    pub message: String,
}

/// One query shape behind an index to create.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorQuery {
    /// The kind of its operations.
    pub kind: String,
    /// The query shape.
    pub shape: String,
    /// The operations, the `getMore` batches left out unless there is nothing else.
    pub operations: u64,
    /// The time of every run, `getMore` batches included.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_millis: f64,
    /// The average run.
    #[serde(serialize_with = "serialize_js_number")]
    pub average_millis: f64,
    /// The documents examined.
    #[serde(serialize_with = "serialize_js_number")]
    pub docs_examined: f64,
    /// The documents returned.
    #[serde(serialize_with = "serialize_js_number")]
    pub returned: f64,
    /// Whether a plan scans the whole collection.
    pub collection_scan: bool,
    /// Whether a run sorted in memory.
    pub in_memory_sort: bool,
    /// The slowest operation of the shape, which **Open** and **Explain** open.
    pub example: SlowQuery,
}

/// The kind of an index to create: `create`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CreateKind {
    /// An index to create.
    #[default]
    Create,
}

/// An index to create.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAdvice {
    /// `create`.
    pub kind: CreateKind,
    /// `create:shop.orders:{ customerId: 1, createdAt: -1 }`.
    pub id: String,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The keys of the index.
    pub keys: SuggestedIndex,
    /// The operations it would serve.
    pub operations: u64,
    /// Their time.
    #[serde(serialize_with = "serialize_js_number")]
    pub total_millis: f64,
    /// The slowest in total first.
    pub queries: Vec<AdvisorQuery>,
}

/// The kind of a redundant index: `redundant`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedundantKind {
    /// A redundant index.
    #[default]
    Redundant,
}

/// An index whose every query another index serves.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RedundantAdvice {
    /// `redundant`.
    pub kind: RedundantKind,
    /// `redundant:shop.orders:status_1`.
    pub id: String,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The redundant index.
    pub index: AdvisorIndex,
    /// The index that serves the same queries.
    pub by: AdvisorIndex,
}

/// The kind of an index no query used: `unused`, or `hidden`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnusedKind {
    /// No query used it.
    Unused,
    /// It is hidden.
    Hidden,
}

impl UnusedKind {
    /// The kind as the identifiers write it: `unused`, `hidden`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unused => "unused",
            Self::Hidden => "hidden",
        }
    }
}

/// An index no query used, or a hidden one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct UnusedAdvice {
    /// `unused` or `hidden`.
    pub kind: UnusedKind,
    /// `unused:shop.orders:status_1`, `hidden:shop.orders:status_1`.
    pub id: String,
    /// Its database.
    pub database: String,
    /// Its collection.
    pub collection: String,
    /// The index.
    pub index: AdvisorIndex,
}

/// One suggestion of the advisor (glossary, "advice"), told apart by its `kind`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Advice {
    /// An index to create.
    Create(Box<CreateAdvice>),
    /// A redundant index.
    Redundant(Box<RedundantAdvice>),
    /// An unused or hidden index.
    Unused(Box<UnusedAdvice>),
}

impl Advice {
    /// Its identifier: `create:shop.orders:{ customerId: 1 }`.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Create(advice) => &advice.id,
            Self::Redundant(advice) => &advice.id,
            Self::Unused(advice) => &advice.id,
        }
    }
}

/// The namespace of a collection: `shop.orders`.
#[must_use]
pub fn collection_namespace(database: &str, collection: &str) -> String {
    namespace_of(database, collection)
}

/// The connection a page of the advisor works on, and how it is now (D14).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name, or its identifier when it is no longer saved.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonObject {
    record_of(answers.get("args")).cloned().unwrap_or_default()
}

/// A text argument, or `None`.
#[must_use]
pub fn text_arg<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    record_of(args)?.get(name)?.as_str()
}

/// A list of texts of the arguments; empty when it is not one.
#[must_use]
pub fn texts_arg<'a>(args: &'a Json, name: &str) -> Vec<&'a str> {
    match record_of(args).and_then(|record| record.get(name)) {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    }
}

/// The connection of a feature: `args.connection`, else its target's, else the current connection.
#[must_use]
pub fn advisor_connection(context: &Context, args: &Json) -> Option<AdvisorConnection> {
    let id = match text_arg(args, "connection") {
        Some(named) => ConnectionId::from(named),
        None => context.target.connection().or(context.state.nav.current.as_ref())?.clone(),
    };
    let saved = saved_connection(&context.state.connections, &id);
    Some(AdvisorConnection {
        name: saved.map_or_else(|| id.to_string(), |saved| saved.saved.name.clone()),
        read_only: saved.is_some_and(|saved| saved.saved.read_only),
        id,
    })
}

/// The scope of `args` (`database`, `collection`), else of the target, else the whole connection.
#[must_use]
pub fn scope_of(context: &Context, args: &Json) -> Scope {
    if let Some(database) = text_arg(args, "database") {
        return match text_arg(args, "collection") {
            None => Scope::Database { database: database.to_owned() },
            Some(collection) => Scope::Collection { database: database.to_owned(), collection: collection.to_owned() },
        };
    }
    match &context.target {
        Target::Collection { database, collection, .. } => {
            Scope::Collection { database: database.clone(), collection: collection.clone() }
        }
        Target::Database { database, .. } => Scope::Database { database: database.clone() },
        _ => Scope::Connection,
    }
}

/// The scope as arguments: `{ database, collection }`, each only when the scope has it.
#[must_use]
pub fn scope_args(scope: &Scope) -> JsonObject {
    let mut args = JsonObject::new();
    match scope {
        Scope::Connection => {}
        Scope::Database { database } => {
            args.insert("database".to_owned(), Json::String(database.clone()));
        }
        Scope::Collection { database, collection } => {
            args.insert("database".to_owned(), Json::String(database.clone()));
            args.insert("collection".to_owned(), Json::String(collection.clone()));
        }
    }
    args
}
