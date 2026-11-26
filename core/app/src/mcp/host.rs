//! The MCP server in the core (`mcp.server`, `mcp.access-token`, `mcp.change-port`, `mcp.log`): it listens on
//! `127.0.0.1` on the port it is given while `datardo.mcp.enabled` is on, says its state to the app's state (the top
//! bar's dot, `mcp.status`), tries a taken port again every 3 seconds without a second warning, and keeps the access
//! token in the secret storage. The token never goes to the state, the Log or an answer: it leaves the secret storage
//! only for the HTTP check and the copies of `mcp.setup`. Ported from `src/main/mcp/host.ts`.

use super::calls::{CallPorts, answer_message};
use super::http::{Answering, Listening, is_port_free, listen_on};
use datardo_features::mcp::access_token::{TOKEN_BYTES, token_text};
use datardo_features::mcp::change_port::{candidate_ports, moved_notice};
use datardo_features::mcp::log::{CallOutcome, LOG_SOURCE, McpLogEvent, log_line, state_line};
use datardo_features::mcp::protocol::RpcResponse;
use datardo_features::mcp::server::{RETRY_MS, listen_problem, not_started_after};
use datardo_features::mcp::setup::{claude_command, json_configuration};
use datardo_features::mcp::types::server_url;
use datardo_runner::notify::{Notice, notify};
use datardo_runner::ports::PortFuture;
use datardo_shared::feature::After;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::mcp::{McpEvent, McpServerState};
use datardo_shared::state::runner::{LogKind, NewLogLine, RunnerEvent};
use datardo_storage::Secret;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;
use tokio::task::JoinHandle;

/// The key of the access token in the secret storage (security, "Secrets").
pub const TOKEN_KEY: &str = "mcp/token";

/// Where the token is kept: the secret storage of the core.
pub trait TokenStore: Send + Sync {
    /// The secret under a key.
    fn get(&self, key: &str) -> Option<Secret>;

    /// Keeps a secret; `Ok(false)` when the secret storage may not be written (a newer file).
    ///
    /// # Errors
    /// The message of a secret that could not be encrypted.
    fn set(&self, key: &str, secret: Secret) -> Result<bool, String>;
}

/// What the server needs: the secret storage, random bytes, and what its calls need.
pub struct HostPorts {
    /// The secret storage.
    pub secrets: Arc<dyn TokenStore>,
    /// Random bytes of the system.
    pub random_bytes: Arc<dyn Fn(usize) -> io::Result<Vec<u8>> + Send + Sync>,
    /// What the calls need, the app's state and the clock among them.
    pub calls: CallPorts,
    /// How long it waits before it tries a taken port again: 3 s, shorter in a test.
    pub retry: Duration,
}

/// The two copies of `mcp.setup`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConfigurationForm {
    /// The command for Claude Code.
    Claude,
    /// The JSON configuration.
    Json,
}

#[derive(Default)]
struct Listen {
    server: Option<Listening>,
    /// The port it should listen on while it is on; `None` when off.
    wanted: Option<u16>,
    /// The port it listened on or tried last while on, to say where it moved from.
    last_port: Option<u16>,
    /// Counts the starts and stops, so that a listen that ends after a newer one is dropped.
    generation: u64,
    retry: Option<JoinHandle<()>>,
    /// The servers stopped whose port may not be free yet.
    closing: Vec<JoinHandle<()>>,
    last_state_line: Option<String>,
    free_ports: HashMap<u16, Option<u16>>,
}

/// The MCP server: off until [`McpHost::start`].
pub struct McpHost {
    ports: HostPorts,
    listen: Mutex<Listen>,
    myself: Weak<McpHost>,
}

/// The answers of the HTTP server, from the host while it exists.
struct HostAnswering(Weak<McpHost>);

impl Answering for HostAnswering {
    fn token(&self) -> Option<Secret> {
        self.0.upgrade().and_then(|host| host.token().ok())
    }

    fn answer_message(&self, message: Json) -> PortFuture<'static, Option<RpcResponse>> {
        let host = self.0.upgrade();
        Box::pin(async move {
            let host = host?;
            let log = |event: McpLogEvent| host.log(&event);
            answer_message(&host.ports.calls, &log, &message).await
        })
    }
}

impl McpHost {
    /// The server, off.
    #[must_use]
    pub fn new(ports: HostPorts) -> Arc<Self> {
        Arc::new_cyclic(|myself| Self { ports, listen: Mutex::new(Listen::default()), myself: myself.clone() })
    }

    fn lock(&self) -> MutexGuard<'_, Listen> {
        self.listen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The port it listens on now, if it does.
    #[must_use]
    pub fn listening(&self) -> Option<u16> {
        let listen = self.lock();
        listen.server.as_ref().and(listen.wanted)
    }

    /// The token, stored first when there is none.
    ///
    /// # Errors
    /// When there was none and a new one could not be stored.
    pub fn token(&self) -> Result<Secret, String> {
        match self.ports.secrets.get(TOKEN_KEY) {
            Some(token) => Ok(token),
            None => self.store_token(),
        }
    }

    /// Stores a new token of 32 random bytes; the old one gets 401 at once. Starts nothing.
    ///
    /// # Errors
    /// When it could not be stored.
    pub fn new_token(&self) -> Result<(), String> {
        self.store_token()?;
        self.log(&McpLogEvent::NewToken);
        Ok(())
    }

    fn store_token(&self) -> Result<Secret, String> {
        let bytes = (self.ports.random_bytes)(TOKEN_BYTES as usize).map_err(|error| error.to_string())?;
        let token = Secret::new(token_text(&bytes));
        match self.ports.secrets.set(TOKEN_KEY, token.clone()) {
            Ok(true) => Ok(token),
            Ok(false) => Err("The access token could not be saved: the passwords were written by a newer version of \
                              Datardo."
                .to_owned()),
            Err(error) => Err(format!("The access token could not be saved: {error}")),
        }
    }

    /// A copy of `mcp.setup`, with the token: the command for Claude Code, or the JSON configuration.
    ///
    /// # Errors
    /// When there was no token and a new one could not be stored.
    pub fn configuration(&self, form: ConfigurationForm, port: u32) -> Result<Secret, String> {
        let url = server_url(port);
        let token = self.token()?;
        Ok(Secret::new(match form {
            ConfigurationForm::Claude => claude_command(&url, token.expose()),
            ConfigurationForm::Json => json_configuration(&url, token.expose()),
        }))
    }

    /// Listens on the port, moving from the one it listened on; nothing when it already listens or tries there.
    ///
    /// # Errors
    /// When there was no token and a new one could not be stored.
    pub async fn start(&self, port: u16) -> Result<(), String> {
        self.token()?;
        let (from, generation, closing) = {
            let mut listen = self.lock();
            if listen.wanted == Some(port) {
                return Ok(());
            }
            let from = listen.last_port.filter(|last| *last != port);
            close(&mut listen);
            listen.wanted = Some(port);
            listen.last_port = Some(port);
            (from, listen.generation, std::mem::take(&mut listen.closing))
        };
        self.set_server(McpServerState::Starting { port });
        // The port of the server stopped is free once its task has ended.
        for stopped in closing {
            let _ = stopped.await;
        }
        if let Some(host) = self.myself.upgrade() {
            host.try_listen(port, from, generation).await;
        }
        Ok(())
    }

    /// Stops listening at once; the calls in progress finish. Says so when it was on.
    pub fn stop(&self) {
        let was_on = {
            let mut listen = self.lock();
            let was_on = listen.wanted.is_some();
            close(&mut listen);
            listen.wanted = None;
            listen.last_port = None;
            was_on
        };
        if was_on {
            self.set_server(McpServerState::Off);
            self.log(&McpLogEvent::Stopped);
        }
    }

    fn is_current(&self, generation: u64, port: u16) -> bool {
        let listen = self.lock();
        listen.generation == generation && listen.wanted == Some(port)
    }

    fn try_listen(self: Arc<Self>, port: u16, from: Option<u16>, generation: u64) -> PortFuture<'static, ()> {
        Box::pin(async move {
            let answering = Arc::new(HostAnswering(Arc::downgrade(&self)));
            match listen_on(answering, port).await {
                Ok(server) => {
                    {
                        let mut listen = self.lock();
                        if listen.generation != generation {
                            listen.closing.push(server.stop());
                            return;
                        }
                        listen.server = Some(server);
                    }
                    self.set_server(McpServerState::Running { port });
                    self.log(&McpLogEvent::Listening { url: server_url(u32::from(port)) });
                    if let Some(from) = from {
                        self.carry_out(vec![moved_notice(u32::from(port), u32::from(from))], "mcp.change-port");
                    }
                }
                Err(error) => {
                    if self.is_current(generation, port) {
                        self.not_started(port, &error, generation).await;
                    }
                }
            }
        })
    }

    async fn not_started(self: Arc<Self>, port: u16, error: &io::Error, generation: u64) {
        let taken = error.kind() == io::ErrorKind::AddrInUse;
        let why = listen_problem(u32::from(port), taken.then_some("EADDRINUSE"), &error.to_string());
        let free_port = if taken { self.free_port_from(port).await } else { None };
        if !self.is_current(generation, port) {
            return;
        }
        self.set_server(McpServerState::NotRunning { port, why: why.clone(), taken, free_port });
        self.log(&McpLogEvent::NotStarted { why: why.clone() });
        let state = self.ports.calls.state.get();
        let warning = not_started_after(&state, u32::from(port), &why);
        if !warning.is_empty() {
            self.ports.calls.state.dispatch(AppEvent::Mcp(McpEvent::Warned { port }));
            self.carry_out(warning, "mcp.server");
        }
        let retry = self.ports.retry;
        let again = Arc::clone(&self);
        let waiting = tokio::spawn(async move {
            tokio::time::sleep(retry).await;
            if again.is_current(generation, port) {
                Arc::clone(&again).try_listen(port, None, generation).await;
            }
        });
        let mut listen = self.lock();
        if let Some(old) = listen.retry.replace(waiting) {
            old.abort();
        }
    }

    /// The first free port from the next one, up to 50 further, found once per port.
    async fn free_port_from(&self, port: u16) -> Option<u16> {
        if let Some(found) = self.lock().free_ports.get(&port) {
            return *found;
        }
        let mut found = None;
        for candidate in candidate_ports(u32::from(port)) {
            let Ok(candidate) = u16::try_from(candidate) else { continue };
            if is_port_free(candidate).await {
                found = Some(candidate);
                break;
            }
        }
        self.lock().free_ports.insert(port, found);
        found
    }

    fn set_server(&self, server: McpServerState) {
        if self.ports.calls.state.get().mcp.server != server {
            self.ports.calls.state.dispatch(AppEvent::Mcp(McpEvent::Server { server }));
        }
    }

    fn carry_out(&self, afters: Vec<After>, feature: &str) {
        for after in afters {
            if let After::Notify { level, text, actions, .. } = after {
                let notice = Notice { actions, ..Notice::new(feature, level, text) };
                notify(self.ports.calls.state.as_ref(), self.ports.calls.clock.as_ref(), notice);
            }
        }
    }

    /// Writes a line under the source **MCP**: a state line once until it changes, every call.
    fn log(&self, event: &McpLogEvent) {
        let line = {
            let mut listen = self.lock();
            let line = match event {
                McpLogEvent::Call { .. } => Some(log_line(event)),
                _ => state_line(event, listen.last_state_line.as_deref()),
            };
            if !matches!(event, McpLogEvent::Call { .. } | McpLogEvent::NewToken) {
                listen.last_state_line = Some(log_line(event));
            }
            line
        };
        let Some(text) = line else { return };
        let failed = matches!(event, McpLogEvent::Call { outcome, .. } if *outcome != CallOutcome::Ok);
        let kind = if failed { LogKind::Error } else { LogKind::Info };
        let time = self.ports.calls.clock.now();
        let line = NewLogLine { time, source: LOG_SOURCE.to_owned(), connection: None, kind, text };
        self.ports.calls.state.dispatch(AppEvent::Runner(RunnerEvent::Logged { lines: vec![line] }));
    }
}

/// Stops what listens or waits to listen again, counting a new start or stop.
fn close(listen: &mut Listen) {
    listen.generation += 1;
    if let Some(retry) = listen.retry.take() {
        retry.abort();
    }
    if let Some(server) = listen.server.take() {
        listen.closing.push(server.stop());
    }
}

/// How long the server waits before it tries a taken port again: 3 s.
pub const DEFAULT_RETRY: Duration = Duration::from_millis(RETRY_MS);
