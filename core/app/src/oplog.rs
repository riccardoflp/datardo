//! Ported from `src/main/oplog.ts`
//!
//! The clients that send the events of redis-oplog (`oplog.publish`): one per MongoDB connection that publishes, to its
//! linked Redis connection, named `datardo` (`CLIENT SETNAME`, its refusal ignored). Each pipeline waits at most 5
//! seconds. A client that failed is closed and opened again for the next write; one whose MongoDB connection is
//! removed, unlinked or linked elsewhere is closed, and so are all of them at quit.

use crate::connections::{client_settings, find_connection, full_connection_string, thrown};
use crate::services::{Services, spawn};
use crate::stores::lock;
use datardo_engines::Client;
use datardo_features::oplog::text::{MISSING_LINK, no_answer};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, OplogClients, PortFuture, StateHolder};
use datardo_shared::engine_request::{EngineRequest, RedisRequest, redis_command};
use datardo_shared::feature::StartedBy;
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{decode_uri_component, string_to_number};
use datardo_shared::state::AppEvent;
use datardo_shared::state::connections::{ConnectionsEvent, saved_connection};
use datardo_shared::state::oplog::OplogStateEvent;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// How long a pipeline of events may take, in milliseconds (oplog.publish-error).
pub const PUBLISH_TIMEOUT_MS: u64 = 5000;

/// The default port of Redis, which the warning names when the connection names none.
const REDIS_PORT: f64 = 6379.0;

/// The client of one MongoDB connection, and the linked connection it was opened to.
struct Opened {
    linked: ConnectionId,
    client: Client,
}

/// The clients of redis-oplog, as the runner's ports give them.
pub struct OplogClientsPort {
    services: Weak<Services>,
    opened: Mutex<HashMap<ConnectionId, Opened>>,
}

/// A token cancelled after `ms` milliseconds, as `AbortSignal.timeout`; the timer stops when `done` is cancelled.
fn timeout_token(ms: u64) -> (CancellationToken, CancellationToken) {
    let cancel = CancellationToken::new();
    let done = CancellationToken::new();
    let (cancelling, stopping) = (cancel.clone(), done.clone());
    spawn(async move {
        tokio::select! {
            () = stopping.cancelled() => {}
            () = tokio::time::sleep(Duration::from_millis(ms)) => cancelling.cancel(),
        }
    });
    (cancel, done)
}

/// `host:port` of the first host the linked connection names, as the warning names it: `Number(port) || 6379`.
#[must_use]
pub fn host_and_port(hosts: &str) -> (String, f64) {
    let first = hosts.split(',').next().unwrap_or_default();
    let mut parts = first.split(':');
    let host = parts.next().unwrap_or_default().to_owned();
    let port = string_to_number(parts.next().unwrap_or("6379"));
    (host, if port.is_nan() || port == 0.0 { REDIS_PORT } else { port })
}

/// The password of a connection string as `new URL(text).password` gives it, still encoded; `None` where `new URL`
/// throws (no scheme).
fn url_password(text: &str) -> Option<&str> {
    let trimmed = text.trim_matches(|character: char| character <= ' ');
    let colon = trimmed.find(':')?;
    let scheme = trimmed.get(..colon)?;
    let mut letters = scheme.chars();
    let starts = letters.next().is_some_and(|first| first.is_ascii_alphabetic());
    if !starts || !letters.all(|each| each.is_ascii_alphanumeric() || matches!(each, '+' | '-' | '.')) {
        return None;
    }
    let Some(rest) = trimmed.get(colon + 1..).and_then(|rest| rest.strip_prefix("//")) else {
        // A URL without an authority has no password.
        return Some("");
    };
    let authority = rest.get(..rest.find(['/', '?', '#']).unwrap_or(rest.len())).unwrap_or_default();
    let Some(at) = authority.rfind('@') else { return Some("") };
    let credentials = authority.get(..at).unwrap_or_default();
    Some(credentials.find(':').and_then(|colon| credentials.get(colon + 1..)).unwrap_or_default())
}

/// The secrets of a connection string, taken out of an error before it is shown: the string, and its password.
#[must_use]
pub fn secrets_of_string(connection_string: &str) -> Vec<String> {
    match url_password(connection_string).map(decode_uri_component) {
        Some(Some(password)) if password.is_empty() => vec![connection_string.to_owned()],
        Some(Some(password)) => vec![connection_string.to_owned(), password],
        // A connection string that is no URL is still taken out whole.
        _ => vec![connection_string.to_owned()],
    }
}

impl OplogClientsPort {
    /// No client opened yet.
    #[must_use]
    pub fn new(services: Weak<Services>) -> Arc<Self> {
        Arc::new(Self { services, opened: Mutex::new(HashMap::new()) })
    }

    /// Closes the client of a MongoDB connection, when it has one.
    fn close(&self, mongo: &ConnectionId) {
        if let Some(gone) = lock(&self.opened).remove(mongo) {
            spawn(async move { gone.client.close().await });
        }
    }

    /// Closes the clients whose MongoDB connection no longer publishes to the same Redis connection.
    fn follow(&self, state: &datardo_shared::state::AppState) {
        let stale: Vec<ConnectionId> = lock(&self.opened)
            .iter()
            .filter(|(mongo, each)| {
                saved_connection(&state.connections, mongo).and_then(|view| view.saved.publishes_to.as_ref())
                    != Some(&each.linked)
            })
            .map(|(mongo, _)| mongo.clone())
            .collect();
        for mongo in stale {
            self.close(&mongo);
        }
    }

    /// Closes every client: at quit.
    fn close_all(&self) {
        let all: Vec<ConnectionId> = lock(&self.opened).keys().cloned().collect();
        for mongo in all {
            self.close(&mongo);
        }
    }

    async fn open(services: &Arc<Services>, linked: &ConnectionId) -> Result<Client, Thrown> {
        let settings = find_connection(services, linked)
            .and_then(|connection| client_settings(services, &connection, PUBLISH_TIMEOUT_MS, StartedBy::Task))
            .ok_or_else(|| Thrown::message(MISSING_LINK))?;
        let (cancel, done) = timeout_token(PUBLISH_TIMEOUT_MS);
        let opened = services.engines.open(&settings, &cancel).await;
        done.cancel();
        let client = opened.map_err(|error| thrown(&error))?;
        let (cancel, done) = timeout_token(PUBLISH_TIMEOUT_MS);
        let named = EngineRequest::Redis(redis_command(0, &["CLIENT", "SETNAME", "datardo"]));
        // A server that refuses CLIENT SETNAME still takes the events: the name only helps who reads CLIENT LIST.
        let _ = client.send(&named, &cancel).await;
        done.cancel();
        Ok(client)
    }

    async fn client_for(
        &self,
        services: &Arc<Services>,
        mongo: &ConnectionId,
        linked: &ConnectionId,
    ) -> Result<Client, Thrown> {
        let known = lock(&self.opened).get(mongo).filter(|each| &each.linked == linked).map(|each| each.client.clone());
        if let Some(client) = known {
            return Ok(client);
        }
        self.close(mongo);
        // The runner's queue sends the events of one MongoDB connection one batch at a time: no other open races this.
        let client = Self::open(services, linked).await?;
        lock(&self.opened).insert(mongo.clone(), Opened { linked: linked.clone(), client: client.clone() });
        Ok(client)
    }

    async fn send_all(
        services: &Services,
        client: &Client,
        linked: &ConnectionId,
        requests: &[RedisRequest],
    ) -> Result<(), Thrown> {
        let cancel = CancellationToken::new();
        let requests: Vec<EngineRequest> = requests.iter().cloned().map(EngineRequest::Redis).collect();
        let all = futures_util::future::try_join_all(requests.iter().map(|request| client.send(request, &cancel)));
        match tokio::time::timeout(Duration::from_millis(PUBLISH_TIMEOUT_MS), all).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(thrown(&error)),
            Err(_) => {
                cancel.cancel();
                let hosts = find_connection(services, linked).map(|connection| connection.hosts).unwrap_or_default();
                let (host, port) = host_and_port(&hosts);
                Err(Thrown::message(no_answer(&host, port)))
            }
        }
    }
}

impl OplogClients for OplogClientsPort {
    fn send<'a>(
        &'a self,
        mongo: &'a ConnectionId,
        linked: &'a ConnectionId,
        requests: &'a [RedisRequest],
    ) -> PortFuture<'a, Result<(), Thrown>> {
        Box::pin(async move {
            let services = self.services.upgrade().ok_or_else(|| Thrown::message("Datardo is quitting."))?;
            let sent = match self.client_for(&services, mongo, linked).await {
                Ok(client) => Self::send_all(&services, &client, linked, requests).await,
                Err(error) => Err(error),
            };
            if sent.is_err() {
                self.close(mongo);
            }
            sent
        })
    }

    fn secrets(&self, linked: &ConnectionId) -> Vec<String> {
        let Some(services) = self.services.upgrade() else { return Vec::new() };
        full_connection_string(&services, linked).map_or_else(Vec::new, |full| secrets_of_string(full.expose()))
    }
}

/// Closes the clients whose MongoDB connection no longer publishes to the same Redis connection, forgets the last
/// error of a connection removed, and closes all the clients at quit.
pub fn start(services: &Arc<Services>, clients: &Arc<OplogClientsPort>) {
    let (weak, following) = (Arc::downgrade(services), Arc::downgrade(clients));
    services.state.listen(Arc::new(move |event, now| {
        let AppEvent::Connections(event) = event else { return };
        if let Some(clients) = following.upgrade() {
            clients.follow(now);
        }
        if let ConnectionsEvent::Removed { connection } = event
            && now.oplog.last_errors.get(connection.as_str()).is_some()
            && let Some(services) = weak.upgrade()
        {
            services.state.dispatch(AppEvent::Oplog(OplogStateEvent::Forgotten { connection: connection.clone() }));
        }
    }));
    let quitting = Arc::downgrade(clients);
    services.on_quit(Box::new(move || {
        if let Some(clients) = quitting.upgrade() {
            clients.close_all();
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    mod oplog_publish_error {
        use super::*;

        #[test]
        fn names_the_first_host_and_its_port_or_6379() {
            assert_eq!(host_and_port("cache:6390,other:1"), ("cache".to_owned(), 6390.0));
            assert_eq!(host_and_port("cache"), ("cache".to_owned(), 6379.0));
            assert_eq!(host_and_port(""), (String::new(), 6379.0));
            assert_eq!(host_and_port("cache:port"), ("cache".to_owned(), 6379.0));
        }

        #[test]
        fn takes_out_the_connection_string_and_its_decoded_password() {
            assert_eq!(
                secrets_of_string("redis://user:p%40ss@cache:6379/0"),
                vec!["redis://user:p%40ss@cache:6379/0".to_owned(), "p@ss".to_owned()]
            );
            assert_eq!(
                secrets_of_string("redis://:s3cret@cache"),
                vec!["redis://:s3cret@cache".to_owned(), "s3cret".to_owned()]
            );
            assert_eq!(secrets_of_string("redis://cache:6379"), vec!["redis://cache:6379".to_owned()]);
            // No URL, or a password that does not decode: the string whole.
            assert_eq!(secrets_of_string("cache:6379 no url"), vec!["cache:6379 no url".to_owned()]);
            assert_eq!(secrets_of_string("1cache"), vec!["1cache".to_owned()]);
            assert_eq!(secrets_of_string("redis://:%E0@cache"), vec!["redis://:%E0@cache".to_owned()]);
        }
    }
}
