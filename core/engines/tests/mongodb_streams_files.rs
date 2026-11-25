//! Change streams, GridFS downloads, values that only BSON has and time limits of the MongoDB engine against real
//! servers (docs/testing.md): the events of a collection, of a database, after a resume token, up to an
//! `invalidate`; a stream refused by a standalone server; a file read back a chunk at a time; `undefined` and dates
//! beyond the range of JavaScript read back as they are; the server's time limit and the engine's own; a request
//! cancelled.

mod common;

use common::{TestClient, asked, int, needed, servers};
use datardo_engines::CancellationToken;
use datardo_shared::json::Json;
use serde_json::json;
use std::time::{Duration, Instant};

async fn replica_set() -> Option<String> {
    needed(servers().await.mongo_replica_set, "MongoDB replica set")
}

async fn client(uri: &str, database: &str) -> TestClient {
    let client = TestClient::open(uri, database).await;
    client.send(asked("dropDatabase", json!([]))).await;
    client.send(asked("createCollection", json!(["orders"]))).await;
    client
}

fn operation_types(reply: &Json) -> Vec<Json> {
    reply["events"]
        .as_array()
        .map(|events| events.iter().map(|each| each["operationType"].clone()).collect())
        .unwrap_or_default()
}

async fn later(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

mod the_mongodb_engine_change_streams {
    use super::*;

    #[tokio::test]
    async fn watch_gives_the_events_that_come_up_to_its_limit_with_the_resume_token() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_streams_1").await;
        let watching = client.result(asked("watch", json!([[], {}])).on("orders").limit(2).time_limit(10_000));
        let writing = async {
            later(700).await;
            client.send(asked("insertOne", json!([{ "_id": int(1) }])).on("orders")).await;
            client.send(asked("insertOne", json!([{ "_id": int(2) }])).on("orders")).await;
        };
        let (reply, ()) = tokio::join!(watching, writing);
        let reply = reply.unwrap_or(Json::Null);
        assert_eq!(operation_types(&reply), vec![json!("insert"), json!("insert")]);
        assert_eq!(reply["events"][1]["documentKey"], json!({ "_id": int(2) }));
        assert!(reply["resumeToken"]["_data"].is_string(), "{reply}");
        client.close().await;
    }

    #[tokio::test]
    async fn watch_without_events_replies_none_once_its_time_limit_passed() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_streams_2").await;
        let started = Instant::now();
        let reply = client.send(asked("watch", json!([[], {}])).on("orders").time_limit(600)).await;
        assert_eq!(reply["events"], json!([]));
        assert!(started.elapsed() < Duration::from_secs(5));
        client.close().await;
    }

    #[tokio::test]
    async fn a_kept_stream_reads_a_batch_at_a_time_and_another_resumes_after_its_token() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_streams_3").await;
        let opened = client
            .send(asked("openChangeStream", json!([[{ "$match": { "operationType": "insert" } }], {}])).on("orders"))
            .await;
        let stream = opened["cursor"].as_str().unwrap_or_default().to_owned();
        for n in [1, 2] {
            client.send(asked("insertOne", json!([{ "_id": int(n) }])).on("orders")).await;
        }
        let first = client.send(asked("changeStreamNext", json!([stream, 10]))).await;
        assert_eq!(operation_types(&first), vec![json!("insert"), json!("insert")]);
        let token = first["resumeToken"].clone();
        assert_eq!(client.send(asked("closeCursor", json!([stream]))).await, json!({ "closed": true }));
        let error = client.failure(asked("changeStreamNext", json!([stream, 10]))).await;
        assert!(error["message"].as_str().is_some_and(|message| message.contains("is open: it was closed")), "{error}");
        client.send(asked("insertOne", json!([{ "_id": int(3) }])).on("orders")).await;
        let resumed = client.send(asked("openChangeStream", json!([[], { "resumeAfter": token }])).on("orders")).await;
        let resumed = resumed["cursor"].as_str().unwrap_or_default().to_owned();
        let next = client.send(asked("changeStreamNext", json!([resumed, 10]))).await;
        let keys: Vec<Json> = next["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|each| each["documentKey"].clone())
            .collect();
        assert_eq!(keys, vec![json!({ "_id": int(3) })]);
        client.send(asked("closeCursor", json!([resumed]))).await;
        client.close().await;
    }

    #[tokio::test]
    async fn a_stream_of_a_database_sees_its_collections_and_ends_with_invalidate_when_dropped() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_streams_4").await;
        let opened = client.send(asked("openChangeStream", json!([[], {}]))).await;
        let stream = opened["cursor"].as_str().unwrap_or_default().to_owned();
        client.send(asked("insertOne", json!([{}])).on("orders")).await;
        client.send(asked("insertOne", json!([{}])).on("customers")).await;
        let read = client.send(asked("changeStreamNext", json!([stream, 2]))).await;
        let collections: Vec<Json> = read["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|each| each["ns"]["coll"].clone())
            .collect();
        assert_eq!(collections, vec![json!("orders"), json!("customers")]);
        client.send(asked("closeCursor", json!([stream]))).await;
        let opened = client.send(asked("openChangeStream", json!([[], {}])).on("orders")).await;
        let stream = opened["cursor"].as_str().unwrap_or_default().to_owned();
        client.send(asked("drop", json!([])).on("orders")).await;
        let mut types = Vec::new();
        for _ in 0..5 {
            let read = client.send(asked("changeStreamNext", json!([stream, 10]))).await;
            types.extend(operation_types(&read));
            if types.contains(&json!("invalidate")) {
                break;
            }
        }
        assert_eq!(types, vec![json!("drop"), json!("invalidate")]);
        client.send(asked("closeCursor", json!([stream]))).await;
        client.close().await;
    }

    #[tokio::test]
    async fn a_standalone_server_refuses_a_change_stream_with_its_code() {
        let Some(uri) = needed(servers().await.mongo_standalone, "MongoDB standalone") else { return };
        let client = TestClient::open(&uri, "engine_streams_5").await;
        let error = client.failure(asked("watch", json!([[], {}])).on("orders").time_limit(500)).await;
        assert_eq!(error["code"], json!(40573));
        client.close().await;
    }

    #[tokio::test]
    async fn a_watch_cancelled_stops_at_once_and_says_so() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_streams_6").await;
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            later(500).await;
            stop.cancel();
        });
        let started = Instant::now();
        let result = client.result_with(asked("watch", json!([[], {}])).on("orders").time_limit(20_000), &cancel).await;
        assert_eq!(result.err().map(|error| error.message), Some("Cancelled.".to_owned()));
        assert!(started.elapsed() < Duration::from_secs(5));
        client.close().await;
    }
}

mod the_mongodb_engine_gridfs_downloads {
    use super::*;
    use futures_util::AsyncWriteExt;

    #[tokio::test]
    async fn read_a_file_a_chunk_at_a_time_until_done_and_refuse_one_that_is_not_there() {
        let Some(uri) = replica_set().await else { return };
        let database = "engine_files_1";
        let client = client(&uri, database).await;
        let Some(driver) = TestClient::driver(&uri).await else { return };
        let bytes: Vec<u8> = (0..600_000_u32).map(|n| u8::try_from(n % 251).unwrap_or(0)).collect();
        let bucket = driver.database(database).gridfs_bucket(None);
        let mut upload = bucket.open_upload_stream("report.bin").id(bson::Bson::Int32(7)).await.ok();
        if let Some(upload) = upload.as_mut() {
            assert!(upload.write_all(&bytes).await.is_ok());
            assert!(upload.close().await.is_ok());
        }
        let opened = client.send(asked("openDownload", json!(["fs", int(7)]))).await;
        let download = opened["download"].as_str().unwrap_or_default().to_owned();
        let mut read = Vec::new();
        let mut reads = 0;
        loop {
            let reply = client.send(asked("readDownload", json!([download]))).await;
            if reply["done"] == json!(true) {
                assert_eq!(reply["data"], Json::Null);
                break;
            }
            reads += 1;
            let text = reply["data"]["$binary"]["base64"].as_str().unwrap_or_default().to_owned();
            read.extend(base64_decode(&text));
            assert!(reads < 10);
        }
        assert_eq!(read.len(), bytes.len());
        assert!(read == bytes);
        assert!(reads >= 3, "{reads}");
        assert_eq!(client.send(asked("closeDownload", json!([download]))).await, json!({ "closed": true }));
        let missing = client.send(asked("openDownload", json!(["fs", int(8)]))).await;
        let missing = missing["download"].as_str().unwrap_or_default().to_owned();
        let error = client.failure(asked("readDownload", json!([missing]))).await;
        assert!(error["message"].as_str().is_some_and(|message| !message.is_empty()), "{error}");
        driver.shutdown().immediate(true).await;
        client.close().await;
    }
}

fn base64_decode(text: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default()
}

mod the_mongodb_engine_values {
    use super::*;

    #[tokio::test]
    async fn undefined_and_dates_beyond_javascript_read_back_as_they_are_stored() {
        let Some(uri) = replica_set().await else { return };
        let database = "engine_values_1";
        let client = client(&uri, database).await;
        let Some(driver) = TestClient::driver(&uri).await else { return };
        let stored = bson::doc! {
            "_id": 1,
            "u": bson::Bson::Undefined,
            "far": bson::DateTime::from_millis(9_000_000_000_000_000_000),
            "long": 7_i64,
            "price": bson::Bson::Decimal128("9.99".parse().unwrap_or(bson::Decimal128::from_bytes([0; 16]))),
        };
        let inserted = driver.database(database).collection::<bson::Document>("orders").insert_one(stored).await;
        assert!(inserted.is_ok(), "{inserted:?}");
        let expected = json!({
            "_id": int(1),
            "u": { "$undefined": true },
            "far": { "$date": { "$numberLong": "9000000000000000000" } },
            "long": { "$numberLong": "7" },
            "price": { "$numberDecimal": "9.99" },
        });
        assert_eq!(client.send(asked("find", json!([{}])).on("orders")).await, json!([expected]));
        assert_eq!(client.send(asked("findOne", json!([{ "_id": int(1) }])).on("orders")).await, expected);
        assert_eq!(client.send(asked("aggregate", json!([[{ "$match": {} }]])).on("orders")).await, json!([expected]));
        driver.shutdown().immediate(true).await;
        client.close().await;
    }
}

mod the_mongodb_engine_time_limits {
    use super::*;

    #[tokio::test]
    async fn a_read_past_its_time_limit_fails_with_the_servers_max_time_ms_expired() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_limits_1").await;
        client.send(asked("insertOne", json!([{}])).on("orders")).await;
        let slow = json!([{ "$where": "sleep(3000) || true" }]);
        let error = client.failure(asked("find", slow).on("orders").time_limit(300)).await;
        assert_eq!(error["codeName"], json!("MaxTimeMSExpired"));
        client.close().await;
    }

    #[tokio::test]
    async fn a_command_past_its_time_limit_fails_with_the_engines_own_words() {
        let Some(uri) = replica_set().await else { return };
        let client = client(&uri, "engine_limits_2").await;
        client.send(asked("insertOne", json!([{}])).on("orders")).await;
        let command = json!([{ "find": "orders", "filter": { "$where": "sleep(3000) || true" } }]);
        let started = Instant::now();
        let error = client.failure(asked("runCommand", command).time_limit(300)).await;
        assert_eq!(error["message"], json!("The operation timed out after 0.3 seconds."));
        assert!(started.elapsed() < Duration::from_millis(2500));
        client.close().await;
    }
}
