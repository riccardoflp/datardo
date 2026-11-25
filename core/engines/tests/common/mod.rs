//! The servers of the integration tests (docs/testing.md): a MongoDB standalone and a single-node replica set started
//! from `MONGOMS_SYSTEM_BINARY`, and a Redis started from `DATARDO_TEST_REDIS_BINARY` or given by
//! `DATARDO_TEST_REDIS_URL`, each on a free port, with no persistence, stopped when the tests end. A test whose server
//! is not given says so and passes without running.

#![allow(dead_code, clippy::missing_panics_doc)]

use datardo_engines::{CancellationToken, ClientSettings, EngineReply, Engines};
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde_json::json;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;

/// The servers this run of the tests has.
#[derive(Clone, Debug, Default)]
pub struct Servers {
    /// A MongoDB standalone.
    pub mongo_standalone: Option<String>,
    /// A MongoDB replica set of one member.
    pub mongo_replica_set: Option<String>,
    /// A Redis server.
    pub redis: Option<String>,
}

static SERVERS: OnceCell<Servers> = OnceCell::const_new();
static NEXT_FOLDER: AtomicU32 = AtomicU32::new(0);

/// A port no one listens on now.
#[must_use]
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).map_or(0, |address| address.port())
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// A new empty folder for the data of a server.
#[must_use]
pub fn data_folder(name: &str) -> PathBuf {
    let number = NEXT_FOLDER.fetch_add(1, Ordering::SeqCst);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("datardo-engines-{}-{name}-{number}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// Starts a server that a watchdog stops when this test process ends.
fn start(binary: &str, args: &[String]) -> bool {
    let script = "\"$@\" >/dev/null 2>&1 & child=$!; \
                  while kill -0 \"$WATCHED\" 2>/dev/null && kill -0 \"$child\" 2>/dev/null; do sleep 0.5; done; \
                  kill \"$child\" 2>/dev/null; wait \"$child\"";
    Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg("watchdog")
        .arg(binary)
        .args(args)
        .env("WATCHED", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// Waits until something listens on the port.
fn listening(port: u16) -> bool {
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Starts a `mongod` on a free port; its port.
#[must_use]
pub fn start_mongod(more: &[&str]) -> Option<u16> {
    let binary = env("MONGOMS_SYSTEM_BINARY")?;
    let port = free_port();
    let folder = data_folder("mongod");
    let mut args = vec![
        "--port".to_owned(),
        port.to_string(),
        "--bind_ip".to_owned(),
        "127.0.0.1".to_owned(),
        "--dbpath".to_owned(),
        folder.display().to_string(),
        "--logpath".to_owned(),
        folder.join("mongod.log").display().to_string(),
    ];
    args.extend(more.iter().map(|each| (*each).to_owned()));
    (start(&binary, &args) && listening(port)).then_some(port)
}

async fn replica_set() -> Option<String> {
    let port = start_mongod(&["--replSet", "rs0"])?;
    let direct =
        mongodb::Client::with_uri_str(format!("mongodb://127.0.0.1:{port}/?directConnection=true")).await.ok()?;
    let admin = direct.database("admin");
    let members = bson::doc! { "_id": "rs0", "members": [{ "_id": 0, "host": format!("127.0.0.1:{port}") }] };
    admin.run_command(bson::doc! { "replSetInitiate": members }).await.ok()?;
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        let hello = admin.run_command(bson::doc! { "hello": 1 }).await.ok()?;
        if hello.get_bool("isWritablePrimary").unwrap_or(false) {
            direct.shutdown().immediate(true).await;
            return Some(format!("mongodb://127.0.0.1:{port}/?replicaSet=rs0"));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    None
}

/// A new password, never printed.
#[must_use]
pub fn new_password() -> String {
    bson::oid::ObjectId::new().to_hex()
}

/// A MongoDB standalone with access control and a user `datardo` of this password; its host and port.
pub async fn mongo_with_user(password: &str) -> Option<String> {
    let port = start_mongod(&["--auth"])?;
    let direct =
        mongodb::Client::with_uri_str(format!("mongodb://127.0.0.1:{port}/?directConnection=true")).await.ok()?;
    // The first user is created through the exception of localhost.
    let user = bson::doc! { "createUser": "datardo", "pwd": password, "roles": [{ "role": "root", "db": "admin" }] };
    direct.database("admin").run_command(user).await.ok()?;
    direct.shutdown().immediate(true).await;
    Some(format!("127.0.0.1:{port}"))
}

fn redis() -> Option<String> {
    if let Some(url) = env("DATARDO_TEST_REDIS_URL") {
        return Some(url);
    }
    let binary = env("DATARDO_TEST_REDIS_BINARY")?;
    let port = free_port();
    let folder = data_folder("redis");
    let args = [
        "--port".to_owned(),
        port.to_string(),
        "--bind".to_owned(),
        "127.0.0.1".to_owned(),
        "--save".to_owned(),
        String::new(),
        "--appendonly".to_owned(),
        "no".to_owned(),
        "--dir".to_owned(),
        folder.display().to_string(),
    ];
    (start(&binary, &args) && listening(port)).then(|| format!("redis://127.0.0.1:{port}"))
}

/// The servers of this run, started once.
pub async fn servers() -> Servers {
    SERVERS
        .get_or_init(|| async {
            Servers {
                mongo_standalone: start_mongod(&[]).map(|port| format!("mongodb://127.0.0.1:{port}")),
                mongo_replica_set: replica_set().await,
                redis: redis(),
            }
        })
        .await
        .clone()
}

/// The server a test needs, or a line that says it is skipped.
pub fn needed(server: Option<String>, what: &str) -> Option<String> {
    if server.is_none() {
        eprintln!(
            "skipped: no {what} (set MONGOMS_SYSTEM_BINARY, DATARDO_TEST_REDIS_BINARY or DATARDO_TEST_REDIS_URL)"
        );
    }
    server
}

/// `{ "$numberInt": "7" }`.
#[must_use]
pub fn int(value: i32) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// A client of the MongoDB engine on one database, as the runner sends requests.
pub struct TestClient {
    /// The engines.
    pub engines: Arc<Engines>,
    id: ConnectionId,
    database: String,
}

/// A request of a test: the method and its arguments, and the rest when it needs them.
#[derive(Default, Clone)]
pub struct Asked {
    /// Another database than the client's.
    pub database: Option<String>,
    /// The collection.
    pub collection: Option<String>,
    /// The method.
    pub method: String,
    /// The arguments.
    pub arguments: Vec<Json>,
    /// The limit.
    pub limit: Option<u64>,
    /// The time limit.
    pub time_limit_ms: Option<u64>,
    /// The session.
    pub session: Option<String>,
}

/// A request of `method` with `arguments`.
#[must_use]
pub fn asked(method: &str, arguments: Json) -> Asked {
    let arguments = match arguments {
        Json::Array(items) => items,
        other => vec![other],
    };
    Asked { method: method.to_owned(), arguments, ..Asked::default() }
}

impl Asked {
    /// On a collection.
    #[must_use]
    pub fn on(mut self, collection: &str) -> Self {
        self.collection = Some(collection.to_owned());
        self
    }

    /// On another database.
    #[must_use]
    pub fn database(mut self, database: &str) -> Self {
        self.database = Some(database.to_owned());
        self
    }

    /// With a limit.
    #[must_use]
    pub fn limit(mut self, limit: u64) -> Self {
        self.limit = Some(limit);
        self
    }

    /// With a time limit.
    #[must_use]
    pub fn time_limit(mut self, ms: u64) -> Self {
        self.time_limit_ms = Some(ms);
        self
    }

    /// In a session.
    #[must_use]
    pub fn session(mut self, session: &str) -> Self {
        self.session = Some(session.to_owned());
        self
    }
}

/// Settings of a connection.
#[must_use]
pub fn settings(engine: EngineName, uri: &str) -> ClientSettings {
    ClientSettings::new(engine, uri, 10_000)
}

/// A token that cancels after `seconds`.
#[must_use]
pub fn timeout(seconds: u64) -> CancellationToken {
    let token = CancellationToken::new();
    let cancel = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        cancel.cancel();
    });
    token
}

impl TestClient {
    /// Opens a client of the engine on `uri`, whose requests name `database` unless they say another.
    pub async fn open(uri: &str, database: &str) -> Self {
        Self::open_with(settings(EngineName::Mongodb, uri), database).await
    }

    /// Opens a client with these settings.
    pub async fn open_with(settings: ClientSettings, database: &str) -> Self {
        let engines = Engines::new();
        let id = ConnectionId::from(format!("c-{database}"));
        let connected = engines.connect(&id, &settings, &timeout(30)).await;
        assert!(connected.is_ok(), "{connected:?}");
        Self { engines, id, database: database.to_owned() }
    }

    /// Sends a request; its reply or its error.
    pub async fn result(&self, asked: Asked) -> Result<Json, datardo_engines::EngineError> {
        self.result_with(asked, &timeout(30)).await
    }

    /// Sends a request that this token cancels; its reply or its error.
    pub async fn result_with(
        &self,
        asked: Asked,
        cancel: &CancellationToken,
    ) -> Result<Json, datardo_engines::EngineError> {
        let request = MongoRequest {
            database: asked.database.unwrap_or_else(|| self.database.clone()),
            collection: asked.collection,
            method: asked.method,
            arguments: asked.arguments,
            limit: asked.limit,
            time_limit_ms: asked.time_limit_ms,
            session: asked.session,
        };
        let request = ConnectionRequest { connection: self.id.clone(), request: EngineRequest::Mongodb(request) };
        self.engines.send(&request, cancel).await.map(|reply| match reply {
            EngineReply::Mongo(json) => json,
            other => other.to_json(),
        })
    }

    /// Sends a request that must succeed; its reply.
    pub async fn send(&self, asked: Asked) -> Json {
        let method = asked.method.clone();
        let result = self.result(asked).await;
        assert!(result.is_ok(), "{method} failed: {:?}", result.as_ref().err());
        result.unwrap_or(Json::Null)
    }

    /// The error of a request that must fail, as the JSON of the TypeScript error.
    pub async fn failure(&self, asked: Asked) -> Json {
        let result = self.result(asked).await;
        assert!(result.is_err(), "it did not fail: {:?}", result.as_ref().ok());
        result.err().map_or(Json::Null, |error| error.to_json())
    }

    /// The raw driver's client of the same server, to write what the engine cannot.
    pub async fn driver(uri: &str) -> Option<mongodb::Client> {
        mongodb::Client::with_uri_str(uri).await.ok()
    }

    /// Closes the client.
    pub async fn close(&self) {
        self.engines.disconnect_all().await;
    }
}

/// A file of the test certificates (`test/fixtures/tls`).
#[must_use]
pub fn tls_fixture(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/tls").join(name).display().to_string()
}

/// A TLS server with the test certificate (`localhost`, `127.0.0.1`) that hands each connection to the plain server
/// at `target`, as long as the test runs; its port.
pub async fn tls_proxy(target: &str) -> Option<u16> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let pem = tls_fixture("server.pem");
    let certificates: Vec<CertificateDer<'static>> =
        CertificateDer::pem_file_iter(&pem).ok()?.filter_map(Result::ok).collect();
    let key = PrivateKeyDer::from_pem_file(&pem).ok()?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .ok()?
        .with_no_client_auth()
        .with_single_cert(certificates, key)
        .ok()?;
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
    let port = listener.local_addr().ok()?.port();
    let target = target.to_owned();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (acceptor, target) = (acceptor.clone(), target.clone());
            tokio::spawn(async move {
                let Ok(mut secure) = acceptor.accept(socket).await else { return };
                let Ok(mut plain) = tokio::net::TcpStream::connect(&target).await else { return };
                let _ = tokio::io::copy_bidirectional(&mut secure, &mut plain).await;
            });
        }
    });
    Some(port)
}

/// The host and port of a connection string.
#[must_use]
pub fn host_of(uri: &str) -> String {
    let rest = uri.split_once("//").map_or(uri, |(_, rest)| rest);
    let rest = rest.split_once('@').map_or(rest, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    host.split(',').next().unwrap_or_default().to_owned()
}

/// A client of the Redis engine on the connection `c-test`.
pub struct RedisClient {
    /// The engines.
    pub engines: Arc<Engines>,
    /// The connection.
    pub id: ConnectionId,
}

impl RedisClient {
    /// The connection's ordinary client.
    pub async fn open(url: &str) -> Self {
        let engines = Engines::new();
        let id = ConnectionId::from("c-test".to_owned());
        let connected = engines.connect(&id, &settings(EngineName::Redis, url), &timeout(30)).await;
        assert!(connected.is_ok(), "{connected:?}");
        Self { engines, id }
    }

    /// Sends a command; its reply or its error.
    pub async fn result(&self, request: RedisRequest) -> Result<EngineReply, datardo_engines::EngineError> {
        let request = ConnectionRequest { connection: self.id.clone(), request: EngineRequest::Redis(request) };
        self.engines.send(&request, &timeout(30)).await
    }

    /// Sends a command that must succeed; its reply.
    pub async fn send(&self, request: RedisRequest) -> Option<EngineReply> {
        let result = self.result(request).await;
        assert!(result.is_ok(), "{:?}", result.as_ref().err());
        result.ok()
    }

    /// Sends words in database 0 that must succeed; its reply.
    pub async fn say(&self, words: &[&str]) -> Option<EngineReply> {
        self.send(datardo_shared::engine_request::redis_command(0, words)).await
    }

    /// Closes the client.
    pub async fn close(&self) {
        self.engines.disconnect_all().await;
    }
}
