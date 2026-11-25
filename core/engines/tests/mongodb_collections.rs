//! The methods of a collection the MongoDB engine carries out against a real server (docs/testing.md):
//! `findOneAnd…`, `bulkWrite`, `drop`, `renameCollection`, `getIndexes` and `stats`, every value keeping its BSON
//! type, a failure that says what failed and which operations, and a method the engine does not know. Each test has a
//! database of its own, since the tests of a file run at once.

mod common;

use common::{TestClient, asked, int, needed, servers};
use datardo_shared::json::Json;
use serde_json::json;

fn typed() -> Json {
    json!({
        "_id": int(1),
        "int": int(7),
        "long": { "$numberLong": "9007199254740993" },
        "decimal": { "$numberDecimal": "0.10" },
        "bytes": { "$binary": { "base64": "/wBB", "subType": "00" } },
        "when": { "$date": { "$numberLong": "1700000000000" } },
    })
}

/// A client on a database of its own, with the collection `orders` holding the typed document.
async fn client(database: &str) -> Option<TestClient> {
    let uri = needed(servers().await.mongo_replica_set, "MongoDB replica set")?;
    let client = TestClient::open(&uri, database).await;
    client.send(asked("dropDatabase", json!([]))).await;
    client.send(asked("insertOne", json!([typed()])).on("orders")).await;
    Some(client)
}

fn with(base: Json, more: Json) -> Json {
    let (Json::Object(mut base), Json::Object(more)) = (base, more) else { return Json::Null };
    base.extend(more);
    Json::Object(base)
}

mod the_mongodb_engine_find_one_and_update_find_one_and_replace_find_one_and_delete {
    use super::*;

    #[tokio::test]
    async fn give_the_document_before_or_after_with_return_new_document_its_types_kept_and_null_when_none_matches() {
        let Some(client) = client("engine_collections_1").await else { return };
        let before = client
            .send(asked("findOneAndUpdate", json!([{ "_id": int(1) }, { "$set": { "status": "paid" } }])).on("orders"))
            .await;
        assert_eq!(before, typed());
        let after = client
            .send(
                asked(
                    "findOneAndUpdate",
                    json!([{ "_id": int(1) }, { "$inc": { "int": int(1) } }, { "returnNewDocument": true }]),
                )
                .on("orders"),
            )
            .await;
        assert_eq!(after, with(typed(), json!({ "int": int(8), "status": "paid" })));
        let none = client
            .send(asked("findOneAndUpdate", json!([{ "_id": int(2) }, { "$set": { "status": "paid" } }])).on("orders"))
            .await;
        assert_eq!(none, Json::Null);
        client.close().await;
    }

    #[tokio::test]
    async fn replace_and_delete_one_document_and_give_it_back() {
        let Some(client) = client("engine_collections_2").await else { return };
        let replacement = json!({ "long": { "$numberLong": "5" }, "double": { "$numberDouble": "5.0" } });
        let replaced = client
            .send(
                asked("findOneAndReplace", json!([{ "_id": int(1) }, replacement, { "returnDocument": "after" }]))
                    .on("orders"),
            )
            .await;
        assert_eq!(replaced, with(json!({ "_id": int(1) }), replacement.clone()));
        let deleted = client.send(asked("findOneAndDelete", json!([{ "_id": int(1) }])).on("orders")).await;
        assert_eq!(deleted, with(json!({ "_id": int(1) }), replacement));
        assert_eq!(client.send(asked("find", json!([{}])).on("orders")).await, json!([]));
        client.close().await;
    }
}

mod the_mongodb_engine_bulk_write {
    use super::*;

    #[tokio::test]
    async fn gives_the_counts_and_the_ids_of_mongosh_and_the_documents_keep_their_types() {
        let Some(client) = client("engine_collections_3").await else { return };
        // A Double _id stays a Double in upsertedIds.
        let double3 = json!({ "$numberDouble": "3.0" });
        let reply = client
            .send(
                asked(
                    "bulkWrite",
                    json!([
                        [
                            { "insertOne": { "document": { "_id": int(2), "total": { "$numberDecimal": "9.99" } } } },
                            { "replaceOne": { "filter": { "_id": double3 }, "replacement": { "n": int(3) }, "upsert": true } },
                            { "updateOne": { "filter": { "_id": int(1) }, "update": { "$set": { "status": "paid" } } } },
                            { "deleteOne": { "filter": { "_id": int(9) } } },
                        ],
                        { "ordered": false },
                    ]),
                )
                .on("orders"),
            )
            .await;
        assert_eq!(
            reply,
            json!({
                "acknowledged": true,
                "insertedCount": int(1),
                "insertedIds": { "0": int(2) },
                "matchedCount": int(1),
                "modifiedCount": int(1),
                "deletedCount": int(0),
                "upsertedCount": int(1),
                "upsertedIds": { "1": double3 },
            })
        );
        let found = client.send(asked("findOne", json!([{ "_id": int(2) }])).on("orders")).await;
        assert_eq!(found, json!({ "_id": int(2), "total": { "$numberDecimal": "9.99" } }));
        client.close().await;
    }

    #[tokio::test]
    async fn a_failure_says_which_operations_failed_with_the_code_of_the_server() {
        let Some(client) = client("engine_collections_4").await else { return };
        let error = client
            .failure(
                asked(
                    "bulkWrite",
                    json!([[{ "insertOne": { "document": { "_id": int(5) } } }, { "insertOne": { "document": typed() } }], { "ordered": false }]),
                )
                .on("orders"),
            )
            .await;
        assert!(error["message"].as_str().is_some_and(|message| message.contains("E11000 duplicate key")), "{error}");
        assert_eq!(error["code"], json!(11000));
        assert_eq!(error["failedOperations"], json!([1]));
        let many = client
            .failure(
                asked("insertMany", json!([[typed(), { "_id": int(6) }, typed()], { "ordered": false }])).on("orders"),
            )
            .await;
        assert_eq!(many["failedOperations"], json!([0, 2]));
        assert_eq!(many["failedCodes"], json!([11000, 11000]));
        client.close().await;
    }
}

mod the_mongodb_engine_drop_rename_collection_get_indexes_stats {
    use super::*;

    #[tokio::test]
    async fn renames_a_collection_drops_it_and_lists_its_indexes_and_statistics() {
        let Some(client) = client("engine_collections_5").await else { return };
        client.send(asked("drop", json!([])).on("moved")).await;
        assert_eq!(
            client.send(asked("renameCollection", json!(["moved"])).on("orders")).await,
            json!({ "ok": int(1) })
        );
        let names = client.send(asked("getCollectionNames", json!([]))).await;
        assert!(
            names.as_array().is_some_and(|names| names.contains(&json!("moved")) && !names.contains(&json!("orders")))
        );
        let indexes = client.send(asked("getIndexes", json!([])).on("moved")).await;
        assert_eq!(indexes.as_array().map(Vec::len), Some(1));
        assert_eq!(indexes[0]["name"], json!("_id_"));
        assert_eq!(indexes[0]["key"], json!({ "_id": int(1) }));
        let stats = client.send(asked("stats", json!([])).on("moved")).await;
        assert_eq!(stats["ns"], json!("engine_collections_5.moved"));
        assert_eq!(client.send(asked("drop", json!([])).on("moved")).await, json!(true));
        let names = client.send(asked("getCollectionNames", json!([]))).await;
        assert!(names.as_array().is_some_and(|names| !names.contains(&json!("moved"))));
        client.close().await;
    }

    #[tokio::test]
    async fn rename_collection_onto_a_collection_that_exists_needs_drop_target() {
        let Some(client) = client("engine_collections_6").await else { return };
        client.send(asked("insertOne", json!([{ "_id": int(1) }])).on("other")).await;
        let error = client.failure(asked("renameCollection", json!(["other"])).on("orders")).await;
        assert!(
            error["message"].as_str().is_some_and(|message| message.contains("target namespace exists")),
            "{error}"
        );
        assert_eq!(error["codeName"], json!("NamespaceExists"));
        client.send(asked("renameCollection", json!(["other", true])).on("orders")).await;
        assert_eq!(client.send(asked("findOne", json!([{}])).on("other")).await, typed());
        client.close().await;
    }
}

mod the_mongodb_engine_a_method_it_does_not_know {
    use super::*;

    #[tokio::test]
    async fn fails_and_says_so() {
        let Some(client) = client("engine_collections_7").await else { return };
        let error = client.failure(asked("mapReduce", json!([])).on("orders")).await;
        assert_eq!(error["message"], json!("Datardo cannot call mapReduce on MongoDB yet."));
        let on_database = client.failure(asked("drop", json!([]))).await;
        assert_eq!(on_database["message"], json!("Datardo cannot call drop on MongoDB yet."));
        client.close().await;
    }
}

mod the_mongodb_engine_writes {
    use super::*;

    #[tokio::test]
    async fn give_the_replies_of_mongosh_and_refuse_an_update_without_operators() {
        let Some(client) = client("engine_collections_8").await else { return };
        let inserted = client.send(asked("insertOne", json!([{ "_id": int(2) }])).on("orders")).await;
        assert_eq!(inserted, json!({ "acknowledged": true, "insertedId": int(2) }));
        let made = client.send(asked("insertOne", json!([{ "n": int(1) }])).on("orders")).await;
        assert!(made["insertedId"]["$oid"].is_string(), "{made}");
        let many = client.send(asked("insertMany", json!([[{ "_id": int(3) }, { "_id": int(4) }]])).on("orders")).await;
        assert_eq!(
            many,
            json!({ "acknowledged": true, "insertedCount": int(2), "insertedIds": { "0": int(3), "1": int(4) } })
        );
        let updated = client
            .send(asked("updateMany", json!([{ "_id": { "$gte": int(3) } }, { "$set": { "s": "x" } }])).on("orders"))
            .await;
        assert_eq!(
            updated,
            json!({ "acknowledged": true, "modifiedCount": int(2), "upsertedId": null, "upsertedCount": int(0),
                    "matchedCount": int(2) })
        );
        let upserted = client
            .send(
                asked("updateOne", json!([{ "_id": int(9) }, { "$set": { "s": "y" } }, { "upsert": true }]))
                    .on("orders"),
            )
            .await;
        assert_eq!(
            upserted,
            json!({ "acknowledged": true, "modifiedCount": int(0), "upsertedId": int(9), "upsertedCount": int(1),
                    "matchedCount": int(0) })
        );
        let replaced = client.send(asked("replaceOne", json!([{ "_id": int(9) }, { "t": int(1) }])).on("orders")).await;
        assert_eq!(replaced["matchedCount"], int(1));
        let deleted = client.send(asked("deleteMany", json!([{ "_id": { "$gte": int(3) } }])).on("orders")).await;
        assert_eq!(deleted, json!({ "acknowledged": true, "deletedCount": int(3) }));
        let refused = client.failure(asked("updateOne", json!([{}, { "a": int(1) }])).on("orders")).await;
        assert_eq!(refused["message"], json!("Update document requires atomic operators"));
        let duplicate = client.failure(asked("insertOne", json!([{ "_id": int(2) }])).on("orders")).await;
        assert_eq!(duplicate["code"], json!(11000));
        assert_eq!(duplicate["failedOperations"], json!([]));
        let undefined = client.failure(asked("insertOne", json!([{ "u": { "$undefined": true } }])).on("orders")).await;
        assert_eq!(
            undefined["message"],
            json!("Datardo cannot write a BSON undefined at u: the driver would change its type, so nothing was sent.")
        );
        client.close().await;
    }

    #[tokio::test]
    async fn read_with_count_distinct_and_the_options_of_find() {
        let Some(client) = client("engine_collections_9").await else { return };
        client
            .send(
                asked(
                    "insertMany",
                    json!([[{ "_id": int(2), "s": "a" }, { "_id": int(3), "s": "b" }, { "_id": int(4), "s": "a" }]]),
                )
                .on("orders"),
            )
            .await;
        assert_eq!(client.send(asked("countDocuments", json!([{ "s": "a" }])).on("orders")).await, int(2));
        assert_eq!(client.send(asked("countDocuments", json!([{ "s": "z" }])).on("orders")).await, int(0));
        assert_eq!(client.send(asked("estimatedDocumentCount", json!([])).on("orders")).await, int(4));
        assert_eq!(client.send(asked("distinct", json!(["s", {}])).on("orders")).await, json!(["a", "b"]));
        let page = client
            .send(
                asked("find", json!([{ "s": { "$exists": true } }, { "sort": { "_id": int(-1) }, "skip": int(1), "limit": int(1), "projection": { "s": int(0) } }]))
                    .on("orders"),
            )
            .await;
        assert_eq!(page, json!([{ "_id": int(3) }]));
        assert_eq!(
            client.send(asked("find", json!([{}])).on("orders").limit(2)).await.as_array().map(Vec::len),
            Some(2)
        );
        let reply = client.send(asked("runCommand", json!([{ "ping": 1 }]))).await;
        assert_eq!(reply["ok"], int(1));
        client.close().await;
    }
}
