//! The console's and the Pub/Sub page's own connections to a real Redis server (docs/testing.md): the console sends
//! what it is given, nothing by itself, and keeps each RESP type apart, a server error being a reply; the Pub/Sub
//! connection hands each message pushed, with its channel, its pattern and its bytes, to its listener, and a server
//! error fails its command.

mod common;

use common::{RedisClient, needed, new_password, servers, settings, timeout};
use datardo_engines::{EngineReply, Engines, PubSubPush};
use datardo_shared::engine_request::{
    ConnectionRequest, EngineName, EngineRequest, RedisRequest, redis_command, redis_command_bytes,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{BigInt, Bytes};
use datardo_shared::typed_reply::TypedReply;
use std::sync::Arc;
use std::time::Duration;

async fn redis() -> Option<String> {
    needed(servers().await.redis, "Redis")
}

struct Console {
    engines: Arc<Engines>,
    id: ConnectionId,
}

impl Console {
    async fn open(url: &str) -> Self {
        let engines = Engines::new();
        let id = ConnectionId::from("c-test:console".to_owned());
        let opened = engines.open_console(&id, &settings(EngineName::Redis, url), &timeout(20)).await;
        assert!(opened.is_ok(), "{opened:?}");
        Self { engines, id }
    }

    async fn reply(&self, request: RedisRequest) -> TypedReply {
        let request = ConnectionRequest { connection: self.id.clone(), request: EngineRequest::Redis(request) };
        match self.engines.send(&request, &timeout(20)).await {
            Ok(EngineReply::Console(answer)) => answer.reply,
            other => TypedReply::Error { message: format!("not an answer of the console: {other:?}") },
        }
    }

    async fn say(&self, words: &[&str]) -> TypedReply {
        self.reply(redis_command(0, words)).await
    }
}

fn bulk(text: &str) -> TypedReply {
    TypedReply::Bulk { bytes: Bytes::from_text(text) }
}

mod console_connect {
    use super::*;

    #[tokio::test]
    async fn sends_nothing_by_itself_and_keeps_each_resp_type_apart() {
        let Some(url) = redis().await else { return };
        let console = Console::open(&url).await;
        // Nothing was said before: the connection speaks RESP2 until the console says HELLO 3.
        assert_eq!(console.say(&["PING"]).await, TypedReply::Simple { text: "PONG".to_owned() });
        assert!(matches!(console.say(&["HELLO", "3"]).await, TypedReply::Map { .. }));
        assert_eq!(console.say(&["SELECT", "14"]).await, TypedReply::Simple { text: "OK".to_owned() });
        let key = format!("datardo:console:{}", new_password());
        let bytes = Bytes(vec![0xff, 0x00, 0x41]);
        console
            .reply(redis_command_bytes(0, vec![Bytes::from_text("SET"), Bytes::from_text(&key), bytes.clone()]))
            .await;
        assert_eq!(console.say(&["GET", &key]).await, TypedReply::Bulk { bytes });
        assert_eq!(console.say(&["DEL", &key]).await, TypedReply::Integer { value: BigInt(1) });
        assert_eq!(console.say(&["GET", &key]).await, TypedReply::Null);
        let set = format!("{key}:s");
        console.say(&["SADD", &set, "a"]).await;
        assert_eq!(console.say(&["SMEMBERS", &set]).await, TypedReply::Set { items: vec![bulk("a")] });
        console.say(&["DEL", &set]).await;
        // KEYS is sent here alone, when the user types it.
        assert!(
            matches!(console.say(&["KEYS", &format!("{key}*")]).await, TypedReply::Array { items } if items.is_empty())
        );
        console.engines.disconnect_all().await;
    }

    #[tokio::test]
    async fn a_server_error_is_a_reply_and_the_connection_goes_on() {
        let Some(url) = redis().await else { return };
        let console = Console::open(&url).await;
        let reply = console.say(&["NOSUCHCOMMAND", "x"]).await;
        assert!(
            matches!(&reply, TypedReply::Error { message } if message.starts_with("ERR unknown command")),
            "{reply:?}"
        );
        assert_eq!(console.say(&["PING"]).await, TypedReply::Simple { text: "PONG".to_owned() });
        console.engines.disconnect_all().await;
    }
}

struct PubSub {
    engines: Arc<Engines>,
    id: ConnectionId,
    pushed: tokio::sync::mpsc::UnboundedReceiver<PubSubPush>,
}

impl PubSub {
    async fn open(url: &str) -> Self {
        let engines = Engines::new();
        let id = ConnectionId::from("c-test:pubsub".to_owned());
        let (tell, pushed) = tokio::sync::mpsc::unbounded_channel();
        let listener = Arc::new(move |push: PubSubPush| {
            let _ = tell.send(push);
        });
        let opened = engines.open_pub_sub(&id, &settings(EngineName::Redis, url), &timeout(20), listener).await;
        assert!(opened.is_ok(), "{opened:?}");
        Self { engines, id, pushed }
    }

    async fn result(&self, words: &[&str]) -> Result<EngineReply, datardo_engines::EngineError> {
        let request =
            ConnectionRequest { connection: self.id.clone(), request: EngineRequest::Redis(redis_command(0, words)) };
        self.engines.send(&request, &timeout(20)).await
    }

    async fn next(&mut self) -> Option<PubSubPush> {
        tokio::time::timeout(Duration::from_secs(5), self.pushed.recv()).await.ok().flatten()
    }
}

mod pubsub_subscribe {
    use super::*;

    #[tokio::test]
    async fn a_message_of_a_channel_and_one_through_a_pattern_reach_the_listener_with_their_bytes() {
        let Some(url) = redis().await else { return };
        let mut page = PubSub::open(&url).await;
        let channel = format!("datardo:pubsub:{}", new_password());
        let pattern = format!("{channel}*");
        assert!(page.result(&["SUBSCRIBE", &channel]).await.is_ok());
        assert!(page.result(&["PSUBSCRIBE", &pattern]).await.is_ok());
        let publisher = RedisClient::open(&url).await;
        let message = Bytes(vec![0xff, 0x00, 0x7f]);
        let published = publisher
            .send(redis_command_bytes(
                0,
                vec![Bytes::from_text("PUBLISH"), Bytes::from_text(&channel), message.clone()],
            ))
            .await;
        assert!(
            matches!(published, Some(EngineReply::Redis(datardo_shared::engine_request::RedisReply::Number(n))) if n == 2.0)
        );
        let mut pushes = vec![page.next().await, page.next().await];
        pushes.sort_by_key(|push| push.as_ref().map(|push| push.pattern.is_some()));
        assert_eq!(
            pushes,
            vec![
                Some(PubSubPush { channel: Bytes::from_text(&channel), pattern: None, message: message.clone() }),
                Some(PubSubPush {
                    channel: Bytes::from_text(&channel),
                    pattern: Some(Bytes::from_text(&pattern)),
                    message
                }),
            ]
        );
        assert!(page.result(&["UNSUBSCRIBE", &channel]).await.is_ok());
        assert!(page.result(&["PUNSUBSCRIBE", &pattern]).await.is_ok());
        publisher.close().await;
        page.engines.disconnect_all().await;
    }

    #[tokio::test]
    async fn a_server_error_fails_its_command() {
        let Some(url) = redis().await else { return };
        let page = PubSub::open(&url).await;
        let error = page.result(&["NOSUCHCOMMAND"]).await.err().map(|error| error.message).unwrap_or_default();
        assert!(error.starts_with("ERR unknown command"), "{error}");
        page.engines.disconnect_all().await;
    }
}
