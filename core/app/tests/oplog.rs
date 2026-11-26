//! redis-oplog end to end in the core started without a window (`oplog.publish`): a MongoDB connection linked to a
//! Redis connection publishes its writes to that Redis, from a plan of the runner (`document.insert`) and from a
//! playground's script, against a `mongod` (`MONGOMS_SYSTEM_BINARY`) and a `redis-server`
//! (`DATARDO_TEST_REDIS_BINARY`, else from the `PATH`) of their own, on free ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo::core::{Core, Events};
use datardo::features::AppFeatures;
use datardo::real_core::{CoreOptions, RealCore};
use datardo::services::Services;
use datardo::shell::NoWindow;
use datardo_runner::ports::{AppActions, CancellationToken, StateHolder};
use datardo_shared::bridge::{DialogAnswer, Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::feature::Answers;
use datardo_shared::json::Json;
use datardo_shared::state::app::Runtime;
use datardo_shared::state::runner::OpenDialog;
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, SecretCipher};
use serde_json::json;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct FakeCipher;

impl SecretCipher for FakeCipher {
    fn is_available(&self) -> bool {
        true
    }
    fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError> {
        Ok(secret.expose().bytes().map(|byte| byte ^ 0x5a).collect())
    }
    fn decrypt(&self, bytes: &[u8]) -> Option<Secret> {
        String::from_utf8(bytes.iter().map(|byte| byte ^ 0x5a).collect()).ok().map(Secret::new)
    }
}

/// A server of its own, stopped when dropped.
struct Server {
    child: std::process::Child,
    port: u16,
    _folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn mongod() -> Option<Server> {
    let binary = std::env::var_os("MONGOMS_SYSTEM_BINARY")?;
    let port = free_port();
    let folder = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(binary)
        .args(["--dbpath", &folder.path().to_string_lossy(), "--port", &port.to_string(), "--bind_ip", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    Some(Server { child, port, _folder: folder })
}

fn redis() -> Option<Server> {
    let binary = std::env::var_os("DATARDO_TEST_REDIS_BINARY").unwrap_or_else(|| "redis-server".into());
    let port = free_port();
    let child = std::process::Command::new(binary)
        .args(["--port", &port.to_string(), "--bind", "127.0.0.1", "--save", "", "--appendonly", "no"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Some(Server { child, port, _folder: tempfile::tempdir().unwrap() });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// What a client subscribed to every channel of the Redis receives, read on a thread of its own.
struct Subscriber {
    received: Arc<Mutex<String>>,
}

impl Subscriber {
    fn on(port: u16) -> Self {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(b"*2\r\n$10\r\nPSUBSCRIBE\r\n$1\r\n*\r\n").unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let received = Arc::new(Mutex::new(String::new()));
        let kept = Arc::clone(&received);
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(60);
            let mut buffer = [0_u8; 4096];
            while Instant::now() < until {
                match stream.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(read) => kept.lock().unwrap().push_str(&String::from_utf8_lossy(&buffer[..read])),
                    Err(_) => {}
                }
            }
        });
        // The subscription is in place once its reply came.
        let subscriber = Self { received };
        assert!(subscriber.waits_for("psubscribe"), "the subscription was not confirmed");
        subscriber
    }

    /// Whether what was received holds `text`, waiting for it at most 15 seconds.
    fn waits_for(&self, text: &str) -> bool {
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            if self.received.lock().unwrap().contains(text) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    fn received(&self) -> String {
        self.received.lock().unwrap().clone()
    }
}

fn form(engine: &str, name: &str, connection_string: &str, port: u16, linked: Option<&str>) -> Json {
    json!({
        "engine": engine, "name": name, "connectionString": connection_string, "password": "",
        "redisMode": "string", "host": "127.0.0.1", "port": port.to_string(), "username": "", "database": "0", "folder": "",
        "color": "", "readOnly": false, "queriesFolder": "",
        "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                 "allowInvalidCertificates": false, "allowInvalidHostnames": false },
        "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                 "password": "", "privateKeyFile": "", "passphrase": "" },
        "oplog": { "on": linked.is_some(), "connection": linked.unwrap_or_default() }
    })
}

struct Started {
    core: Arc<RealCore>,
    mongo: String,
    _folder: tempfile::TempDir,
}

fn id_named(core: &RealCore, name: &str) -> String {
    let state = core.services().state.get();
    state.connections.saved.iter().find(|each| each.saved.name == name).unwrap().saved.id.to_string()
}

async fn save(core: &RealCore, form: Json) {
    let saved = core.start(Services::app_intent("connection.save", Some(json!({ "form": form, "connection": null }))));
    let saved = saved.await;
    assert!(matches!(saved, IntentResult::Done), "{saved:?}");
}

/// The core, with a Redis connection **Cache** and a MongoDB connection **Here** linked to it, connected.
async fn started(mongo: &Server, redis: &Server) -> Started {
    let folder = tempfile::tempdir().unwrap();
    let (events, mut received) = Events::channel();
    tokio::spawn(async move { while received.recv().await.is_some() {} });
    let core = RealCore::start(CoreOptions {
        data_folder: folder.path().to_path_buf(),
        version: "0.0.0-test".to_owned(),
        runtime: Runtime { electron: String::new(), chromium: String::new(), node: String::new() },
        shell: Arc::new(NoWindow::default()),
        cipher: Box::new(FakeCipher),
        electron: Box::new(|| ElectronScheme::Linux { password: None }),
        features: Arc::new(AppFeatures),
        playground_program: PathBuf::from(env!("CARGO_BIN_EXE_datardo")),
        events,
        zone: datardo_shared::zone::LocalZone::UTC,
    })
    .unwrap();
    save(&core, form("redis", "Cache", &format!("redis://127.0.0.1:{}", redis.port), redis.port, None)).await;
    let cache = id_named(&core, "Cache");
    let address = format!("mongodb://127.0.0.1:{}/?directConnection=true", mongo.port);
    save(&core, form("mongodb", "Here", &address, mongo.port, Some(&cache))).await;
    let mongo = id_named(&core, "Here");
    let state = core.services().state.get();
    let saved = state.connections.saved.iter().find(|each| each.saved.id == mongo.as_str()).unwrap();
    assert_eq!(saved.saved.publishes_to.as_ref().map(ToString::to_string), Some(cache.clone()));
    let linked = state.connections.saved.iter().find(|each| each.saved.id == cache.as_str()).unwrap();
    assert_eq!(linked.saved.hosts, format!("127.0.0.1:{}", redis.port));
    for _ in 0..40 {
        let intent = Intent {
            feature: "connection.connect".into(),
            target: Target::Connection { connection: mongo.as_str().into() },
            place: None,
            args: None,
        };
        let _ = core.start(intent).await;
        let state = core.services().state.get();
        if datardo_shared::state::connections::connection_state(&state.connections, &mongo.as_str().into())
            == ConnectionStateName::Connected
        {
            return Started { core, mongo, _folder: folder };
        }
        // The server may still be starting.
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("the connection did not connect");
}

fn log_text(core: &RealCore) -> String {
    let state = core.services().state.get();
    state.runner.log.iter().map(|line| line.text.clone()).collect::<Vec<_>>().join("\n")
}

/// Answers the insert dialog of `document.insert` with `documents` once it opens.
fn answering_insert(core: &Arc<RealCore>, documents: &'static str) -> tokio::task::JoinHandle<bool> {
    let core = Arc::clone(core);
    tokio::spawn(async move {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            let open = core.services().state.get().runner.dialogs.iter().find_map(|dialog| match dialog {
                OpenDialog::Question { id, feature, .. } if feature.as_str() == "document.insert" => Some(id.clone()),
                _ => None,
            });
            if let Some(id) = open {
                let mut answers = Answers::new();
                answers.insert("documents".to_owned(), json!(documents));
                core.answer(DialogAnswer { id, answers: Some(answers) }).await;
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    })
}

fn servers() -> Option<(Server, Server)> {
    let Some(mongo) = mongod() else {
        eprintln!("MONGOMS_SYSTEM_BINARY names no mongod: nothing is published.");
        return None;
    };
    let Some(redis) = redis() else {
        eprintln!("No redis-server was found: nothing is published.");
        return None;
    };
    Some((mongo, redis))
}

#[tokio::test(flavor = "multi_thread")]
async fn publishes_an_insert_on_a_mongodb_connection_linked_to_a_redis() {
    let Some((mongo, redis)) = servers() else { return };
    let started = started(&mongo, &redis).await;
    let subscriber = Subscriber::on(redis.port);
    let answered = answering_insert(&started.core, r#"{ "_id": "pen-1", "item": "pen" }"#);
    let intent = Intent {
        feature: "document.insert".into(),
        target: Target::Collection {
            connection: started.mongo.as_str().into(),
            database: "shop".into(),
            collection: "orders".into(),
        },
        place: None,
        args: Some(json!({})),
    };
    let result = started.core.start(intent).await;
    assert!(answered.await.unwrap(), "the insert dialog did not open");
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    started.core.services().runner().unwrap().publishing().idle().await;
    assert!(
        subscriber.waits_for("pen-1"),
        "nothing was published: {}\n{}\n{:?}",
        subscriber.received(),
        log_text(&started.core),
        started.core.services().state.get().oplog
    );
    assert!(subscriber.received().contains("orders"));
    let log = log_text(&started.core);
    assert!(log.contains("PUBLISH to Cache"), "{log}");
    started.core.services().engines.disconnect_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn publishes_the_writes_of_a_playground_on_a_mongodb_connection_linked_to_a_redis() {
    let Some((mongo, redis)) = servers() else { return };
    let started = started(&mongo, &redis).await;
    let subscriber = Subscriber::on(redis.port);
    let actions = datardo::actions::app_actions(started.core.services()).unwrap();
    let open = actions.get("playground.open").unwrap();
    let args = json!({
        "connection": started.mongo, "database": "shop", "title": "Playground 1", "text": "", "caret": "end"
    });
    open(args, CancellationToken::new(), None).await.unwrap();
    let tab = started.core.services().state.get().playgrounds.keys().next().unwrap().to_owned();
    let text = r#"db.orders.insertOne({ _id: "cup-1", item: "cup" }); db.orders.updateOne({ _id: "cup-1" }, { $set: { item: "mug" } });"#;
    let intent = Intent {
        feature: "playground.run".into(),
        target: Target::App,
        place: None,
        args: Some(json!({ "tab": tab, "text": text })),
    };
    let result = started.core.start(intent).await;
    assert!(matches!(result, IntentResult::Done), "{result:?}");
    tokio::time::timeout(Duration::from_secs(60), started.core.services().playgrounds.wait()).await.unwrap();
    assert!(
        subscriber.waits_for(r#"{"e":"u","d":{"_id":"cup-1"},"f":["item"]}"#),
        "the update was not published: {}",
        subscriber.received()
    );
    let received = subscriber.received();
    // In the order of the writes: the insert, then the update.
    assert!(received.find(r#"{"e":"i","d":{"_id":"cup-1"}}"#).unwrap() < received.find(r#"{"e":"u""#).unwrap());
    started.core.services().engines.disconnect_all().await;
}
