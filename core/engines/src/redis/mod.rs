//! The Redis engine (D11, D12): one client per connection, in RESP3 (RESP2 on a server that does not know `HELLO`),
//! named `datardo`, with the TLS settings of the connection. Commands are sent as bytes in the database each request
//! names; `KEYS` is never sent (R9.3). The client does not reconnect by itself: `connection.reconnect` decides. Ported
//! from `src/engines/redis/index.ts`.
//!
//! The client reads and writes its socket itself (`pipe.rs`, `resp.rs`), as the console's and the Pub/Sub page's
//! connections do, so that all three share one TLS (checked against the real host through a tunnel, with the
//! exception of host names apart from that of certificates) and one reader of RESP.

pub mod address;
pub mod console;
pub(crate) mod pipe;
pub mod pubsub;
pub mod resp;
pub(crate) mod select;

use crate::engine::{Client, DropListener, Engine, EngineClient, EngineReply, cancellable, seconds_text, within};
use crate::error::EngineError;
use crate::redis::address::{RedisAddress, redis_address};
use crate::redis::pipe::{Answer, Pipe, answer_first, fail_answer};
use crate::redis::resp::{ReadReply, encode_command};
use crate::redis::select::{Enqueue, Pending, Selected, send_in_database};
use crate::settings::ClientSettings;
use crate::transport::mask::{masked_error, secrets_of};
use crate::transport::socket::{BoxStream, TlsSetup, open_stream};
use crate::transport::tls::{server_name, tls_config};
use crate::transport::tunnel::open_direct_or_through;
use datardo_shared::engine_request::{EngineName, EngineRequest};
use datardo_shared::json::Bytes;
use datardo_shared::typed_reply::{TypedReply, redis_reply_of};
use futures_util::future::BoxFuture;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// The name the server sees for Datardo's clients (`CLIENT SETNAME`).
pub const CLIENT_NAME: &str = "datardo";

/// The message of a command sent on a client that is closed.
pub const CLIENT_CLOSED: &str = "The client is closed";

/// The message of a command whose socket closed before its reply arrived.
pub const SOCKET_CLOSED: &str = "Socket closed unexpectedly";

/// The reason of a drop of the ordinary client.
pub const DROPPED: &str = "The connection to Redis was closed.";

fn no_answer(address: &RedisAddress, settings: &ClientSettings) -> EngineError {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let seconds = (settings.connect_timeout_ms as f64 / 1000.0).round() as u64;
    EngineError::new(format!("Redis {}:{} didn't answer in {seconds} seconds", address.host, address.port))
}

/// The TLS of a connection: when the scheme is `rediss:` or the connection has TLS settings, checked against
/// `servername`.
async fn tls_of(
    settings: &ClientSettings,
    address: &RedisAddress,
    servername: &str,
) -> Result<Option<TlsSetup>, EngineError> {
    if !address.tls && settings.tls.is_none() {
        return Ok(None);
    }
    let tls = settings.tls.clone().unwrap_or_default();
    Ok(Some(TlsSetup { config: tls_config(&tls).await?, server_name: server_name(servername)? }))
}

/// Opens the socket, plain or TLS, within the time to find the server.
pub(crate) async fn open_socket(
    settings: &ClientSettings,
    servername: Option<&str>,
    cancel: &CancellationToken,
) -> Result<BoxStream, EngineError> {
    let address = redis_address(&settings.connection_string)?;
    let tls = tls_of(settings, &address, servername.unwrap_or(&address.host)).await?;
    let limit = Some(Duration::from_millis(settings.connect_timeout_ms));
    cancellable(cancel, within(limit, || no_answer(&address, settings), open_stream(&address.host, address.port, tls)))
        .await
}

/// A command written, and its reply to come; a closed client fails with `closed`.
pub(crate) fn ask(pipe: &Pipe<Answer>, words: &[Bytes], closed: &'static str) -> Result<Pending, EngineError> {
    let (sender, receiver) = oneshot::channel::<ReadReply>();
    pipe.enqueue(sender, encode_command(words)).map_err(|_| EngineError::new(closed))?;
    Ok(Box::pin(async move { receiver.await.map(|read| read.reply).map_err(|_| EngineError::new(SOCKET_CLOSED)) }))
}

/// The commands of the ordinary client, written through its connection.
struct Queue<'a>(&'a Pipe<Answer>);

impl Enqueue for Queue<'_> {
    fn enqueue(&self, command: &[Bytes]) -> Result<Pending, EngineError> {
        ask(self.0, command, CLIENT_CLOSED)
    }
}

/// The replies of the ordinary client: a push the server sends by itself answers no command.
fn ordinary_dispatch(waiting: &mut VecDeque<Answer>, read: ReadReply) {
    if !matches!(read.reply, TypedReply::Push { .. }) {
        answer_first(waiting, read);
    }
}

/// A reply of the server that is an error, as an error.
fn checked(reply: TypedReply) -> Result<TypedReply, EngineError> {
    match reply {
        TypedReply::Error { message } => Err(EngineError::new(message)),
        other => Ok(other),
    }
}

/// The version of RESP the client speaks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Resp {
    Two,
    Three,
}

fn words(text: &[&str]) -> Vec<Bytes> {
    text.iter().map(|word| Bytes::from_text(word)).collect()
}

/// Opens a socket and says hello: `HELLO 3` with `AUTH` and `SETNAME`, or in RESP2 `AUTH` and `CLIENT SETNAME`.
async fn connect_with(address: &RedisAddress, tls: Option<TlsSetup>, resp: Resp) -> Result<Pipe<Answer>, EngineError> {
    let stream = open_stream(&address.host, address.port, tls).await?;
    let pipe = Pipe::start(stream, Box::new(ordinary_dispatch), fail_answer(), DROPPED);
    let user = if address.username.is_empty() { "default" } else { address.username.as_str() };
    let greetings: Vec<Vec<Bytes>> = match resp {
        Resp::Three => {
            let mut hello = words(&["HELLO", "3"]);
            if !address.password.is_empty() {
                hello.extend(words(&["AUTH", user, &address.password]));
            }
            hello.extend(words(&["SETNAME", CLIENT_NAME]));
            vec![hello]
        }
        Resp::Two => {
            let mut said = Vec::new();
            match (address.username.is_empty(), address.password.is_empty()) {
                (_, true) => {}
                (true, false) => said.push(words(&["AUTH", &address.password])),
                (false, false) => said.push(words(&["AUTH", &address.username, &address.password])),
            }
            said.push(words(&["CLIENT", "SETNAME", CLIENT_NAME]));
            said
        }
    };
    for greeting in greetings {
        let reply = match ask(&pipe, &greeting, CLIENT_CLOSED) {
            Ok(pending) => pending.await,
            Err(error) => Err(error),
        };
        if let Err(error) = reply.and_then(checked) {
            pipe.close();
            return Err(error);
        }
    }
    Ok(pipe)
}

fn is_hello_unknown(error: &EngineError) -> bool {
    let message = error.message.to_lowercase();
    message.contains("unknown command") && message.contains("hello")
}

/// The ordinary client of a connection.
struct RedisClient {
    pipe: Pipe<Answer>,
    selected: Selected,
    secrets: Vec<String>,
}

impl RedisClient {
    async fn carry_out(&self, request: &EngineRequest, cancel: &CancellationToken) -> Result<EngineReply, EngineError> {
        let EngineRequest::Redis(request) = request else {
            return Err(EngineError::new("A MongoDB request cannot be sent to Redis."));
        };
        let limit = request.time_limit_ms;
        let late = || {
            EngineError::new(format!("Redis did not answer in {} seconds.", seconds_text(limit.unwrap_or_default())))
        };
        let queue = Queue(&self.pipe);
        let sent = send_in_database(&self.selected, request, &queue);
        let reply = cancellable(cancel, within(limit.map(Duration::from_millis), late, sent)).await?;
        Ok(EngineReply::Redis(redis_reply_of(&checked(reply)?)))
    }
}

impl EngineClient for RedisClient {
    fn send<'a>(
        &'a self,
        request: &'a EngineRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<EngineReply, EngineError>> {
        Box::pin(
            async move { self.carry_out(request, cancel).await.map_err(|error| masked_error(error, &self.secrets)) },
        )
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        self.pipe.close();
        Box::pin(async {})
    }

    fn on_drop(&self, listener: DropListener) {
        self.pipe.on_drop(listener);
    }
}

/// Opens the ordinary client with the settings it is given, and the host its TLS certificate is checked against.
async fn open_client(
    settings: ClientSettings,
    servername: Option<String>,
    secrets: Vec<String>,
) -> Result<Client, EngineError> {
    let address = redis_address(&settings.connection_string)?;
    let tls = tls_of(&settings, &address, servername.as_deref().unwrap_or(&address.host)).await?;
    let limit = Some(Duration::from_millis(settings.connect_timeout_ms));
    let attempt =
        |resp: Resp| within(limit, || no_answer(&address, &settings), connect_with(&address, tls.clone(), resp));
    let pipe = match attempt(Resp::Three).await {
        Err(error) if is_hello_unknown(&error) => attempt(Resp::Two).await?,
        other => other?,
    };
    Ok(Arc::new(RedisClient { pipe, selected: Selected::at_start(), secrets }))
}

/// The Redis engine.
#[derive(Clone, Copy, Default, Debug)]
pub struct RedisEngine;

impl Engine for RedisEngine {
    fn name(&self) -> EngineName {
        EngineName::Redis
    }

    fn open<'a>(
        &'a self,
        settings: &'a ClientSettings,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Client, EngineError>> {
        Box::pin(async move {
            let secrets = secrets_of(settings);
            let opening = open_direct_or_through(settings, cancel, None, |direct, servername| {
                open_client(direct, servername, secrets.clone())
            });
            cancellable(cancel, opening).await.map_err(|error| masked_error(error, &secrets))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::json::BigInt;

    mod the_redis_engine {
        use super::*;

        #[test]
        fn gives_replies_back_with_strings_as_bytes_and_maps_as_entries() {
            let reply = TypedReply::Array {
                items: vec![
                    TypedReply::Bulk { bytes: Bytes(vec![0xff, 0x00, 0x41]) },
                    TypedReply::Integer { value: BigInt(3) },
                    TypedReply::Null,
                    TypedReply::Map {
                        entries: vec![(
                            TypedReply::Bulk { bytes: Bytes::from_text("k") },
                            TypedReply::Bulk { bytes: Bytes::from_text("v") },
                        )],
                    },
                    TypedReply::Error { message: "ERR x".into() },
                ],
            };
            let json = datardo_shared::json::to_json(&redis_reply_of(&reply));
            let expected: RedisReply = serde_json::from_value(serde_json::json!([
                { "__datardo_bytes": "/wBB" },
                3,
                null,
                { "kind": "map", "entries": [[{ "__datardo_bytes": "aw==" }, { "__datardo_bytes": "dg==" }]] },
                { "kind": "error", "message": "ERR x" },
            ]))
            .unwrap_or(RedisReply::Null);
            assert_eq!(json, datardo_shared::json::to_json(&expected));
        }

        #[test]
        fn an_error_of_the_server_at_the_top_is_a_failure() {
            assert!(checked(TypedReply::Error { message: "WRONGTYPE".into() }).is_err());
            assert!(is_hello_unknown(&EngineError::new("ERR unknown command `HELLO`, with args beginning with: `3`")));
        }
    }
}
