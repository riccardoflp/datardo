//! Ported from `src/main/console-commands.ts`
//!
//! The commands typed in the consoles, in the core (`console.run`): what the window starts is run after the console's
//! client is opened again when it closed, a refused line is put in the output with its refusal, and the one engine
//! step of `console.run` is watched as it goes to the console's client, to put the command and its reply in the
//! output, follow the session and keep the line in the history.

use crate::consoles::{
    Pending, add_entry, after_connect, change, connect_console, console_now, is_connected, save_history, saved_history,
    until_opened,
};
use crate::services::Services;
use datardo_engines::EngineError;
use datardo_engines::redis::console::CLOSED_BEFORE_REPLY;
use datardo_features::console::history::{DEFAULT_HISTORY_SIZE, history_after};
use datardo_features::console::output::{REPLY_KEPT_BYTES, cut_note};
use datardo_features::console::parse_line::{ReadLine, command_arguments};
use datardo_features::console::secret_arguments::{masked_arguments, secret_arguments};
use datardo_features::console::session::{prompt_of, session_after, session_notes};
use datardo_features::console::stop::stopped_note;
use datardo_features::console::text;
use datardo_features::console::types::{console_owner, upper_words};
use datardo_features::runner::step_text::command_line;
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_runner::ports::{CancellationToken, EngineReply, Engines, PortFuture, StateHolder};
use datardo_runner::{Runner, StartOptions, Thrown};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, JsonObject};
use datardo_shared::state::consoles::{CommandArguments, ConsoleChange, ConsoleStatus, EntryRefusal, OutputEntry};
use datardo_shared::typed_reply::redis_reply_of;
use std::sync::{Arc, Weak};
use std::time::Instant;

/// The line as the output writes it: its arguments, each secret one `***`; for a line that cannot be read, its words.
#[must_use]
pub fn shown_line(line: &str) -> String {
    let read = command_arguments(line);
    let readable = matches!(read, ReadLine::Arguments { .. });
    let command: CommandArguments = match read {
        ReadLine::Arguments { arguments, .. } => arguments,
        ReadLine::Invalid { .. } => line.split_whitespace().map(Bytes::from_text).collect(),
    };
    if readable || !line.trim().is_empty() { command_line(&masked_arguments(&command)) } else { String::new() }
}

fn args_of(intent: &Intent) -> JsonObject {
    intent.args.as_ref().and_then(Json::as_object).cloned().unwrap_or_default()
}

/// `console.run`: opens the console's client first when it closed, waits while it opens, and puts a refused line in
/// the output with its refusal under it. The command sent and its reply are put there as its step goes
/// ([`WithConsoles`]).
async fn run_in_console(
    services: &Arc<Services>,
    runner: &Arc<Runner>,
    intent: Intent,
    connection: &ConnectionId,
) -> IntentResult {
    let state = services.state.get();
    if state.consoles.contains_key(connection.as_str()) && is_connected(&state, connection) {
        until_opened(services, connection).await;
        if console_now(services, connection).is_some_and(|console| console.status == ConsoleStatus::Closed) {
            let opened = connect_console(services, connection).await;
            if !matches!(opened, IntentResult::Done) {
                return opened;
            }
        }
    }
    let line = args_of(&intent).get("line").and_then(Json::as_str).unwrap_or("").to_owned();
    if let ReadLine::Arguments { arguments, .. } = command_arguments(&line)
        && !arguments.is_empty()
    {
        let pending = Pending { line: line.clone(), command: arguments, shown: shown_line(&line) };
        services.consoles.live(connection, |live| live.pending = Some(pending));
    }
    let before = console_now(services, connection);
    let result = runner.start(intent, StartOptions::default()).await;
    services.consoles.live(connection, |live| live.pending = None);
    if let (IntentResult::Refused { code, message }, Some(before)) = (&result, before) {
        add_entry(
            services,
            connection,
            OutputEntry {
                id: services.consoles.new_entry_id(),
                prompt: prompt_of(&before.session),
                line: shown_line(&line),
                sent_at: services.now(),
                took_ms: None,
                reply: None,
                protocol: before.session.protocol,
                refusal: Some(EntryRefusal {
                    code: code.to_string(),
                    message: message.clone(),
                    offers_pub_sub: code.as_str() == "console.run/subscribe",
                }),
                failure: None,
                notes: Vec::new(),
            },
        );
    }
    result
}

/// The count of commands kept, for **Clear console history** on a connection whose console is not open.
fn with_history_count(services: &Arc<Services>, intent: Intent, connection: &ConnectionId) -> Intent {
    if console_now(services, connection).is_some() {
        return intent;
    }
    let mut args = args_of(&intent);
    args.insert("count".to_owned(), Json::from(saved_history(services, connection).len()));
    Intent { args: Some(Json::Object(args)), ..intent }
}

/// Starts a feature from the window, with what the console adds around its features: `console.run` and
/// `console.stop` open the console's client again, `console.clear-history` counts a history whose console is not open.
pub async fn start_with_consoles(services: &Arc<Services>, runner: &Arc<Runner>, intent: Intent) -> IntentResult {
    let Some(connection) = intent.target.connection().cloned().filter(|_| services.consoles.started()) else {
        return runner.start(intent, StartOptions::default()).await;
    };
    match intent.feature.as_str() {
        "console.run" => run_in_console(services, runner, intent, &connection).await,
        "console.stop" => {
            let result = runner.start(intent, StartOptions::default()).await;
            if console_now(services, &connection).is_some_and(|console| console.status == ConsoleStatus::Connecting) {
                after_connect(services, &connection, &result);
            }
            result
        }
        "console.clear-history" => {
            let intent = with_history_count(services, intent, &connection);
            runner.start(intent, StartOptions::default()).await
        }
        _ => runner.start(intent, StartOptions::default()).await,
    }
}

fn history_size(services: &Services) -> i64 {
    match setting(&services.state.get().settings, "datardo.console.historySize") {
        #[allow(clippy::cast_possible_truncation)]
        Ok(SettingValue::Number(size)) => size as i64,
        _ => i64::try_from(DEFAULT_HISTORY_SIZE).unwrap_or(i64::MAX),
    }
}

/// The history after a line was sent, kept in the state and in the file when it changed.
fn keep_in_history(services: &Arc<Services>, connection: &ConnectionId, pending: &Pending) {
    let Some(console) = console_now(services, connection) else { return };
    let history =
        history_after(&console.history, &pending.line, &secret_arguments(&pending.command), history_size(services));
    if history != console.history {
        change(services, connection, ConsoleChange { history: Some(history.clone()), ..ConsoleChange::default() });
        save_history(services, connection, &history);
    }
}

fn milliseconds_since(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// Sends the command typed in the console, with the command and its reply in the output.
async fn send_typed(
    inner: &dyn Engines,
    services: &Arc<Services>,
    connection: &ConnectionId,
    pending: Pending,
    request: &ConnectionRequest,
    cancel: &CancellationToken,
) -> Result<EngineReply, Thrown> {
    let Some(console) = console_now(services, connection) else {
        return inner.send(request, cancel).await;
    };
    let started = Instant::now();
    let entry = OutputEntry {
        id: services.consoles.new_entry_id(),
        prompt: prompt_of(&console.session),
        line: pending.shown.clone(),
        sent_at: services.now(),
        took_ms: None,
        reply: None,
        protocol: console.session.protocol,
        refusal: None,
        failure: None,
        notes: Vec::new(),
    };
    add_entry(services, connection, entry.clone());
    let running = upper_words(&pending.command).into_iter().next().unwrap_or_default();
    change(
        services,
        connection,
        ConsoleChange {
            status: Some(ConsoleStatus::Running),
            running: Some(Some(running)),
            ..ConsoleChange::default()
        },
    );
    keep_in_history(services, connection, &pending);
    match inner.send(request, cancel).await {
        Ok(EngineReply::Console(answer)) => {
            let took_ms = milliseconds_since(started);
            let session = console_now(services, connection).map_or(console.session, |now| now.session);
            let mut notes = session_notes(&session, &pending.command, &answer.reply);
            if answer.bytes > REPLY_KEPT_BYTES {
                #[allow(clippy::cast_precision_loss)]
                notes.push(cut_note(answer.bytes as f64));
            }
            add_entry(
                services,
                connection,
                OutputEntry { reply: Some(answer.reply.clone()), took_ms: Some(took_ms), notes, ..entry },
            );
            change(
                services,
                connection,
                ConsoleChange {
                    status: Some(ConsoleStatus::Ready),
                    running: Some(None),
                    session: Some(session_after(&session, &pending.command, &answer.reply)),
                    last_reply_ms: Some(took_ms),
                    ..ConsoleChange::default()
                },
            );
            Ok(EngineReply::Console(answer))
        }
        Ok(other) => Ok(other),
        Err(error) => {
            let closed = matches!(&error, Thrown::Error(_)) && error.text() == CLOSED_BEFORE_REPLY;
            let stopping = services.consoles.live(connection, |live| std::mem::replace(&mut live.stopping, false));
            if stopping {
                let notes = vec![stopped_note(milliseconds_since(started))];
                add_entry(services, connection, OutputEntry { notes, ..entry });
                change(services, connection, ConsoleChange { running: Some(None), ..ConsoleChange::default() });
                return Err(Thrown::cancelled());
            }
            let failure = if closed { text::run::CLOSED_BEFORE_REPLY.to_owned() } else { error.text() };
            add_entry(services, connection, OutputEntry { failure: Some(failure), ..entry });
            let still_running =
                console_now(services, connection).is_some_and(|now| now.status == ConsoleStatus::Running);
            change(
                services,
                connection,
                ConsoleChange {
                    running: Some(None),
                    status: still_running.then_some(ConsoleStatus::Closed),
                    ..ConsoleChange::default()
                },
            );
            Err(if closed { Thrown::Error(EngineError::new(text::run::CLOSED_BEFORE_REPLY).to_json()) } else { error })
        }
    }
}

/// The engines as the runner uses them: a request to a console's client is the command typed in the console when it
/// is the one `console.run` was started with, and its command and reply go to the output; any other (`COMMAND INFO`)
/// is answered in the shape of the ordinary clients.
pub struct WithConsoles {
    /// The engines underneath.
    pub inner: Arc<dyn Engines>,
    /// The core, for the consoles.
    pub services: Weak<Services>,
}

impl Engines for WithConsoles {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        Box::pin(async move {
            let (Some(connection), EngineRequest::Redis(sent), Some(services)) =
                (console_owner(&request.connection), &request.request, self.services.upgrade())
            else {
                return self.inner.send(request, cancel).await;
            };
            let pending = services.consoles.live(&connection, |live| {
                let typed = live
                    .pending
                    .as_ref()
                    .is_some_and(|pending| sent.time_limit_ms.is_none() && pending.command == sent.command);
                if typed { live.pending.take() } else { None }
            });
            if let Some(pending) = pending {
                return send_typed(self.inner.as_ref(), &services, &connection, pending, request, cancel).await;
            }
            match self.inner.send(request, cancel).await? {
                EngineReply::Console(answer) => Ok(EngineReply::Redis(redis_reply_of(&answer.reply))),
                other => Ok(other),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_line_shown {
        use super::*;

        #[test]
        fn writes_each_secret_argument_masked() {
            assert_eq!(shown_line("AUTH ada s3cret"), "AUTH ada ***");
        }

        #[test]
        fn writes_the_words_of_a_line_that_cannot_be_read() {
            assert_eq!(shown_line("SET \"open value"), "SET \"\\\"open\" value");
        }

        #[test]
        fn writes_nothing_for_an_empty_line() {
            assert_eq!(shown_line("   "), "");
        }
    }
}
