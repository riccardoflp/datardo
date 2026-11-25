//! The SSH tunnel against an SSH server of russh in this process (docs/testing.md), ported from
//! `test/integration/connection/tunnel.test.ts`: a MongoDB and a Redis server reached through it, the host key asked
//! the first time, connecting without asking after, a changed key refused, and a wrong password. The password of the
//! tunnel is made here and never printed.

mod common;

use common::{TestClient, asked, host_of, needed, new_password, servers, timeout};
use datardo_engines::{ClientSettings, ClientSsh, ClientThrough, EngineReply, Engines, HostKeyCheck, TunnelTarget};
use datardo_shared::connection::{SshAuthentication, SshSettings};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, RedisReply, redis_command};
use datardo_shared::ids::ConnectionId;
use russh::keys::{HashAlg, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Session};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// What the SSH server forwarded, as `<host>:<port>`.
type Forwards = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Forwarder {
    password: String,
    forwards: Forwards,
}

impl russh::server::Handler for Forwarder {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "ada" && password == self.password { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: russh::Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let target = format!("{host_to_connect}:{port_to_connect}");
        if let Ok(mut forwards) = self.forwards.lock() {
            forwards.push(target.clone());
        }
        reply.accept().await;
        tokio::spawn(async move {
            let Ok(mut socket) = tokio::net::TcpStream::connect(target).await else { return };
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut socket).await;
        });
        Ok(())
    }
}

/// An SSH server with a host key of this seed, which forwards what it is asked to, as long as the test runs.
struct SshServer {
    port: u16,
    fingerprint: String,
    forwards: Forwards,
}

async fn ssh_server(password: &str, seed: u8) -> Option<SshServer> {
    let key = PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]));
    let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let config = Arc::new(russh::server::Config { keys: vec![key], ..russh::server::Config::default() });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
    let port = listener.local_addr().ok()?.port();
    let forwards = Forwards::default();
    let handler = Forwarder { password: password.to_owned(), forwards: Arc::clone(&forwards) };
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (config, handler) = (Arc::clone(&config), handler.clone());
            tokio::spawn(async move {
                if let Ok(session) = russh::server::run_stream(config, socket, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    Some(SshServer { port, fingerprint, forwards })
}

/// The known hosts and the questions asked: a person trusts a key it is asked about, a task is never asked, and a
/// key that changed is refused.
#[derive(Clone, Default)]
struct KnownHosts {
    hosts: Arc<Mutex<HashMap<String, String>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl KnownHosts {
    fn check(&self, by_a_person: bool) -> HostKeyCheck {
        let known = self.clone();
        Arc::new(move |server: TunnelTarget, fingerprint: String| {
            let label = format!("{}:{}", server.host, server.port);
            let remembered = known.hosts.lock().ok().and_then(|hosts| hosts.get(&label).cloned());
            let trusted = match remembered {
                Some(remembered) => remembered == fingerprint,
                None if by_a_person => {
                    if let Ok(mut asked) = known.asked.lock() {
                        asked.push(format!("Trust the SSH server {label}?"));
                    }
                    if let Ok(mut hosts) = known.hosts.lock() {
                        hosts.insert(label, fingerprint);
                    }
                    true
                }
                None => false,
            };
            Box::pin(async move { trusted })
        })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().map(|asked| asked.clone()).unwrap_or_default()
    }

    fn host(&self, label: &str) -> Option<String> {
        self.hosts.lock().ok().and_then(|hosts| hosts.get(label).cloned())
    }
}

fn through_ssh(
    engine: EngineName,
    connection_string: &str,
    ssh: &SshServer,
    password: &str,
    check: HostKeyCheck,
) -> ClientSettings {
    let mut settings = ClientSettings::new(engine, connection_string, 5000);
    let ssh_settings = SshSettings {
        host: "127.0.0.1".to_owned(),
        port: u32::from(ssh.port),
        username: "ada".to_owned(),
        authentication: SshAuthentication::Password,
        private_key_file: None,
    };
    settings.ssh = Some(ClientSsh { settings: ssh_settings, password: Some(password.to_owned()), passphrase: None });
    let host = host_of(connection_string);
    let (target_host, target_port) = host.split_once(':').unwrap_or((&host, "0"));
    let target = TunnelTarget { host: target_host.to_owned(), port: target_port.parse().unwrap_or(0) };
    let connection_string: datardo_engines::ThroughString = match engine {
        EngineName::Mongodb => Arc::new(|local| format!("mongodb://127.0.0.1:{local}/?directConnection=true")),
        EngineName::Redis => Arc::new(|local| format!("redis://127.0.0.1:{local}")),
    };
    settings.through = Some(ClientThrough { target, connection_string, problem: None });
    settings.host_key = Some(check);
    settings
}

async fn standalone() -> Option<String> {
    needed(servers().await.mongo_standalone, "MongoDB standalone")
}

async fn pinged(settings: ClientSettings) {
    let client = TestClient::open_with(settings, "admin").await;
    assert_eq!(client.send(asked("runCommand", json!([{ "ping": 1 }]))).await["ok"], json!({ "$numberInt": "1" }));
    client.close().await;
}

fn forwarded(ssh: &SshServer) -> Vec<String> {
    ssh.forwards.lock().map(|forwards| forwards.clone()).unwrap_or_default()
}

mod connection_trust_host_key {
    use super::*;

    #[tokio::test]
    async fn asks_the_first_time_connects_without_asking_after_and_refuses_a_changed_key() {
        let Some(uri) = standalone().await else { return };
        let password = new_password();
        let Some(first) = ssh_server(&password, 1).await else { return };
        let known = KnownHosts::default();
        let settings = through_ssh(EngineName::Mongodb, &uri, &first, &password, known.check(true));
        pinged(settings.clone()).await;
        let label = format!("127.0.0.1:{}", first.port);
        assert_eq!(known.asked(), vec![format!("Trust the SSH server {label}?")]);
        assert_eq!(known.host(&label), Some(first.fingerprint.clone()));
        pinged(settings).await;
        assert_eq!(known.asked().len(), 1);
        // Another address with the key of the first remembered: the server was reinstalled, or someone is in the
        // middle.
        let Some(second) = ssh_server(&password, 2).await else { return };
        let second_label = format!("127.0.0.1:{}", second.port);
        if let Ok(mut hosts) = known.hosts.lock() {
            hosts.insert(second_label.clone(), first.fingerprint.clone());
        }
        let changed = through_ssh(EngineName::Mongodb, &uri, &second, &password, known.check(true));
        let error = Engines::new().open(&changed, &timeout(20)).await.err().map(|error| error.to_json());
        assert_eq!(
            error,
            Some(json!({
                "name": "EngineError",
                "message": format!("SSH: the host key of {second_label} was not trusted"),
                "code": "connection.connect/host-key",
            }))
        );
        assert_eq!(forwarded(&second), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_scheduled_task_does_not_ask_an_unknown_key_is_not_trusted() {
        let Some(uri) = standalone().await else { return };
        let password = new_password();
        let Some(ssh) = ssh_server(&password, 3).await else { return };
        let known = KnownHosts::default();
        let settings = through_ssh(EngineName::Mongodb, &uri, &ssh, &password, known.check(false));
        let error = Engines::new().open(&settings, &timeout(20)).await.err().map(|error| error.to_json());
        assert_eq!(error.map(|error| error["code"].clone()), Some(json!("connection.connect/host-key")));
        assert!(known.asked().is_empty());
        assert_eq!(known.host(&format!("127.0.0.1:{}", ssh.port)), None);
    }
}

mod connection_ssh_tunnel_target {
    use super::*;

    #[tokio::test]
    async fn reaches_mongodb_through_the_tunnel_at_the_host_of_the_connection_string() {
        let Some(uri) = standalone().await else { return };
        let password = new_password();
        let Some(ssh) = ssh_server(&password, 4).await else { return };
        pinged(through_ssh(EngineName::Mongodb, &uri, &ssh, &password, KnownHosts::default().check(true))).await;
        assert_eq!(forwarded(&ssh).first(), Some(&host_of(&uri)));
    }

    #[tokio::test]
    async fn reaches_redis_through_the_tunnel() {
        let Some(url) = needed(servers().await.redis, "Redis") else { return };
        let password = new_password();
        let Some(ssh) = ssh_server(&password, 5).await else { return };
        let settings = through_ssh(EngineName::Redis, &url, &ssh, &password, KnownHosts::default().check(true));
        let engines = Engines::new();
        let id = ConnectionId::from("c-tunnel".to_owned());
        let connected = engines.connect(&id, &settings, &timeout(20)).await;
        assert!(connected.is_ok(), "{connected:?}");
        let request = ConnectionRequest { connection: id, request: EngineRequest::Redis(redis_command(0, &["PING"])) };
        let pong = engines.send(&request, &timeout(20)).await;
        assert!(matches!(pong, Ok(EngineReply::Redis(RedisReply::Bytes(bytes))) if bytes.as_text() == Some("PONG")));
        engines.disconnect_all().await;
        assert!(!forwarded(&ssh).is_empty());
    }

    #[tokio::test]
    async fn fails_with_the_reason_when_the_ssh_password_is_wrong() {
        let Some(uri) = standalone().await else { return };
        let password = new_password();
        let Some(ssh) = ssh_server(&password, 6).await else { return };
        let settings = through_ssh(EngineName::Mongodb, &uri, &ssh, "not it", KnownHosts::default().check(true));
        let error =
            Engines::new().open(&settings, &timeout(20)).await.err().map(|error| error.message).unwrap_or_default();
        assert!(error.contains("SSH: authentication failed for ada@127.0.0.1"), "{error}");
        assert!(!error.contains(&password) && !error.contains("not it"));
    }
}
