//! The Pub/Sub page's own connection to Redis (`pubsub.subscribe`): a socket of its own, through the same TLS options
//! and SSH tunnel as the connection, apart from the connection's ordinary client and from the console's, since a
//! connection that subscribes runs no other command on RESP2 and a flood of messages must not delay the keys tabs.
//! Ported from `src/engines/redis/pubsub-client.ts`.
//!
//! It sends what it is given, as the console's connection does, and reads every reply with its RESP type kept. A
//! message the server pushes (`message`, `pmessage`), as a RESP3 push or a RESP2 array, goes to the listener with its
//! bytes as they arrived; the confirmations of `SUBSCRIBE`, `PSUBSCRIBE`, `UNSUBSCRIBE` and `PUNSUBSCRIBE`, one per
//! name, answer their command together. An error of the server fails its command, with the first word of the message
//! as its code (`NOPERM`, `NOPROTO`, `ERR unknown command`).

use crate::engine::{Client, DropListener, EngineClient, EngineReply, cancellable};
use crate::error::EngineError;
use crate::redis::open_socket;
use crate::redis::pipe::{Dispatch, Fail, Pipe};
use crate::redis::resp::encode_command;
use crate::settings::ClientSettings;
use crate::transport::mask::{masked_error, secrets_of};
use crate::transport::tunnel::open_direct_or_through;
use datardo_shared::engine_request::{EngineRequest, RedisReply};
use datardo_shared::json::Bytes;
use datardo_shared::typed_reply::{TypedReply, redis_reply_of};
use futures_util::future::BoxFuture;
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// A message the server pushed to the page's connection: its channel, the pattern it matched, and its bytes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PubSubPush {
    /// The channel.
    pub channel: Bytes,
    /// The pattern it matched, for a `pmessage`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Bytes>,
    /// The message, its bytes as they arrived.
    pub message: Bytes,
}

/// What receives the messages the server pushes.
pub type PubSubListener = Arc<dyn Fn(PubSubPush) + Send + Sync>;

/// The message of a command whose connection closed before its reply arrived.
const CLOSED_BEFORE_REPLY: &str = "The Pub/Sub connection closed before the reply arrived.";

/// The commands answered by one confirmation per name.
const CONFIRMED: [&str; 4] = ["SUBSCRIBE", "PSUBSCRIBE", "UNSUBSCRIBE", "PUNSUBSCRIBE"];

/// The kinds of the confirmations the server sends for them.
const CONFIRMATIONS: [&str; 4] = ["subscribe", "psubscribe", "unsubscribe", "punsubscribe"];

/// A command sent and waiting for its replies.
struct Waiting {
    expected: usize,
    replies: Vec<TypedReply>,
    answer: Option<oneshot::Sender<Result<RedisReply, EngineError>>>,
}

fn word_of(reply: Option<&TypedReply>) -> Option<String> {
    match reply? {
        TypedReply::Bulk { bytes } => Some(String::from_utf8_lossy(&bytes.0).into_owned()),
        TypedReply::Simple { text } => Some(text.clone()),
        _ => None,
    }
}

fn bytes_of(reply: Option<&TypedReply>) -> Option<Bytes> {
    match reply? {
        TypedReply::Bulk { bytes } => Some(bytes.clone()),
        _ => None,
    }
}

/// What a push or an array of the server is.
enum Pushed {
    Message(PubSubPush),
    Confirmation,
}

fn push_of(reply: &TypedReply) -> Option<Pushed> {
    let (TypedReply::Push { items } | TypedReply::Array { items }) = reply else {
        return None;
    };
    let kind = word_of(items.first())?;
    if kind == "message" && items.len() == 3 {
        return Some(Pushed::Message(PubSubPush {
            channel: bytes_of(items.get(1))?,
            pattern: None,
            message: bytes_of(items.get(2))?,
        }));
    }
    if kind == "pmessage" && items.len() == 4 {
        return Some(Pushed::Message(PubSubPush {
            pattern: Some(bytes_of(items.get(1))?),
            channel: bytes_of(items.get(2))?,
            message: bytes_of(items.get(3))?,
        }));
    }
    CONFIRMATIONS.contains(&kind.as_str()).then_some(Pushed::Confirmation)
}

/// The code of an error of the server: what its message starts with.
#[must_use]
pub fn error_code(message: &str) -> String {
    if message.starts_with("ERR unknown command") {
        return "ERR unknown command".to_owned();
    }
    message.split(' ').next().unwrap_or(message).to_owned()
}

/// Gives a reply to the command waiting first; `true` when it has all its replies.
fn answer(waiting: &mut Waiting, reply: TypedReply) -> bool {
    if let TypedReply::Error { message } = reply {
        let code = error_code(&message);
        if let Some(sender) = waiting.answer.take() {
            let _ = sender.send(Err(EngineError::with_code(message, code.as_str())));
        }
        return true;
    }
    waiting.replies.push(reply);
    if waiting.replies.len() < waiting.expected {
        return false;
    }
    let mut replies: Vec<RedisReply> = waiting.replies.iter().map(redis_reply_of).collect();
    let reply =
        if waiting.expected == 1 { replies.pop().unwrap_or(RedisReply::Null) } else { RedisReply::Array(replies) };
    // The caller may have given up: the reply is dropped.
    if let Some(sender) = waiting.answer.take() {
        let _ = sender.send(Ok(reply));
    }
    true
}

/// How many replies a command gets: one per name for the commands of subscriptions, else one.
fn expected_replies(command: &[Bytes]) -> usize {
    let name = command.first().map(|word| String::from_utf8_lossy(&word.0).to_uppercase()).unwrap_or_default();
    if CONFIRMED.contains(&name.as_str()) { command.len().saturating_sub(1).max(1) } else { 1 }
}

/// What arrived: a message goes to the listener, a reply to the command waiting first.
fn dispatch(listener: PubSubListener) -> Dispatch<Waiting> {
    Box::new(move |waiting, read| {
        if let Some(Pushed::Message(push)) = push_of(&read.reply) {
            listener(push);
            return;
        }
        // A confirmation of a command already given up has nobody to answer.
        let Some(head) = waiting.front_mut() else { return };
        if answer(head, read.reply) {
            waiting.pop_front();
        }
    })
}

fn fail() -> Fail<Waiting> {
    Box::new(|waiting: Waiting| {
        if let Some(sender) = waiting.answer {
            let _ = sender.send(Err(EngineError::new(CLOSED_BEFORE_REPLY)));
        }
    })
}

/// The client of the page on an open socket.
struct PubSubClient {
    pipe: Pipe<Waiting>,
}

impl PubSubClient {
    async fn carry_out(&self, request: &EngineRequest, cancel: &CancellationToken) -> Result<EngineReply, EngineError> {
        let EngineRequest::Redis(request) = request else {
            return Err(EngineError::new("A MongoDB request cannot be sent to Redis."));
        };
        if self.pipe.is_closed() {
            return Err(EngineError::new("The Pub/Sub connection is closed."));
        }
        let (sender, receiver) = oneshot::channel();
        let waiting =
            Waiting { expected: expected_replies(&request.command), replies: Vec::new(), answer: Some(sender) };
        self.pipe
            .enqueue(waiting, encode_command(&request.command))
            .map_err(|_| EngineError::new("The Pub/Sub connection is closed."))?;
        let reply = cancellable(cancel, async {
            receiver.await.unwrap_or_else(|_| Err(EngineError::new(CLOSED_BEFORE_REPLY)))
        })
        .await?;
        Ok(EngineReply::Redis(reply))
    }
}

impl EngineClient for PubSubClient {
    fn send<'a>(
        &'a self,
        request: &'a EngineRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<EngineReply, EngineError>> {
        Box::pin(self.carry_out(request, cancel))
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        self.pipe.close();
        Box::pin(async {})
    }

    fn on_drop(&self, listener: DropListener) {
        self.pipe.on_drop(listener);
    }
}

/// Opens the page's own connection, directly or through the SSH tunnel; the messages it receives go to `listener`.
/// Its errors hold no secret.
///
/// # Errors
/// When the server cannot be reached, its errors without secrets.
pub async fn open_pub_sub_client(
    settings: &ClientSettings,
    cancel: &CancellationToken,
    listener: PubSubListener,
) -> Result<Client, EngineError> {
    let secrets = secrets_of(settings);
    let opening = open_direct_or_through(settings, cancel, None, |direct, servername| async move {
        let stream = open_socket(&direct, servername.as_deref(), cancel).await?;
        let pipe = Pipe::start(stream, dispatch(listener), fail(), "The Pub/Sub connection closed.");
        Ok(Arc::new(PubSubClient { pipe }) as Client)
    });
    cancellable(cancel, opening).await.map_err(|error| masked_error(error, &secrets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::engine_request::redis_command;

    #[test]
    fn a_message_a_pattern_message_and_a_confirmation_are_told_apart() {
        let bulk = |text: &str| TypedReply::Bulk { bytes: Bytes::from_text(text) };
        let message = TypedReply::Push { items: vec![bulk("message"), bulk("orders"), bulk("hi")] };
        assert!(matches!(push_of(&message), Some(Pushed::Message(PubSubPush { pattern: None, .. }))));
        let pattern = TypedReply::Array { items: vec![bulk("pmessage"), bulk("o*"), bulk("orders"), bulk("hi")] };
        assert!(matches!(push_of(&pattern), Some(Pushed::Message(PubSubPush { pattern: Some(_), .. }))));
        let confirmation = TypedReply::Push {
            items: vec![
                bulk("subscribe"),
                bulk("orders"),
                TypedReply::Integer { value: datardo_shared::json::BigInt(1) },
            ],
        };
        assert!(matches!(push_of(&confirmation), Some(Pushed::Confirmation)));
        assert_eq!(expected_replies(&redis_command(0, &["SUBSCRIBE", "a", "b"]).command), 2);
        assert_eq!(expected_replies(&redis_command(0, &["UNSUBSCRIBE"]).command), 1);
        assert_eq!(expected_replies(&redis_command(0, &["PING"]).command), 1);
    }

    #[test]
    fn the_code_of_an_error_is_its_first_word() {
        assert_eq!(error_code("NOPERM this user has no permissions"), "NOPERM");
        assert_eq!(error_code("ERR unknown command 'PUBSUB'"), "ERR unknown command");
    }
}
