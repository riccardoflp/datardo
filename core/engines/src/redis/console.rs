//! The console's own connection to Redis (`console.connect`): a socket of its own, through the same TLS options and SSH
//! tunnel as the connection, that sends each command as an array of bytes and reads each reply with every RESP type
//! kept apart (`resp.rs`). It sends nothing by itself: no `HELLO`, no `AUTH`, no `SELECT`; the console says them as
//! steps of its plans. A server error is a reply, not a failure: the console shows it under its command. Ported from
//! `src/engines/redis/console-client.ts`.
//!
//! It is the one client of Datardo that sends `KEYS`, and only when the user types it in the console, which confirms
//! it on a large database (`console.classify`); the ordinary clients never do (R9.3).

use crate::engine::{Client, DropListener, EngineClient, EngineReply, cancellable, seconds_text, within};
use crate::error::EngineError;
use crate::redis::open_socket;
use crate::redis::pipe::{Answer, Pipe, answer_first, fail_answer};
use crate::redis::resp::{ReadReply, encode_command};
use crate::settings::ClientSettings;
use crate::transport::mask::{masked_error, secrets_of};
use crate::transport::tunnel::open_direct_or_through;
use datardo_shared::engine_request::EngineRequest;
use datardo_shared::typed_reply::ConsoleAnswer;
use futures_util::future::BoxFuture;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// The message of a command whose connection closed before its reply arrived.
pub const CLOSED_BEFORE_REPLY: &str = "The console's connection closed before the reply arrived.";

/// The message of a command sent on the console's connection once it is closed.
pub const CLOSED: &str = "The console's connection is closed.";

/// The reason of a drop of the console's connection.
pub const DROPPED: &str = "The console's connection closed.";

/// The client of the console on an open socket.
struct ConsoleClient {
    pipe: Pipe<Answer>,
}

impl ConsoleClient {
    async fn carry_out(&self, request: &EngineRequest, cancel: &CancellationToken) -> Result<EngineReply, EngineError> {
        let EngineRequest::Redis(request) = request else {
            return Err(EngineError::new("A MongoDB request cannot be sent to Redis."));
        };
        if self.pipe.is_closed() {
            return Err(EngineError::new(CLOSED));
        }
        let (sender, receiver) = oneshot::channel::<ReadReply>();
        self.pipe.enqueue(sender, encode_command(&request.command)).map_err(|_| EngineError::new(CLOSED))?;
        // A command typed in the console waits until it is stopped, unless the request gives a time limit; one given
        // up has its reply read and dropped, so that the order holds.
        let limit = request.time_limit_ms;
        let late = || {
            EngineError::new(format!("Redis did not answer in {} seconds.", seconds_text(limit.unwrap_or_default())))
        };
        let waiting = async { receiver.await.map_err(|_| EngineError::new(CLOSED_BEFORE_REPLY)) };
        let read = cancellable(cancel, within(limit.map(Duration::from_millis), late, waiting)).await?;
        Ok(EngineReply::Console(ConsoleAnswer { reply: read.reply, bytes: read.bytes }))
    }
}

impl EngineClient for ConsoleClient {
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

/// Opens the console's own connection, directly or through the SSH tunnel; its errors hold no secret.
///
/// # Errors
/// When the server cannot be reached, its errors without secrets.
pub async fn open_console_client(settings: &ClientSettings, cancel: &CancellationToken) -> Result<Client, EngineError> {
    let secrets = secrets_of(settings);
    let opening = open_direct_or_through(settings, cancel, None, |direct, servername| async move {
        let stream = open_socket(&direct, servername.as_deref(), cancel).await?;
        // A push the server sends by itself, with no command waiting, has nobody to answer.
        let pipe = Pipe::start(stream, Box::new(answer_first), fail_answer(), DROPPED);
        Ok(Arc::new(ConsoleClient { pipe }) as Client)
    });
    cancellable(cancel, opening).await.map_err(|error| masked_error(error, &secrets))
}
