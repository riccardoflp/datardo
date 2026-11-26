//! Ported from `src/features/advisor/parts/reading.ts`
//! The reads `advisor.show` sends when the page opens, on **Refresh** and after an action of the page that ran: the
//! calls of `advisor.read-indexes`, in order, then `advisor.read-slow-operations` once, each with its arguments. Each
//! call is given what the previous ones answered ([`AnalysisProgress`]); [`next_read`] says what follows, and nothing
//! once the analysis has every reply.

use crate::advisor::read_indexes::{
    IndexBatch, IndexesReply, ListedCollections, ScopeIndexes, collection_batches, scope_indexes,
};
use crate::advisor::read_slow_operations::ScopeSlowOperations;
use crate::advisor::types::{Scope, collection_namespace};
use datardo_shared::feature::ReadNeed;
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the reads have answered so far.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct AnalysisProgress {
    /// The databases of the connection, once the step `databases` answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<String>>,
    /// What the step `collections` gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<ListedCollections>,
    /// What each call of the step `indexes` gave, in order.
    pub indexes: Vec<IndexBatch>,
    /// What `advisor.read-slow-operations` gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slow: Option<ScopeSlowOperations>,
}

/// What the reads gave: the indexes and the slow operations, or the message of a failure to list the collections.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AnalysisRead {
    /// Every read answered.
    Read {
        /// The indexes.
        indexes: ScopeIndexes,
        /// The slow operations.
        slow: ScopeSlowOperations,
    },
    /// The collections could not be listed.
    Failed {
        /// The server's message.
        message: String,
    },
}

/// Nothing answered yet.
pub const NOTHING_READ: AnalysisProgress =
    AnalysisProgress { databases: None, listed: None, indexes: Vec::new(), slow: None };

/// What the reads are for: the connection, its scope, and its default database when listing is refused.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AnalysisInput {
    /// The connection.
    pub connection: ConnectionId,
    /// The scope of the page.
    pub scope: Scope,
    /// The database read when the databases cannot be listed.
    pub fallback: String,
}

fn need(key: &str, read: &str, args: Json) -> ReadNeed {
    ReadNeed { key: key.to_owned(), read: FeatureId::from(read), args }
}

fn databases_of_scope<'a>(input: &'a AnalysisInput, progress: &'a AnalysisProgress) -> Option<Vec<&'a str>> {
    match &input.scope {
        Scope::Connection => {
            progress.databases.as_ref().map(|databases| databases.iter().map(String::as_str).collect())
        }
        Scope::Database { database } | Scope::Collection { database, .. } => Some(vec![database.as_str()]),
    }
}

/// The indexes read once every call has answered, or `None` before.
#[must_use]
pub fn indexes_read(input: &AnalysisInput, progress: &AnalysisProgress) -> Option<ScopeIndexes> {
    let databases = databases_of_scope(input, progress)?;
    let listed = progress.listed.as_ref()?;
    let batches = collection_batches(&listed.collections);
    if progress.indexes.len() < batches.len() {
        return None;
    }
    let databases: Vec<String> = databases.into_iter().map(str::to_owned).collect();
    Some(scope_indexes(&databases, listed, &progress.indexes))
}

/// The arguments of `advisor.read-slow-operations` for the indexes read.
#[must_use]
pub fn slow_operations_args(connection: &ConnectionId, indexes: &ScopeIndexes) -> Json {
    let collections: Vec<String> =
        indexes.collections.iter().map(|each| collection_namespace(&each.database, &each.collection)).collect();
    json!({
        "connection": connection,
        "databases": indexes.databases,
        "profiled": indexes.profiled,
        "collections": collections,
    })
}

/// The next read of the analysis: the calls of `advisor.read-indexes`, then `advisor.read-slow-operations`, the last;
/// nothing once it answered, or once the collections could not be listed. Nothing is read on a timer: the page asks
/// again only when it opens, on **Refresh**, and after an action of the page that ran, from [`NOTHING_READ`].
#[must_use]
pub fn next_read(input: &AnalysisInput, progress: &AnalysisProgress) -> Option<ReadNeed> {
    let connection = &input.connection;
    let Some(databases) = databases_of_scope(input, progress) else {
        return Some(need(
            "databases",
            "advisor.read-indexes",
            json!({ "connection": connection, "step": "databases", "fallback": input.fallback }),
        ));
    };
    let Some(listed) = progress.listed.as_ref() else {
        let mut args = json!({ "connection": connection, "step": "collections", "databases": databases });
        if let (Scope::Collection { collection, .. }, Some(fields)) = (&input.scope, args.as_object_mut()) {
            fields.insert("collection".to_owned(), Json::String(collection.clone()));
        }
        return Some(need("collections", "advisor.read-indexes", args));
    };
    if listed.error.is_some() || progress.slow.is_some() {
        return None;
    }
    if let Some(batch) = collection_batches(&listed.collections).get(progress.indexes.len()) {
        return Some(need(
            "indexes",
            "advisor.read-indexes",
            json!({ "connection": connection, "step": "indexes", "collections": batch }),
        ));
    }
    let indexes = indexes_read(input, progress)?;
    Some(need("slow", "advisor.read-slow-operations", slow_operations_args(connection, &indexes)))
}

/// The progress once a reply of `advisor.read-indexes` arrived.
#[must_use]
pub fn with_reply(progress: AnalysisProgress, reply: IndexesReply) -> AnalysisProgress {
    match reply {
        IndexesReply::Databases { databases } => AnalysisProgress { databases: Some(databases), ..progress },
        IndexesReply::Collections(listed) => AnalysisProgress { listed: Some(listed), ..progress },
        IndexesReply::Indexes(batch) => {
            let mut indexes = progress.indexes;
            indexes.push(batch);
            AnalysisProgress { indexes, ..progress }
        }
    }
}

/// The progress once the reply of `advisor.read-slow-operations` arrived.
#[must_use]
pub fn with_slow_operations(progress: AnalysisProgress, slow: ScopeSlowOperations) -> AnalysisProgress {
    AnalysisProgress { slow: Some(slow), ..progress }
}

/// What the page shows once every read answered, or `None` before.
#[must_use]
pub fn analysis_of(input: &AnalysisInput, progress: &AnalysisProgress) -> Option<AnalysisRead> {
    if let Some(message) = progress.listed.as_ref().and_then(|listed| listed.error.clone()) {
        return Some(AnalysisRead::Failed { message });
    }
    let indexes = indexes_read(input, progress)?;
    let slow = progress.slow.clone()?;
    Some(AnalysisRead::Read { indexes, slow })
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/show.test.ts` whose subject is the reads.

    mod advisor_show {
        use super::super::*;
        use crate::advisor::read_indexes::CollectionName;
        use crate::advisor::read_slow_operations::LogSource;
        use crate::advisor::read_slow_operations::ProfilerSource;
        use crate::advisor::show::{AdvisorPageState, view};
        use crate::advisor::testing::{MEGABYTE, collection_of, id_index, index};
        use crate::advisor::testing::{indexes_of, shop, state_of};
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::local;

        fn input() -> AnalysisInput {
            AnalysisInput {
                connection: local().saved.id,
                scope: Scope::Database { database: "shop".to_owned() },
                fallback: "test".to_owned(),
            }
        }

        fn slow_of() -> ScopeSlowOperations {
            ScopeSlowOperations {
                operations: vec![],
                profilers: vec![ProfilerSource {
                    database: "shop".to_owned(),
                    level: Some(1.0),
                    operations: 0,
                    error: None,
                }],
                log: LogSource::Read { operations: 0 },
                threshold: Some(100.0),
                oldest: None,
            }
        }

        #[test]
        fn nothing_is_read_again_until_refresh_or_an_action_of_the_page_that_ran() {
            let orders = collection_of(
                "shop.orders",
                vec![id_index(), index("status_1", &json!({ "status": 1 }), &json!({ "size": MEGABYTE }))],
            );
            let mut progress = with_reply(
                NOTHING_READ,
                IndexesReply::Collections(ListedCollections {
                    collections: vec![CollectionName { database: "shop".to_owned(), collection: "orders".to_owned() }],
                    profiled: vec![],
                    error: None,
                }),
            );
            progress = with_reply(
                progress,
                IndexesReply::Indexes(IndexBatch { collections: vec![orders.clone()], failed: vec![] }),
            );
            assert_eq!(next_read(&input(), &progress).map(|need| need.key), Some("slow".to_owned()));
            progress = with_slow_operations(progress, slow_of());
            assert_eq!(next_read(&input(), &progress), None);
            assert_match(
                &analysis_of(&input(), &progress),
                &json!({ "kind": "read", "indexes": { "collections": [orders] } }),
            );
        }

        #[test]
        fn when_the_collections_cannot_be_listed_the_server_s_message_takes_the_place_of_the_lists() {
            let progress = with_reply(
                NOTHING_READ,
                IndexesReply::Collections(ListedCollections {
                    collections: vec![],
                    profiled: vec![],
                    error: Some("not authorized".to_owned()),
                }),
            );
            assert_eq!(next_read(&input(), &progress), None);
            assert_json(&analysis_of(&input(), &progress), &json!({ "kind": "failed", "message": "not authorized" }));
            let shown = view(&AdvisorPageState {
                read: Some(AnalysisRead::Failed { message: "not authorized".to_owned() }),
                ..state_of(shop(), indexes_of(vec![], vec![]), slow_of(), false)
            });
            assert_eq!(shown.error.as_deref(), Some("not authorized"));
            assert!(shown.lists.is_none());
        }
    }
}
