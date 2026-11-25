//! The methods of indexes and of databases the MongoDB engine carries out against a real server (docs/testing.md):
//! indexes created from key patterns and from descriptions, dropped by name, by key and all at once; search indexes,
//! which a server without Atlas Search refuses with its own message; collections and views created with their
//! options, which keep their BSON types; the statistics and the commands of the admin database; a database dropped.

mod common;

use common::{TestClient, asked, int, needed, servers};
use datardo_shared::json::Json;
use serde_json::json;

async fn client(database: &str) -> Option<TestClient> {
    let uri = needed(servers().await.mongo_replica_set, "MongoDB replica set")?;
    let client = TestClient::open(&uri, database).await;
    client.send(asked("dropDatabase", json!([]))).await;
    client.send(asked("insertOne", json!([{ "_id": int(1), "status": "paid" }])).on("orders")).await;
    Some(client)
}

async fn indexes(client: &TestClient) -> Vec<Json> {
    client.send(asked("getIndexes", json!([])).on("orders")).await.as_array().cloned().unwrap_or_default()
}

async fn index_names(client: &TestClient) -> Vec<Json> {
    indexes(client).await.iter().map(|each| each["name"].clone()).collect()
}

fn named<'a>(indexes: &'a [Json], name: &str) -> Option<&'a Json> {
    indexes.iter().find(|each| each["name"] == json!(name))
}

mod the_mongodb_engine_indexes {
    use super::*;

    #[tokio::test]
    async fn create_index_and_create_indexes_give_the_names_and_the_options_keep_their_types() {
        let Some(client) = client("engine_indexes_1").await else { return };
        let filter = json!({ "total": { "$gt": { "$numberDecimal": "0.5" } } });
        let name = client
            .send(
                asked(
                    "createIndex",
                    json!([{ "status": int(1), "total": int(-1) }, { "partialFilterExpression": filter }]),
                )
                .on("orders"),
            )
            .await;
        assert_eq!(name, json!("status_1_total_-1"));
        let names = client
            .send(asked("createIndexes", json!([[{ "a": int(1) }, { "b": "text" }], { "sparse": true }])).on("orders"))
            .await;
        assert_eq!(names, json!(["a_1", "b_text"]));
        let listed = indexes(&client).await;
        assert_eq!(
            named(&listed, "status_1_total_-1").map(|each| each["partialFilterExpression"].clone()),
            Some(filter)
        );
        assert_eq!(named(&listed, "a_1").map(|each| each["sparse"].clone()), Some(json!(true)));
        client.close().await;
    }

    #[tokio::test]
    async fn create_indexes_takes_the_descriptions_list_indexes_gives_as_a_copy_does() {
        let Some(client) = client("engine_indexes_2").await else { return };
        let description = json!({ "key": { "copied": int(1) }, "name": "by_copied", "unique": true, "collation": { "locale": "fr" } });
        assert_eq!(
            client.send(asked("createIndexes", json!([[description]])).on("orders")).await,
            json!(["by_copied"])
        );
        let listed = indexes(&client).await;
        let copied = named(&listed, "by_copied");
        assert_eq!(copied.map(|each| each["unique"].clone()), Some(json!(true)));
        assert_eq!(copied.map(|each| each["key"].clone()), Some(json!({ "copied": int(1) })));
        client.close().await;
    }

    #[tokio::test]
    async fn drop_index_by_name_or_by_key_and_drop_indexes_drops_all_but_id() {
        let Some(client) = client("engine_indexes_3").await else { return };
        client.send(asked("createIndexes", json!([[{ "a": int(1) }, { "b": "text" }]])).on("orders")).await;
        client.send(asked("createIndex", json!([{ "status": int(1), "total": int(-1) }])).on("orders")).await;
        let copied = json!([[{ "key": { "copied": int(1) }, "name": "by_copied" }]]);
        client.send(asked("createIndexes", copied).on("orders")).await;
        let by_name = client.send(asked("dropIndex", json!(["a_1"])).on("orders")).await;
        assert_eq!(by_name["ok"], int(1));
        client.send(asked("dropIndex", json!([{ "status": int(1), "total": int(-1) }])).on("orders")).await;
        assert_eq!(index_names(&client).await, vec![json!("_id_"), json!("b_text"), json!("by_copied")]);
        let missing = client.failure(asked("dropIndex", json!(["nope"])).on("orders")).await;
        assert!(
            missing["message"].as_str().is_some_and(|message| message.contains("index not found with name [nope]"))
        );
        assert_eq!(missing["code"], json!(27));
        assert_eq!(missing["codeName"], json!("IndexNotFound"));
        client.send(asked("dropIndexes", json!([])).on("orders")).await;
        assert_eq!(index_names(&client).await, vec![json!("_id_")]);
        client.close().await;
    }

    #[tokio::test]
    async fn create_indexes_without_indexes_fails_and_says_what_it_takes() {
        let Some(client) = client("engine_indexes_4").await else { return };
        let error = client.failure(asked("createIndexes", json!([[]])).on("orders")).await;
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| message.contains("createIndexes takes an array of indexes"))
        );
        client.close().await;
    }
}

mod the_mongodb_engine_search_indexes {
    use super::*;

    #[tokio::test]
    async fn a_server_without_atlas_search_refuses_them_with_its_own_message() {
        let Some(client) = client("engine_indexes_5").await else { return };
        for each in [
            asked("createSearchIndex", json!(["default", { "mappings": { "dynamic": true } }])),
            asked(
                "createSearchIndexes",
                json!([[{ "name": "one", "definition": { "mappings": { "dynamic": true } } }]]),
            ),
            asked("updateSearchIndex", json!(["default", { "mappings": { "dynamic": false } }])),
            asked("dropSearchIndex", json!(["default"])),
            asked("getSearchIndexes", json!([])),
        ] {
            let method = each.method.clone();
            let error = client.failure(each.on("orders")).await;
            assert!(
                error["message"].as_str().is_some_and(|message| message.to_lowercase().contains("search")),
                "{method}"
            );
            assert!(error["code"].is_number(), "{method}");
        }
        client.close().await;
    }
}

mod the_mongodb_engine_methods_of_a_database {
    use super::*;

    #[tokio::test]
    async fn create_collection_and_create_view_answer_ok_1_and_the_options_keep_their_types() {
        let Some(client) = client("engine_indexes_6").await else { return };
        let validator = json!({ "price": { "$gte": { "$numberDecimal": "0.10" } } });
        let created = client
            .send(asked(
                "createCollection",
                json!(["priced", { "validator": validator, "capped": true, "size": { "$numberLong": "1048576" } }]),
            ))
            .await;
        assert_eq!(created["ok"], int(1));
        let pipeline = json!([{ "$match": { "status": "paid" } }]);
        client.send(asked("createView", json!(["paid", "orders", pipeline]))).await;
        let infos = client.send(asked("getCollectionInfos", json!([{}, {}]))).await;
        let infos = infos.as_array().cloned().unwrap_or_default();
        let priced = named(&infos, "priced");
        assert_eq!(priced.map(|each| each["options"]["validator"].clone()), Some(validator));
        assert_eq!(priced.map(|each| each["options"]["capped"].clone()), Some(json!(true)));
        let view = named(&infos, "paid");
        assert_eq!(view.map(|each| each["type"].clone()), Some(json!("view")));
        assert_eq!(view.map(|each| each["options"]["viewOn"].clone()), Some(json!("orders")));
        assert_eq!(view.map(|each| each["options"]["pipeline"].clone()), Some(pipeline));
        assert_eq!(
            client.send(asked("getCollectionNames", json!([]))).await,
            json!(["orders", "paid", "priced", "system.views"])
        );
        let only = client.send(asked("getCollectionInfos", json!([{ "name": "paid" }, { "nameOnly": true }]))).await;
        assert_eq!(only, json!([{ "name": "paid", "type": "view" }]));
        client.close().await;
    }

    #[tokio::test]
    async fn a_collection_that_exists_cannot_be_created_again_and_the_server_says_so() {
        let Some(client) = client("engine_indexes_7").await else { return };
        let error =
            client.failure(asked("createCollection", json!(["orders", { "capped": true, "size": int(4096) }]))).await;
        assert!(error["message"].as_str().is_some_and(|message| message.contains("already exists")), "{error}");
        assert_eq!(error["codeName"], json!("NamespaceExists"));
        client.close().await;
    }

    #[tokio::test]
    async fn stats_server_status_host_info_current_op_version_get_db_names_and_get_dbs() {
        let Some(client) = client("engine_indexes_8").await else { return };
        assert_eq!(client.send(asked("stats", json!([]))).await["db"], json!("engine_indexes_8"));
        assert!(client.send(asked("serverStatus", json!([]))).await.get("uptime").is_some());
        assert!(client.send(asked("hostInfo", json!([]))).await.get("system").is_some());
        assert!(client.send(asked("currentOp", json!([true]))).await["inprog"].is_array());
        let version = client.send(asked("version", json!([]))).await;
        assert!(version.as_str().is_some_and(|version| version.split('.').count() >= 3), "{version}");
        let names = client.send(asked("getDBNames", json!([]))).await;
        assert!(names.as_array().is_some_and(|names| names.contains(&json!("engine_indexes_8"))));
        assert!(client.send(asked("getDBs", json!([]))).await["databases"].is_array());
        client.close().await;
    }

    #[tokio::test]
    async fn drop_database_answers_ok_1_and_dropped() {
        let Some(client) = client("engine_indexes_9").await else { return };
        client.send(asked("insertOne", json!([{}])).on("c").database("engine_dropped")).await;
        let dropped = client.send(asked("dropDatabase", json!([])).database("engine_dropped")).await;
        assert_eq!(dropped["ok"], int(1));
        assert_eq!(dropped["dropped"], json!("engine_dropped"));
        let names = client.send(asked("getDBNames", json!([]))).await;
        assert!(names.as_array().is_some_and(|names| !names.contains(&json!("engine_dropped"))));
        client.close().await;
    }
}
