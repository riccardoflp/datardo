//! Cursors and sessions kept by the MongoDB engine against real servers (docs/testing.md): a cursor shaped as mongosh
//! shapes it and read a batch at a time; a transaction that another client sees only once committed, one aborted, one
//! left open when its session ends; the error labels of a write conflict; transactions refused by a standalone
//! server; and a password that never shows in an error.

mod common;

use common::{TestClient, asked, int, mongo_with_user, needed, new_password, servers};
use datardo_shared::json::Json;
use serde_json::json;

async fn client(database: &str) -> Option<TestClient> {
    let uri = needed(servers().await.mongo_replica_set, "MongoDB replica set")?;
    let client = TestClient::open(&uri, database).await;
    client.send(asked("dropDatabase", json!([]))).await;
    let orders: Vec<Json> =
        (1..=5).map(|n| json!({ "_id": int(n), "total": { "$numberDecimal": format!("{n}.50") } })).collect();
    client.send(asked("insertMany", json!([orders])).on("orders")).await;
    Some(client)
}

async fn opened(client: &TestClient, of: &str, args: Json, shape: Json) -> String {
    let reply = client.send(asked("openCursor", json!([of, args, shape])).on("orders")).await;
    reply["cursor"].as_str().unwrap_or_default().to_owned()
}

mod the_mongodb_engine_cursors_kept {
    use super::*;

    #[tokio::test]
    async fn a_find_shaped_by_sort_skip_limit_and_project_read_a_batch_at_a_time() {
        let Some(client) = client("engine_sessions_1").await else { return };
        let shape = json!([
            { "method": "sort", "arguments": [{ "_id": int(-1) }] },
            { "method": "skip", "arguments": [int(1)] },
            { "method": "limit", "arguments": [int(3)] },
            { "method": "project", "arguments": [{ "total": int(1) }] },
            { "method": "pretty", "arguments": [] },
        ]);
        let cursor = opened(&client, "find", json!([{}, {}]), shape).await;
        assert!(cursor.starts_with("cursor-"), "{cursor}");
        let first = client.send(asked("cursorNext", json!([cursor, 2]))).await;
        assert_eq!(
            first,
            json!({
                "documents": [
                    { "_id": int(4), "total": { "$numberDecimal": "4.50" } },
                    { "_id": int(3), "total": { "$numberDecimal": "3.50" } },
                ],
                "exhausted": false,
            })
        );
        assert_eq!(client.send(asked("cursorHasNext", json!([cursor]))).await, json!({ "hasNext": true }));
        let rest = client.send(asked("cursorNext", json!([cursor, 10]))).await;
        assert_eq!(
            rest,
            json!({ "documents": [{ "_id": int(2), "total": { "$numberDecimal": "2.50" } }], "exhausted": true })
        );
        assert_eq!(client.send(asked("cursorHasNext", json!([cursor]))).await, json!({ "hasNext": false }));
        assert_eq!(client.send(asked("closeCursor", json!([cursor]))).await, json!({ "closed": true }));
        let error = client.failure(asked("cursorNext", json!([cursor, 1]))).await;
        assert_eq!(error["message"], json!(format!("No cursor {cursor} is open: it was closed, or never opened.")));
        client.close().await;
    }

    #[tokio::test]
    async fn an_aggregation_its_explain_and_a_shape_it_does_not_have() {
        let Some(client) = client("engine_sessions_2").await else { return };
        let cursor = opened(
            &client,
            "aggregate",
            json!([[{ "$match": { "_id": { "$gte": int(4) } } }], {}]),
            json!([{ "method": "sort", "arguments": [{ "_id": int(1) }] }]),
        )
        .await;
        let explain = client.send(asked("cursorExplain", json!([cursor]))).await;
        assert!(explain.to_string().contains("queryPlanner"));
        let read = client.send(asked("cursorNext", json!([cursor, 10]))).await;
        assert_eq!(read["documents"].as_array().map(Vec::len), Some(2));
        client.send(asked("closeCursor", json!([cursor]))).await;
        let error = client
            .failure(
                asked(
                    "openCursor",
                    json!(["aggregate", [[], {}], [{ "method": "hint", "arguments": [{ "_id": int(1) }] }]]),
                )
                .on("orders"),
            )
            .await;
        assert_eq!(error["message"], json!("cursor.hint() is not available on this cursor"));
        client.close().await;
    }

    #[tokio::test]
    async fn a_cursor_opened_as_bytes_gives_each_document_as_its_bson() {
        let Some(client) = client("engine_sessions_3").await else { return };
        let cursor = opened(&client, "find", json!([{ "_id": int(1) }, { "raw": true }]), json!([])).await;
        let read = client.send(asked("cursorNextBytes", json!([cursor, 10]))).await;
        let bytes = read["documents"][0]["$binary"]["base64"].as_str().unwrap_or_default().to_owned();
        let decoded = base64_decode(&bytes);
        assert_eq!(
            datardo_engines::mongodb::document_of_bytes(&decoded).unwrap_or(Json::Null),
            json!({ "_id": int(1), "total": { "$numberDecimal": "1.50" } })
        );
        let plain = opened(&client, "find", json!([{}, {}]), json!([])).await;
        let error = client.failure(asked("cursorNextBytes", json!([plain, 1]))).await;
        assert_eq!(error["message"], json!("cursorNextBytes reads a cursor opened with { raw: true }."));
        client.close().await;
    }
}

fn base64_decode(text: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default()
}

async fn count(client: &TestClient) -> Json {
    client.send(asked("countDocuments", json!([{ "_id": { "$gte": int(10) } }])).on("orders")).await
}

async fn started(client: &TestClient) -> String {
    let reply = client.send(asked("startSession", json!([{}]))).await;
    assert_eq!(reply["id"]["id"]["$binary"]["subType"], json!("04"));
    reply["session"].as_str().unwrap_or_default().to_owned()
}

mod the_mongodb_engine_sessions_and_transactions {
    use super::*;

    #[tokio::test]
    async fn a_transaction_is_seen_only_once_committed_an_aborted_one_leaves_nothing() {
        let Some(client) = client("engine_sessions_4").await else { return };
        let session = started(&client).await;
        client.send(asked("startTransaction", json!([session, { "writeConcern": { "w": "majority" } }]))).await;
        client.send(asked("insertOne", json!([{ "_id": int(10) }])).on("orders").session(&session)).await;
        client.send(asked("insertOne", json!([{ "_id": int(11) }])).on("orders").session(&session)).await;
        assert_eq!(count(&client).await, int(0));
        let inside = client
            .send(asked("countDocuments", json!([{ "_id": { "$gte": int(10) } }])).on("orders").session(&session))
            .await;
        assert_eq!(inside, int(2));
        let info = client.send(asked("sessionInfo", json!([session]))).await;
        assert_eq!((info["inTransaction"].clone(), info["hasEnded"].clone()), (json!(true), json!(false)));
        assert_eq!(client.send(asked("commitTransaction", json!([session]))).await, json!({ "ok": int(1) }));
        assert_eq!(count(&client).await, int(2));
        client.send(asked("startTransaction", json!([session]))).await;
        client.send(asked("deleteMany", json!([{ "_id": { "$gte": int(10) } }])).on("orders").session(&session)).await;
        assert_eq!(client.send(asked("abortTransaction", json!([session]))).await, json!({ "ok": int(1) }));
        assert_eq!(count(&client).await, int(2));
        assert_eq!(client.send(asked("endSession", json!([session]))).await, json!({ "ok": int(1) }));
        let error = client.failure(asked("findOne", json!([{}])).on("orders").session(&session)).await;
        assert_eq!(error["message"], json!(format!("No session {session} is open: it was closed, or never opened.")));
        client.close().await;
    }

    #[tokio::test]
    async fn a_session_ended_with_its_transaction_open_aborts_it() {
        let Some(client) = client("engine_sessions_5").await else { return };
        let session = started(&client).await;
        client.send(asked("startTransaction", json!([session]))).await;
        client.send(asked("insertOne", json!([{ "_id": int(12) }])).on("orders").session(&session)).await;
        client.send(asked("endSession", json!([session]))).await;
        assert_eq!(client.send(asked("findOne", json!([{ "_id": int(12) }])).on("orders")).await, Json::Null);
        client.close().await;
    }

    #[tokio::test]
    async fn a_write_conflict_fails_with_the_label_transient_transaction_error() {
        let Some(client) = client("engine_sessions_6").await else { return };
        let (one, two) = (started(&client).await, started(&client).await);
        for session in [&one, &two] {
            client.send(asked("startTransaction", json!([session]))).await;
        }
        let write = |session: &str| {
            asked("updateOne", json!([{ "_id": int(1) }, { "$set": { "by": session } }])).on("orders").session(session)
        };
        client.send(write(&one)).await;
        let error = client.failure(write(&two)).await;
        assert_eq!(error["codeName"], json!("WriteConflict"));
        assert!(error["labels"].as_array().is_some_and(|labels| labels.contains(&json!("TransientTransactionError"))));
        client.send(asked("endSession", json!([one]))).await;
        client.send(asked("endSession", json!([two]))).await;
        client.close().await;
    }

    #[tokio::test]
    async fn a_standalone_server_refuses_a_transaction() {
        let Some(uri) = needed(servers().await.mongo_standalone, "MongoDB standalone") else { return };
        let standalone = TestClient::open(&uri, "engine_sessions_7").await;
        let session = started(&standalone).await;
        standalone.send(asked("startTransaction", json!([session]))).await;
        let error = standalone.failure(asked("insertOne", json!([{}])).on("orders").session(&session)).await;
        // The server refuses the first write; the Rust driver gives its own words where the TypeScript driver gave
        // the server's ("Transaction numbers are only allowed on a replica set member or mongos").
        assert_eq!(
            error["message"],
            json!(
                "This MongoDB deployment does not support retryable writes. Please add retryWrites=false to your connection string."
            )
        );
        standalone.close().await;
    }
}

mod the_mongodb_engine_errors_and_secrets {
    use super::*;

    #[tokio::test]
    async fn a_failed_method_gives_the_server_reason_and_never_the_password() {
        if needed(servers().await.mongo_standalone, "MongoDB standalone").is_none() {
            return;
        }
        let password = new_password();
        let Some(host) = mongo_with_user(&password).await else { return };
        let authorized =
            TestClient::open(&format!("mongodb://datardo:{password}@{host}/?authSource=admin"), "engine_sessions_8")
                .await;
        for each in [
            asked("dropIndex", json!(["nope"])).on("orders"),
            asked("renameCollection", json!([""])).on("orders"),
            asked("changeStreamNext", json!(["change-stream-1"])),
            asked("watch", json!([[], {}])).on("orders"),
        ] {
            let method = each.method.clone();
            let error = authorized.failure(each).await;
            let message = error["message"].as_str().unwrap_or_default().to_owned();
            assert!(!message.is_empty(), "{method}");
            assert!(!message.contains(&password), "{method}");
        }
        authorized.close().await;
    }
}
