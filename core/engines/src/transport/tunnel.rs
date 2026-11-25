//! The SSH tunnel of a connection (`connection.connect`, `connection.ssh-tunnel-target`): a local port on `127.0.0.1`
//! forwarded through an SSH server to the host of the connection. The host key of the server is given to the check the
//! core passes (`connection.trust-host-key`) before anything is sent. Ported from `src/engines/transport/tunnel.ts`.
//!
//! A MongoDB connection with TLS through a tunnel has its TLS made here, on each forwarded connection, checked against
//! the real host: the driver, which cannot be told which host to check, connects in the clear to the local port.

use crate::engine::{Client, DropListener, EngineClient, EngineReply, lock};
use crate::error::{EngineError, cancelled};
use crate::settings::{ClientSettings, ClientSsh, ClientTls, HostKeyCheck, TunnelTarget};
use crate::transport::socket::TlsSetup;
use crate::transport::tls::{server_name, tls_config};
use datardo_shared::connection::SshAuthentication;
use datardo_shared::engine_request::EngineRequest;
use futures_util::future::BoxFuture;
use russh::client::{self, AuthResult, DisconnectReason, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

/// How long the SSH server has to answer and authenticate, in milliseconds.
pub const SSH_READY_MS: u64 = 15_000;

/// How often a keepalive is sent to the SSH server, in milliseconds.
pub const SSH_KEEPALIVE_MS: u64 = 30_000;

/// The code of the refusal of a host key that is not trusted (`connection.connect`).
pub const HOST_KEY_CODE: &str = "connection.connect/host-key";

/// The address of the SSH server as the messages and the known hosts name it: `<host>:<port>`.
#[must_use]
pub fn server_label(ssh: &ClientSsh) -> String {
    format!("{}:{}", ssh.settings.host, ssh.settings.port)
}

/// What an open tunnel shares with its tasks: its last failure, and how it ends.
struct TunnelShared {
    label: String,
    last_error: Mutex<Option<String>>,
    closed: Mutex<Closing>,
    handle: Mutex<Option<Arc<Handle<HostKey>>>>,
    accepting: Mutex<Option<AbortHandle>>,
}

#[derive(Default)]
struct Closing {
    done: bool,
    listeners: Vec<DropListener>,
}

impl TunnelShared {
    fn new(label: String) -> Arc<Self> {
        Arc::new(Self {
            label,
            last_error: Mutex::new(None),
            closed: Mutex::new(Closing::default()),
            handle: Mutex::new(None),
            accepting: Mutex::new(None),
        })
    }

    fn close(&self, reason: &str) {
        let listeners = {
            let mut closed = lock(&self.closed);
            if closed.done {
                return;
            }
            closed.done = true;
            std::mem::take(&mut closed.listeners)
        };
        if let Some(accepting) = lock(&self.accepting).take() {
            accepting.abort();
        }
        if let Some(handle) = lock(&self.handle).take() {
            tokio::spawn(async move {
                // The server may be gone already: there is nothing more to say to it.
                let _ = handle.disconnect(russh::Disconnect::ByApplication, "", "en").await;
            });
        }
        for listener in listeners {
            listener(reason.to_owned());
        }
    }
}

/// Checks the host key of the SSH server, and says when the SSH connection ends.
struct HostKey {
    check: HostKeyCheck,
    server: TunnelTarget,
    refused: Arc<AtomicBool>,
    shared: Arc<TunnelShared>,
}

impl client::Handler for HostKey {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let fingerprint = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.fingerprint(HashAlg::Sha256),
            PublicKeyOrCertificate::Certificate(certificate) => certificate.public_key().fingerprint(HashAlg::Sha256),
        };
        let trusted = (self.check)(self.server.clone(), fingerprint.to_string()).await;
        self.refused.store(!trusted, Ordering::SeqCst);
        Ok(trusted)
    }

    async fn disconnected(&mut self, reason: DisconnectReason<Self::Error>) -> Result<(), Self::Error> {
        if let DisconnectReason::Error(error) = &reason {
            *lock(&self.shared.last_error) = Some(error.to_string());
        }
        self.shared.close(&format!("The SSH connection to {} was closed.", self.shared.label));
        match reason {
            DisconnectReason::ReceivedDisconnect(_) => Ok(()),
            DisconnectReason::Error(error) => Err(error),
        }
    }
}

/// How the tunnel authenticates, read before connecting: a password, a key, or the SSH agent.
enum Credentials {
    Password(String),
    Key(Box<russh::keys::PrivateKey>),
    Agent,
}

fn credentials(ssh: &ClientSsh) -> Result<Credentials, EngineError> {
    match ssh.settings.authentication {
        SshAuthentication::Password => Ok(Credentials::Password(ssh.password.clone().unwrap_or_default())),
        SshAuthentication::PrivateKey => {
            let file = ssh.settings.private_key_file.clone().unwrap_or_default();
            if file.is_empty() {
                return Err(EngineError::new("SSH: no private key file."));
            }
            let text = std::fs::read_to_string(&file)
                .map_err(|error| EngineError::new(format!("SSH: can't read the private key {file}: {error}")))?;
            let passphrase = ssh.passphrase.as_deref().filter(|passphrase| !passphrase.is_empty());
            russh::keys::decode_secret_key(&text, passphrase)
                .map(|key| Credentials::Key(Box::new(key)))
                .map_err(|error| EngineError::new(format!("SSH: cannot read the private key {file}: {error}")))
        }
        SshAuthentication::Agent => {
            if agent_path().is_none() {
                return Err(EngineError::new("SSH: no SSH agent found (SSH_AUTH_SOCK is not set)."));
            }
            Ok(Credentials::Agent)
        }
    }
}

/// Where the SSH agent listens: `SSH_AUTH_SOCK`, or OpenSSH's pipe on Windows.
fn agent_path() -> Option<String> {
    match std::env::var("SSH_AUTH_SOCK") {
        Ok(socket) if !socket.is_empty() => Some(socket),
        _ if cfg!(windows) => Some(r"\\.\pipe\openssh-ssh-agent".to_owned()),
        _ => None,
    }
}

type Agent =
    russh::keys::agent::client::AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin + 'static>>;

#[cfg(unix)]
async fn agent(path: &str) -> Result<Agent, EngineError> {
    russh::keys::agent::client::AgentClient::connect_uds(path)
        .await
        .map(russh::keys::agent::client::AgentClient::dynamic)
        .map_err(|error| EngineError::new(format!("SSH: the SSH agent cannot be reached: {error}")))
}

#[cfg(windows)]
async fn agent(path: &str) -> Result<Agent, EngineError> {
    russh::keys::agent::client::AgentClient::connect_named_pipe(path)
        .await
        .map(russh::keys::agent::client::AgentClient::dynamic)
        .map_err(|error| EngineError::new(format!("SSH: the SSH agent cannot be reached: {error}")))
}

/// Authenticates with the credentials; `false` when the server refuses them all.
async fn authenticate(
    handle: &mut Handle<HostKey>,
    username: &str,
    credentials: Credentials,
) -> Result<bool, EngineError> {
    let failed = |error: &dyn std::fmt::Display| EngineError::new(format!("SSH: {error}"));
    match credentials {
        Credentials::Password(password) => {
            let result = handle.authenticate_password(username, password).await.map_err(|error| failed(&error))?;
            Ok(matches!(result, AuthResult::Success))
        }
        Credentials::Key(key) => {
            let hash = handle.best_supported_rsa_hash().await.map_err(|error| failed(&error))?.flatten();
            let key = PrivateKeyWithHashAlg::new(Arc::new(*key), hash);
            let result = handle.authenticate_publickey(username, key).await.map_err(|error| failed(&error))?;
            Ok(matches!(result, AuthResult::Success))
        }
        Credentials::Agent => {
            let mut agent = agent(&agent_path().unwrap_or_default()).await?;
            let identities = agent.request_identities().await.map_err(|error| failed(&error))?;
            let hash = handle.best_supported_rsa_hash().await.map_err(|error| failed(&error))?.flatten();
            for identity in identities {
                let key = identity.public_key().into_owned();
                if let Ok(AuthResult::Success) =
                    handle.authenticate_publickey_with(username, key, hash, &mut agent).await
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

/// Connects to the SSH server, checking its host key, and authenticates.
async fn ssh_ready(
    ssh: &ClientSsh,
    check: HostKeyCheck,
    shared: &Arc<TunnelShared>,
) -> Result<Handle<HostKey>, EngineError> {
    let label = server_label(ssh);
    let port =
        u16::try_from(ssh.settings.port).map_err(|_| EngineError::new(format!("SSH: {label} has no such port")))?;
    let credentials = credentials(ssh)?;
    let refused = Arc::new(AtomicBool::new(false));
    let handler = HostKey {
        check,
        server: TunnelTarget { host: ssh.settings.host.clone(), port },
        refused: Arc::clone(&refused),
        shared: Arc::clone(shared),
    };
    let config = Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_millis(SSH_KEEPALIVE_MS)),
        inactivity_timeout: None,
        ..client::Config::default()
    });
    let username = ssh.settings.username.clone();
    let connecting = async {
        let connected = client::connect(config, (ssh.settings.host.as_str(), port), handler).await;
        let mut handle = connected.map_err(|error| {
            if refused.load(Ordering::SeqCst) {
                EngineError::with_code(format!("SSH: the host key of {label} was not trusted"), HOST_KEY_CODE)
            } else {
                EngineError::new(format!("SSH: {error}"))
            }
        })?;
        if !authenticate(&mut handle, &username, credentials).await? {
            return Err(EngineError::new(format!("SSH: authentication failed for {username}@{label}")));
        }
        Ok(handle)
    };
    tokio::time::timeout(Duration::from_millis(SSH_READY_MS), connecting)
        .await
        .unwrap_or_else(|_| Err(EngineError::new("SSH: Timed out while waiting for handshake")))
}

/// An open tunnel: the local port to connect to, and how it ends.
pub(crate) struct Tunnel {
    /// The local port, on `127.0.0.1`.
    pub(crate) local_port: u16,
    shared: Arc<TunnelShared>,
}

impl Tunnel {
    /// The error of a client that could not connect through the tunnel: the forward's failure when there was one.
    pub(crate) fn through_error(&self, error: EngineError) -> EngineError {
        match lock(&self.shared.last_error).clone() {
            Some(reason) => EngineError::new(format!("SSH tunnel: {reason}")),
            None => error,
        }
    }

    /// Ends the tunnel.
    pub(crate) fn close(&self) {
        self.shared.close("closed");
    }

    /// Calls `listener` once when the SSH connection ends; at once when it has ended.
    pub(crate) fn on_close(&self, listener: DropListener) {
        let mut closed = lock(&self.shared.closed);
        if closed.done {
            drop(closed);
            listener("closed".to_owned());
        } else {
            closed.listeners.push(listener);
        }
    }
}

/// Forwards each connection to the local port through the SSH server to the target, with TLS when it is given.
async fn forward(
    handle: Handle<HostKey>,
    shared: Arc<TunnelShared>,
    target: TunnelTarget,
    tls: Option<TlsSetup>,
) -> Result<Tunnel, EngineError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|error| EngineError::new(error.to_string()))?;
    let local_port = listener.local_addr().map_err(|error| EngineError::new(error.to_string()))?.port();
    let handle = Arc::new(handle);
    *lock(&shared.handle) = Some(Arc::clone(&handle));
    let accepting = {
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            while let Ok((mut socket, peer)) = listener.accept().await {
                let handle = Arc::clone(&handle);
                let shared = Arc::clone(&shared);
                let target = target.clone();
                let tls = tls.clone();
                tokio::spawn(async move {
                    let opened = handle
                        .channel_open_direct_tcpip(
                            target.host.clone(),
                            u32::from(target.port),
                            peer.ip().to_string(),
                            u32::from(peer.port()),
                        )
                        .await;
                    let channel = match opened {
                        Ok(channel) => channel,
                        Err(error) => {
                            *lock(&shared.last_error) =
                                Some(format!("{} can't reach {}:{} ({error})", shared.label, target.host, target.port));
                            return;
                        }
                    };
                    let mut stream = channel.into_stream();
                    match tls {
                        None => {
                            let _ = tokio::io::copy_bidirectional(&mut socket, &mut stream).await;
                        }
                        Some(setup) => {
                            let connector = tokio_rustls::TlsConnector::from(setup.config);
                            match connector.connect(setup.server_name, stream).await {
                                Ok(mut secured) => {
                                    let _ = tokio::io::copy_bidirectional(&mut socket, &mut secured).await;
                                }
                                Err(error) => *lock(&shared.last_error) = Some(format!("TLS: {error}")),
                            }
                        }
                    }
                });
            }
        })
    };
    *lock(&shared.accepting) = Some(accepting.abort_handle());
    Ok(Tunnel { local_port, shared })
}

/// Opens the tunnel: the SSH connection, then the local port forwarded to the target.
async fn open_tunnel(
    ssh: &ClientSsh,
    check: HostKeyCheck,
    target: TunnelTarget,
    tls: Option<TlsSetup>,
) -> Result<Tunnel, EngineError> {
    let shared = TunnelShared::new(server_label(ssh));
    let handle = ssh_ready(ssh, check, &shared).await?;
    forward(handle, shared, target, tls).await
}

/// A client opened through a tunnel: closing it closes the tunnel, and the end of the tunnel is a drop of the client.
struct Tunneled {
    client: Client,
    tunnel: Tunnel,
}

impl EngineClient for Tunneled {
    fn send<'a>(
        &'a self,
        request: &'a EngineRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<EngineReply, EngineError>> {
        self.client.send(request, cancel)
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.client.close().await;
            self.tunnel.close();
        })
    }

    fn on_drop(&self, listener: DropListener) {
        let once = Arc::new(Mutex::new(Some(listener)));
        let other = Arc::clone(&once);
        self.client.on_drop(Box::new(move |reason| {
            if let Some(listener) = lock(&once).take() {
                listener(reason);
            }
        }));
        self.tunnel.on_close(Box::new(move |reason| {
            if let Some(listener) = lock(&other).take() {
                listener(reason);
            }
        }));
    }
}

/// A check that trusts no key: a connection opened without one, as a scheduled task's.
fn trusts_none() -> HostKeyCheck {
    Arc::new(|_, _| Box::pin(async { false }))
}

/// Opens a client directly, or, with an SSH tunnel, through it: the client connects to the local end, TLS still checks
/// the real host's name, closing the client closes the tunnel, and the end of the tunnel is a drop of the client.
///
/// `open` is given the settings to connect with and, through a tunnel, the host the certificate is checked against.
/// `forward_tls`, for a client that cannot check another host than the one it connects to, has the tunnel make the
/// TLS itself.
pub(crate) async fn open_direct_or_through<F, Fut>(
    settings: &ClientSettings,
    cancel: &CancellationToken,
    forward_tls: Option<ClientTls>,
    open: F,
) -> Result<Client, EngineError>
where
    F: FnOnce(ClientSettings, Option<String>) -> Fut,
    Fut: Future<Output = Result<Client, EngineError>>,
{
    if cancel.is_cancelled() {
        return Err(cancelled());
    }
    let Some(ssh) = &settings.ssh else {
        return open(settings.clone(), None).await;
    };
    let Some(through) = &settings.through else {
        return Err(EngineError::new("The SSH tunnel has no target."));
    };
    if let Some(problem) = &through.problem {
        return Err(EngineError::new(problem.clone()));
    }
    let tls = match forward_tls {
        Some(tls) => {
            Some(TlsSetup { config: tls_config(&tls).await?, server_name: server_name(&through.target.host)? })
        }
        None => None,
    };
    let check = settings.host_key.clone().unwrap_or_else(trusts_none);
    let tunnel = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(cancelled()),
        tunnel = open_tunnel(ssh, check, through.target.clone(), tls) => tunnel?,
    };
    let mut direct = settings.clone();
    direct.connection_string = (through.connection_string)(tunnel.local_port);
    match open(direct, Some(through.target.host.clone())).await {
        Ok(client) => Ok(Arc::new(Tunneled { client, tunnel })),
        Err(error) => {
            tunnel.close();
            Err(tunnel.through_error(error))
        }
    }
}
