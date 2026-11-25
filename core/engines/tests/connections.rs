//! Connecting to real servers (docs/testing.md), ported from `test/integration/connection/engines.test.ts`: MongoDB
//! standalone and replica set, a wrong password that never shows in the error, TLS through a proxy that terminates it
//! and is checked against the CA file; Redis bytes and databases, `KEYS` never sent, a user and its password, a client
//! the server closes reported as dropped, `rediss://`; a Redis server that does not answer.

mod common;

use common::{
    RedisClient, TestClient, asked, host_of, needed, new_password, servers, settings, timeout, tls_fixture, tls_proxy,
};
use datardo_engines::{ClientTls, EngineReply, Engines};
use datardo_shared::connection::TlsSettings;
use datardo_shared::engine_request::{EngineName, MapTag, RedisReply, redis_command, redis_command_bytes};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn with_ca(mut settings: datardo_engines::ClientSettings) -> datardo_engines::ClientSettings {
    let tls = TlsSettings { ca_file: Some(tls_fixture("ca.pem")), ..TlsSettings::default() };
    settings.tls = Some(ClientTls { settings: tls, ..ClientTls::default() });
    settings
}

async fn hello(uri_settings: datardo_engines::ClientSettings) -> Json {
    let client = TestClient::open_with(uri_settings, "admin").await;
    let reply = client.send(asked("runCommand", json!([{ "hello": 1 }]))).await;
    client.close().await;
    reply
}

mod connection_connect {
    use super::*;

    #[tokio::test]
    async fn mongodb_a_standalone_and_a_replica_set_with_what_each_server_is() {
        let found = servers().await;
        let Some(standalone) = needed(found.mongo_standalone, "MongoDB standalone") else { return };
        let Some(replica_set) = needed(found.mongo_replica_set, "MongoDB replica set") else { return };
        let alone = hello(settings(EngineName::Mongodb, &standalone)).await;
        assert_eq!((alone["isWritablePrimary"].clone(), alone.get("setName").cloned()), (json!(true), None));
        let member = hello(settings(EngineName::Mongodb, &replica_set)).await;
        assert_eq!(member["setName"], json!("rs0"));
    }

    #[tokio::test]
    async fn mongodb_values_keep_their_bson_types_and_a_cursor_gives_at_most_its_limit() {
        let Some(uri) = needed(servers().await.mongo_standalone, "MongoDB standalone") else { return };
        let client = TestClient::open(&uri, "m6").await;
        client.send(asked("deleteMany", json!([{}])).on("types")).await;
        let document = json!({
            "_id": { "$numberInt": "1" },
            "int": { "$numberInt": "7" },
            "double": { "$numberDouble": "7.0" },
            "long": { "$numberLong": "9007199254740993" },
            "decimal": { "$numberDecimal": "0.1" },
            "bytes": { "$binary": { "base64": "/wBB", "subType": "00" } },
        });
        client.send(asked("insertOne", json!([document])).on("types")).await;
        let more: Vec<Json> = [2, 3, 4].iter().map(|n| json!({ "_id": { "$numberInt": n.to_string() } })).collect();
        client.send(asked("insertMany", json!([more])).on("types")).await;
        assert_eq!(
            client.send(asked("findOne", json!([{ "_id": { "$numberInt": "1" } }])).on("types")).await,
            document
        );
        let found = client.send(asked("find", json!([{}])).on("types").limit(2)).await;
        assert_eq!(found.as_array().map(Vec::len), Some(2));
        // Options arrive as Extended JSON too: an Int32 skip and limit are numbers to the driver.
        let options = json!({ "sort": { "_id": { "$numberInt": "1" } }, "skip": { "$numberInt": "2" }, "limit": { "$numberInt": "1" } });
        let page = client.send(asked("find", json!([{}, options])).on("types")).await;
        assert_eq!(page, json!([{ "_id": { "$numberInt": "3" } }]));
        client.close().await;
        assert!(!client.engines.is_connected(&ConnectionId::from("c-m6".to_owned())));
    }

    #[tokio::test]
    async fn mongodb_a_wrong_password_fails_and_the_error_does_not_hold_it() {
        if needed(servers().await.mongo_standalone, "MongoDB standalone").is_none() {
            return;
        }
        let password = new_password();
        let Some(host) = common::mongo_with_user(&password).await else { return };
        let good =
            hello(settings(EngineName::Mongodb, &format!("mongodb://datardo:{password}@{host}/?authSource=admin")))
                .await;
        assert_eq!(good["isWritablePrimary"], json!(true));
        let wrong = format!("{password}x");
        let wrong_settings =
            settings(EngineName::Mongodb, &format!("mongodb://datardo:{wrong}@{host}/?authSource=admin"));
        let error = Engines::new()
            .open(&wrong_settings, &timeout(20))
            .await
            .err()
            .map(|error| error.message)
            .unwrap_or_default();
        assert!(error.contains("Authentication failed"), "{error}");
        assert!(!error.contains(&wrong) && !error.contains(&password));
    }

    #[tokio::test]
    async fn mongodb_over_tls_checked_against_the_ca_file() {
        let Some(uri) = needed(servers().await.mongo_standalone, "MongoDB standalone") else { return };
        let Some(port) = tls_proxy(&host_of(&uri)).await else { return };
        let uri = format!("mongodb://localhost:{port}/?directConnection=true");
        let info = hello(with_ca(settings(EngineName::Mongodb, &uri))).await;
        assert_eq!(info["isWritablePrimary"], json!(true));
        let mut untrusted = settings(EngineName::Mongodb, &uri);
        untrusted.tls = Some(ClientTls::default());
        untrusted.connect_timeout_ms = 2000;
        assert!(Engines::new().open(&untrusted, &timeout(20)).await.is_err());
    }
}

fn redis_url() -> Option<String> {
    std::env::var("DATARDO_TEST_REDIS_URL").ok().filter(|url| !url.is_empty())
}

async fn redis() -> Option<String> {
    needed(servers().await.redis, "Redis")
}

fn text(reply: Option<EngineReply>) -> String {
    match reply {
        Some(EngineReply::Redis(RedisReply::Bytes(bytes))) => bytes.as_text().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// The databases of the tests on a shared Redis server: 14 and 15 (docs/testing.md).
const DATABASE: u32 = 14;
const OTHER: u32 = 15;

mod connection_connect_on_redis {
    use super::*;

    #[tokio::test]
    async fn what_the_server_is_and_it_is_accepted() {
        let Some(url) = redis().await else { return };
        let client = RedisClient::open(&url).await;
        let info = text(client.say(&["INFO", "server"]).await);
        assert!(info.contains("redis_version:"), "{info}");
        client.close().await;
    }

    #[tokio::test]
    async fn bytes_survive_each_request_runs_in_its_database_keys_is_never_sent() {
        let Some(url) = redis().await else { return };
        let client = RedisClient::open(&url).await;
        let bytes = Bytes(vec![0xff, 0x00, 0xfe, 0x41]);
        let key = format!("datardo:m6:{}", new_password());
        let word = |text: &str| Bytes::from_text(text);
        client.send(redis_command_bytes(DATABASE, vec![word("SET"), word(&key), bytes.clone()])).await;
        let got = client.send(redis_command(DATABASE, &["GET", &key])).await;
        assert!(matches!(got, Some(EngineReply::Redis(RedisReply::Bytes(read))) if read == bytes));
        let elsewhere = client.send(redis_command(OTHER, &["GET", &key])).await;
        assert!(matches!(elsewhere, Some(EngineReply::Redis(RedisReply::Null))));
        let hash = format!("{key}:h");
        client.send(redis_command(DATABASE, &["HSET", &hash, "f", "v"])).await;
        let all = client.send(redis_command(DATABASE, &["HGETALL", &hash])).await;
        let expected = RedisReply::Map {
            kind: MapTag::Map,
            entries: vec![(RedisReply::Bytes(word("f")), RedisReply::Bytes(word("v")))],
        };
        assert!(matches!(all, Some(EngineReply::Redis(map)) if map == expected));
        client.send(redis_command(DATABASE, &["DEL", &key, &hash])).await;
        let keys = client.result(redis_command(0, &["KEYS", "*"])).await;
        assert!(keys.is_err_and(|error| error.message.contains("never sends KEYS")));
        client.close().await;
    }

    #[tokio::test]
    async fn a_user_and_its_password_a_wrong_one_gives_the_server_reason_without_the_password() {
        let Some(url) = redis().await else { return };
        let user = format!("datardo-test-{}", &new_password()[16..]);
        let password = new_password();
        let admin = RedisClient::open(&url).await;
        admin.say(&["ACL", "SETUSER", &user, "on", &format!(">{password}"), "~*", "+@all"]).await;
        let at = url.replace("redis://", &format!("redis://{user}:{password}@"));
        let client = RedisClient::open(&at).await;
        assert!(text(client.say(&["INFO", "server"]).await).contains("redis_version:"));
        client.close().await;
        let wrong = format!("{password}x");
        let wrong_url = url.replace("redis://", &format!("redis://{user}:{wrong}@"));
        let error = Engines::new()
            .open(&settings(EngineName::Redis, &wrong_url), &timeout(20))
            .await
            .err()
            .map(|error| error.message)
            .unwrap_or_default();
        assert!(error.contains("WRONGPASS invalid username-password pair or user is disabled"), "{error}");
        assert!(!error.contains(&wrong));
        admin.say(&["ACL", "DELUSER", &user]).await;
        admin.close().await;
    }

    #[tokio::test]
    async fn a_client_the_server_closes_is_reported_as_dropped() {
        let Some(url) = redis().await else { return };
        let client = RedisClient::open(&url).await;
        let (tell, mut dropped) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = client.engines.on_drop(Arc::new(move |connection: &ConnectionId, reason: &str| {
            let _ = tell.send(format!("{connection}: {reason}"));
        }));
        // Only this test's client is closed: other tests and other runs share the Redis server.
        let own = match client.say(&["CLIENT", "ID"]).await {
            Some(EngineReply::Redis(RedisReply::Number(id))) => id.to_string(),
            other => format!("{other:?}"),
        };
        let killer = RedisClient::open(&url).await;
        killer.say(&["CLIENT", "KILL", "ID", &own]).await;
        killer.close().await;
        let reason = tokio::time::timeout(Duration::from_secs(10), dropped.recv()).await.ok().flatten();
        assert_eq!(reason.as_deref(), Some("c-test: The connection to Redis was closed."));
        assert!(!client.engines.is_connected(&client.id));
    }

    #[tokio::test]
    async fn over_tls_rediss_checked_against_the_ca_file() {
        let Some(url) = redis().await else { return };
        if redis_url().is_some_and(|url| url.contains('@')) {
            eprintln!("skipped: the Redis of DATARDO_TEST_REDIS_URL has a password");
            return;
        }
        let Some(port) = tls_proxy(&host_of(&url)).await else { return };
        let engines = Engines::new();
        let id = ConnectionId::from("c-tls".to_owned());
        let secure = with_ca(settings(EngineName::Redis, &format!("rediss://localhost:{port}")));
        let connected = engines.connect(&id, &secure, &timeout(20)).await;
        assert!(connected.is_ok(), "{connected:?}");
        let request = datardo_shared::engine_request::ConnectionRequest {
            connection: id,
            request: datardo_shared::engine_request::EngineRequest::Redis(redis_command(0, &["PING"])),
        };
        let pong = engines.send(&request, &timeout(20)).await;
        assert!(matches!(pong, Ok(EngineReply::Redis(RedisReply::Bytes(bytes))) if bytes.as_text() == Some("PONG")));
        engines.disconnect_all().await;
    }
}

mod connection_test {
    use super::*;

    #[tokio::test]
    async fn a_redis_server_that_does_not_answer_fails_with_didnt_answer_in_5_seconds() {
        let Ok(silent) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return };
        let port = silent.local_addr().map_or(0, |address| address.port());
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = silent.accept().await {
                held.push(socket);
            }
        });
        let started = Instant::now();
        let quiet = datardo_engines::ClientSettings::new(EngineName::Redis, format!("redis://127.0.0.1:{port}"), 5000);
        let error = Engines::new().open(&quiet, &timeout(30)).await.err().map(|error| error.message);
        assert_eq!(error, Some(format!("Redis 127.0.0.1:{port} didn't answer in 5 seconds")));
        assert!(started.elapsed() < Duration::from_secs(15));
    }
}
