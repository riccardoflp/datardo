//! Ported from `src/features/explain/index.ts`
//! The explain area: the plan the server chose for a query. The Operations and the Reads of the area, as the runner
//! starts them, are in [`features`]; Derivations and views are not listed.

pub mod commands;
pub mod raw;
pub mod run;
pub mod shards;
pub mod show;
pub mod suggest_index;
pub mod summary;
pub mod text;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![RunnableFeature::Operation(show::SHOW), RunnableFeature::Read(run::RUN)]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the tests of the explain area read (`test/unit/explain/replies.ts` and `examples.ts`): the explains
    //! recorded from MongoDB 8.2 (`test/fixtures/replies/`), the worked examples of the cards, and the context of
    //! `shop.orders` on Local or on the read-only Production (the aggregate area's).

    use datardo_shared::feature::Reply;
    use datardo_shared::json::Json;
    use serde_json::json;

    pub(crate) use crate::aggregate::testing::context_on;

    /// A recorded explain: `find-collscan`, `find-ixscan-sort`, `aggregate-cursor`, …
    pub fn explain_reply(name: &str) -> Json {
        let text = match name {
            "aggregate-cursor" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-aggregate-cursor.json")
            }
            "aggregate-group" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-aggregate-group.json")
            }
            "find-collscan" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-find-collscan.json"),
            "find-id" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-find-id.json"),
            "find-ixscan" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-find-ixscan.json"),
            "find-ixscan-sort" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-find-ixscan-sort.json")
            }
            "find-or" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-explain-find-or.json"),
            _ => panic!("no recorded explain {name}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// The replies of a read of one explain.
    pub fn replies(output: Json) -> Vec<Reply> {
        vec![Reply::Mongo(output)]
    }

    /// An Int32 of canonical Extended JSON.
    pub fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// The first worked example: a find with no index.
    pub fn find_without_index() -> Json {
        json!({
            "queryPlanner": {
                "winningPlan": { "stage": "COLLSCAN", "filter": { "status": { "$eq": "paid" } }, "direction": "forward" },
                "rejectedPlans": [],
            },
            "executionStats": {
                "nReturned": int(3),
                "executionTimeMillis": int(7),
                "totalKeysExamined": int(0),
                "totalDocsExamined": int(1000),
                "executionStages": {
                    "stage": "COLLSCAN",
                    "filter": { "status": { "$eq": "paid" } },
                    "nReturned": int(3),
                    "executionTimeMillisEstimate": int(5),
                    "direction": "forward",
                    "docsExamined": int(1000),
                },
            },
        })
    }

    /// The second worked example: a find served by an index and sorted in memory, its details out of order.
    pub fn find_sorted_in_memory() -> Json {
        json!({
            "queryPlanner": { "winningPlan": { "stage": "SORT" }, "rejectedPlans": [{ "stage": "FETCH" }] },
            "executionStats": {
                "nReturned": int(120),
                "executionTimeMillis": int(4),
                "totalKeysExamined": int(120),
                "totalDocsExamined": int(120),
                "executionStages": {
                    "stage": "SORT",
                    "nReturned": int(120),
                    "sortPattern": { "createdAt": int(-1) },
                    "inputStage": {
                        "stage": "FETCH",
                        "nReturned": int(120),
                        "docsExamined": int(120),
                        "inputStage": {
                            "stage": "IXSCAN",
                            "nReturned": int(120),
                            "keysExamined": int(120),
                            "direction": "forward",
                            "isMultiKey": false,
                            "indexBounds": { "status": ["[\"paid\", \"paid\"]"] },
                            "keyPattern": { "status": int(1) },
                            "indexName": "status_1",
                        },
                    },
                },
            },
        })
    }
}
