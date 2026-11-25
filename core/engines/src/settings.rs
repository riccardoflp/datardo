//! What a client is opened with, secrets included: built by the core from a saved connection and the secret storage,
//! never sent to the window. Ported from `ClientSettings` and its parts (`src/engines/engine.ts`).

use datardo_shared::connection::{SshSettings, TlsSettings};
use datardo_shared::engine_request::EngineName;
use futures_util::future::BoxFuture;
use std::fmt;
use std::sync::Arc;

/// The TLS settings with the key password: what the client is opened with.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ClientTls {
    /// The settings saved with the connection.
    pub settings: TlsSettings,
    /// The password of the client's key, from the secret storage.
    pub certificate_key_file_password: Option<String>,
}

impl fmt::Debug for ClientTls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientTls")
            .field("settings", &self.settings)
            .field("certificate_key_file_password", &self.certificate_key_file_password.as_ref().map(|_| "***"))
            .finish()
    }
}

/// The SSH tunnel with its password and passphrase: what the tunnel is opened with.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientSsh {
    /// The settings saved with the connection.
    pub settings: SshSettings,
    /// The password, for the authentication `password`.
    pub password: Option<String>,
    /// The passphrase of the private key.
    pub passphrase: Option<String>,
}

impl fmt::Debug for ClientSsh {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientSsh")
            .field("settings", &self.settings)
            .field("password", &self.password.as_ref().map(|_| "***"))
            .field("passphrase", &self.passphrase.as_ref().map(|_| "***"))
            .finish()
    }
}

/// Where an SSH tunnel leads (`connection.ssh-tunnel-target`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TunnelTarget {
    /// The host, as the SSH server reaches it.
    pub host: String,
    /// Its port.
    pub port: u16,
}

/// The connection string the client uses on the local end of a tunnel, from the local port.
pub type ThroughString = Arc<dyn Fn(u16) -> String + Send + Sync>;

/// Where the tunnel leads, and the connection string the client uses on its local end.
#[derive(Clone)]
pub struct ClientThrough {
    /// Where the tunnel leads.
    pub target: TunnelTarget,
    /// The connection string through the tunnel, with its secrets, from the local port.
    pub connection_string: ThroughString,
    /// Why the connection string cannot go through a tunnel: the tunnel is then not opened.
    pub problem: Option<String>,
}

impl fmt::Debug for ClientThrough {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientThrough").field("target", &self.target).field("problem", &self.problem).finish()
    }
}

/// Whether the host key of an SSH server is trusted (`connection.trust-host-key`): given the server and the
/// fingerprint of its key (`SHA256:…`), answers once the known hosts, or the user, have said.
pub type HostKeyCheck = Arc<dyn Fn(TunnelTarget, String) -> BoxFuture<'static, bool> + Send + Sync>;

/// Everything a client is opened with, secrets included: built in the core, never sent to the window.
#[derive(Clone)]
pub struct ClientSettings {
    /// The engine.
    pub engine: EngineName,
    /// The connection string with its secrets.
    pub connection_string: String,
    /// The TLS settings, when the connection uses TLS.
    pub tls: Option<ClientTls>,
    /// The SSH tunnel, when the connection goes through one.
    pub ssh: Option<ClientSsh>,
    /// With `ssh`: where the tunnel leads and the connection string through it.
    pub through: Option<ClientThrough>,
    /// With `ssh`: the check of the SSH server's host key; a key is refused without one.
    pub host_key: Option<HostKeyCheck>,
    /// How long to find the server, in milliseconds: 10 seconds to connect, 5 for a test of the form.
    pub connect_timeout_ms: u64,
}

impl ClientSettings {
    /// Settings with a connection string alone, and the time to find the server.
    #[must_use]
    pub fn new(engine: EngineName, connection_string: impl Into<String>, connect_timeout_ms: u64) -> Self {
        Self {
            engine,
            connection_string: connection_string.into(),
            tls: None,
            ssh: None,
            through: None,
            host_key: None,
            connect_timeout_ms,
        }
    }
}

impl fmt::Debug for ClientSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The connection string holds the password: it is never written.
        f.debug_struct("ClientSettings")
            .field("engine", &self.engine)
            .field("connection_string", &"***")
            .field("tls", &self.tls)
            .field("ssh", &self.ssh)
            .field("through", &self.through)
            .field("host_key", &self.host_key.as_ref().map(|_| "check"))
            .field("connect_timeout_ms", &self.connect_timeout_ms)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_never_write_a_secret_when_debugged() {
        let mut settings = ClientSettings::new(EngineName::Mongodb, "mongodb://ada:hidden@db1", 1000);
        settings.tls = Some(ClientTls { certificate_key_file_password: Some("keypw".into()), ..ClientTls::default() });
        let written = format!("{settings:?}");
        assert!(!written.contains("hidden"));
        assert!(!written.contains("keypw"));
    }
}
