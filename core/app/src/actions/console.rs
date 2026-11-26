//! Ported from `src/main/actions/console.ts`
//!
//! The actions of the console area: the app steps of `console.connect` (`console.open`, `console.hello`,
//! `console.auth`, `console.setname`, `console.select`), of `console.stop` (`console.close`), of `console.clear` and of
//! `console.clear-history`. The password `HELLO` and `AUTH` send is read here from the secret storage and goes to the
//! console's client only: no step, no state and no line of the Log holds it.

use super::{action, at_once, fields, needed};
use crate::connections::{client_settings, find_connection, full_connection_string, thrown};
use crate::consoles::{change, close_client, console_now, save_history};
use crate::services::Services;
use datardo_engines::{EngineError, EngineReply, redis_address};
use datardo_features::connection::connect::REDIS_CONNECT_MS;
use datardo_features::console::connect::CONSOLE_CLIENT_NAME;
use datardo_features::console::text;
use datardo_features::console::types::console_client;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisRequest};
use datardo_shared::feature::StartedBy;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::consoles::{ConsoleChange, ConsoleStatus, ConsolesEvent, Protocol};
use datardo_shared::typed_reply::{ConsoleAnswer, TypedReply};
use std::sync::Arc;

fn connection_of(args: &Json) -> Result<ConnectionId, Thrown> {
    needed(args, "connection").map(ConnectionId::from)
}

/// Sends words on the console's client, past the watch of `console.run`: what `console.connect` says.
async fn send_words(
    services: &Services,
    connection: &ConnectionId,
    words: &[String],
    cancel: &CancellationToken,
) -> Result<ConsoleAnswer, Thrown> {
    let request = ConnectionRequest {
        connection: console_client(connection),
        request: EngineRequest::Redis(RedisRequest {
            database: 0,
            command: words.iter().map(|word| Bytes::from_text(word)).collect(),
            time_limit_ms: None,
        }),
    };
    match services.engines.send(&request, cancel).await {
        Ok(EngineReply::Console(answer)) => Ok(answer),
        Ok(_) => Err(thrown(&EngineError::new("The console's connection gave no reply."))),
        Err(error) => Err(thrown(&error)),
    }
}

/// The error of a reply, as a failure of the step; its code is the start of the message that says what it is.
fn fail_if_error(answer: &ConsoleAnswer) -> Result<(), Thrown> {
    let TypedReply::Error { message } = &answer.reply else { return Ok(()) };
    let error = if message.starts_with("NOPROTO") {
        EngineError::with_code(message.clone(), "NOPROTO")
    } else if message.starts_with("ERR unknown command") {
        EngineError::with_code(message.clone(), "ERR unknown command")
    } else {
        EngineError::new(message.clone())
    };
    Err(thrown(&error))
}

/// The password of the connection, from its connection string in the secret storage; empty when it has none.
fn password_of(services: &Services, connection: &ConnectionId) -> Result<String, Thrown> {
    let Some(full) = full_connection_string(services, connection) else { return Ok(String::new()) };
    redis_address(full.expose()).map(|address| address.password).map_err(|error| thrown(&error))
}

fn user_of(args: &Json) -> Option<String> {
    fields(args).get("user").and_then(Json::as_str).map(str::to_owned)
}

/// `console.open` `{ connection }`: opens the console's client, through the connection's TLS options and tunnel.
async fn open(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let saved = find_connection(&services, &connection);
    let settings =
        saved.as_ref().and_then(|saved| client_settings(&services, saved, REDIS_CONNECT_MS, StartedBy::User));
    let Some(settings) = settings else {
        let name = saved.map_or_else(|| connection.to_string(), |saved| saved.name);
        return Err(thrown(&EngineError::new(text::run::not_connected(&name))));
    };
    services.consoles.live(&connection, |live| {
        live.protocol = Protocol::Resp3;
        live.closing = false;
    });
    change(
        &services,
        &connection,
        ConsoleChange { status: Some(ConsoleStatus::Connecting), ..ConsoleChange::default() },
    );
    services
        .engines
        .open_console(&console_client(&connection), &settings, &cancel)
        .await
        .map_err(|error| thrown(&error))?;
    Ok(Json::Null)
}

/// `console.hello` `{ connection, user? }`: `HELLO 3`, with `AUTH` and the password when there is a user.
async fn hello(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let mut words = vec!["HELLO".to_owned(), "3".to_owned()];
    if let Some(user) = user_of(&args) {
        words.extend(["AUTH".to_owned(), user, password_of(&services, &connection)?]);
    }
    words.extend(["SETNAME".to_owned(), CONSOLE_CLIENT_NAME.to_owned()]);
    fail_if_error(&send_words(&services, &connection, &words, &cancel).await?)?;
    services.consoles.live(&connection, |live| live.protocol = Protocol::Resp3);
    Ok(Json::Null)
}

/// `console.auth` `{ connection, user }`: `AUTH` on a server without RESP3.
async fn auth(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let user = user_of(&args).unwrap_or_else(|| "default".to_owned());
    let words = vec!["AUTH".to_owned(), user, password_of(&services, &connection)?];
    fail_if_error(&send_words(&services, &connection, &words, &cancel).await?)?;
    services.consoles.live(&connection, |live| live.protocol = Protocol::Resp2);
    Ok(Json::Null)
}

/// `console.setname` and `console.select` `{ connection, words }`: the words, as the step's text writes them.
async fn words(
    services: Arc<Services>,
    args: Json,
    cancel: CancellationToken,
    protocol: Option<Protocol>,
) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let list: Vec<String> = fields(&args)
        .get("words")
        .and_then(Json::as_array)
        .map(|words| words.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    fail_if_error(&send_words(&services, &connection, &list, &cancel).await?)?;
    if let Some(protocol) = protocol {
        services.consoles.live(&connection, |live| live.protocol = protocol);
    }
    Ok(Json::Null)
}

/// `console.close` `{ connection }`: the first step of `console.stop`.
async fn close(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let running = console_now(&services, &connection).is_some_and(|console| console.status == ConsoleStatus::Running);
    services.consoles.live(&connection, |live| live.stopping = running);
    change(
        &services,
        &connection,
        ConsoleChange { status: Some(ConsoleStatus::Connecting), ..ConsoleChange::default() },
    );
    close_client(&services, &connection).await;
    Ok(Json::Null)
}

/// The actions of the console area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let opening = Arc::clone(services);
    let greeting = Arc::clone(services);
    let authenticating = Arc::clone(services);
    let naming = Arc::clone(services);
    let selecting = Arc::clone(services);
    let closing = Arc::clone(services);
    let clearing = Arc::clone(services);
    let forgetting = Arc::clone(services);
    vec![
        ("console.open", action(move |args, cancel, _| open(Arc::clone(&opening), args, cancel))),
        ("console.hello", action(move |args, cancel, _| hello(Arc::clone(&greeting), args, cancel))),
        ("console.auth", action(move |args, cancel, _| auth(Arc::clone(&authenticating), args, cancel))),
        (
            "console.setname",
            action(move |args, cancel, _| words(Arc::clone(&naming), args, cancel, Some(Protocol::Resp2))),
        ),
        ("console.select", action(move |args, cancel, _| words(Arc::clone(&selecting), args, cancel, None))),
        ("console.close", action(move |args, _, _| close(Arc::clone(&closing), args))),
        (
            "console.clear",
            at_once(move |args| {
                let connection = connection_of(args)?;
                clearing.state.dispatch(AppEvent::Consoles(ConsolesEvent::Cleared { connection }));
                Ok(Json::Null)
            }),
        ),
        (
            "console.clear-history",
            at_once(move |args| {
                let connection = connection_of(args)?;
                if console_now(&forgetting, &connection).is_some() {
                    change(
                        &forgetting,
                        &connection,
                        ConsoleChange { history: Some(Vec::new()), ..ConsoleChange::default() },
                    );
                }
                save_history(&forgetting, &connection, &[]);
                Ok(Json::Null)
            }),
        ),
        // A command queued before an EXEC that is confirmed: shown in the confirmation, sent before.
        ("console.queued", at_once(|_| Ok(Json::Null))),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    mod the_replies_of_the_steps {
        use super::*;

        fn error(message: &str) -> ConsoleAnswer {
            ConsoleAnswer { reply: TypedReply::Error { message: message.to_owned() }, bytes: 0 }
        }

        #[test]
        fn fail_with_the_code_that_lets_the_plan_go_on_without_resp3() {
            let failed = fail_if_error(&error("NOPROTO unsupported protocol version")).unwrap_err();
            assert_eq!(failed.code(), Some(&Json::from("NOPROTO")));
            let failed = fail_if_error(&error("ERR unknown command 'HELLO'")).unwrap_err();
            assert_eq!(failed.code(), Some(&Json::from("ERR unknown command")));
            let failed = fail_if_error(&error("WRONGPASS invalid username-password pair")).unwrap_err();
            assert_eq!(failed.code(), None);
            assert_eq!(failed.text(), "WRONGPASS invalid username-password pair");
        }

        #[test]
        fn pass_a_reply_that_is_no_error() {
            let ok = ConsoleAnswer { reply: TypedReply::Simple { text: "OK".to_owned() }, bytes: 2 };
            assert!(fail_if_error(&ok).is_ok());
        }
    }
}
