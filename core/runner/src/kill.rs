//! Ported from Mongoster 0.11.0's `src/queryRunner.ts › QueryRun.cancel`, `killOperations`
//! Feature: runner.cancel, on the server
//!
//! The engines as the runner uses them: a request that carries the mark of the comment of its run
//! (`datardo_features::runner::kill`) is sent with a comment of its own, `datardo:<uuid>`, and while it runs a watcher
//! waits on its cancel. When the cancel comes first, the watcher lists the user's own operations with that comment
//! (`$currentOp`) and sends `killOp` for each, with a cancel of its own, so that the server stops them even though
//! the wait for the request has already stopped. A request that ended kills nothing; what the server answers to
//! `$currentOp` and `killOp`, an error too, changes nothing of the cancel.

use crate::ports::{CancellationToken, EngineReply, Engines, PortFuture};
use crate::thrown::Thrown;
use datardo_features::runner::kill::{commented, current_operations_request, kill_request, operations_of, run_comment};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use std::fmt::Write as _;
use std::sync::Arc;

/// The engines underneath, with the operations of a cancelled run killed on the server.
pub struct KillOnCancel {
    /// The engines underneath.
    pub inner: Arc<dyn Engines>,
}

impl Engines for KillOnCancel {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        Box::pin(send_killing(&self.inner, request, cancel))
    }
}

/// A new id for a run: a random UUID, `3f2c5b1e-…`; a fixed one when the system gives no random bytes, which still
/// tells Datardo's operations apart from others.
#[must_use]
pub fn new_run_id() -> String {
    let mut bytes = [0_u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return "00000000-0000-4000-8000-000000000000".to_owned();
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut id = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        let _ = write!(id, "{byte:02x}");
    }
    id
}

/// Sends a request on `engines`; one that carries the mark goes with the comment of a new run, and its operations
/// are killed on the server when `cancel` comes before its reply.
///
/// # Errors
/// What the engines fail with.
pub async fn send_killing(
    engines: &Arc<dyn Engines>,
    request: &ConnectionRequest,
    cancel: &CancellationToken,
) -> Result<EngineReply, Thrown> {
    let comment = run_comment(&new_run_id());
    let stamped = match &request.request {
        EngineRequest::Mongodb(sent) => commented(sent, &comment),
        EngineRequest::Redis(_) => None,
    };
    let Some(stamped) = stamped else {
        return engines.send(request, cancel).await;
    };
    let sent = ConnectionRequest { connection: request.connection.clone(), request: EngineRequest::Mongodb(stamped) };
    let ended = CancellationToken::new();
    // Ends the watcher once the request has its reply, or its wait is given up.
    let _ended_on_drop = ended.clone().drop_guard();
    let watcher = (Arc::clone(engines), request.connection.clone(), cancel.clone());
    tokio::spawn(async move {
        let (engines, connection, cancel) = watcher;
        tokio::select! {
            biased;
            () = cancel.cancelled() => kill_operations(engines.as_ref(), &connection, &comment).await,
            () = ended.cancelled() => {}
        }
    });
    engines.send(&sent, cancel).await
}

fn on(connection: &ConnectionId, request: MongoRequest) -> ConnectionRequest {
    ConnectionRequest { connection: connection.clone(), request: EngineRequest::Mongodb(request) }
}

/// Kills the user's own operations that carry `comment`; what the server says of it is passed over.
async fn kill_operations(engines: &dyn Engines, connection: &ConnectionId, comment: &str) {
    let own = CancellationToken::new();
    let Ok(EngineReply::Mongo(listed)) = engines.send(&on(connection, current_operations_request(comment)), &own).await
    else {
        return;
    };
    for opid in operations_of(&listed) {
        let _ = engines.send(&on(connection, kill_request(&opid)), &own).await;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use datardo_features::runner::kill::RUN_COMMENT;
    use datardo_shared::json::Json;
    use serde_json::json;
    use std::sync::Mutex;
    use std::time::Duration;

    /// A server whose find runs until it is cancelled or for `find_ms`, and that lists one operation for the comment.
    struct Server {
        sent: Mutex<Vec<MongoRequest>>,
        find_ms: u64,
        /// Whether `$currentOp` is refused, as by a server that does not allow it.
        refuses: bool,
    }

    impl Engines for Server {
        fn send<'a>(
            &'a self,
            request: &'a ConnectionRequest,
            cancel: &'a CancellationToken,
        ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
            let EngineRequest::Mongodb(sent) = &request.request else { panic!("a MongoDB request") };
            self.sent.lock().unwrap().push(sent.clone());
            let method = sent.method.clone();
            let (find_ms, refuses) = (self.find_ms, self.refuses);
            Box::pin(async move {
                if method == "find" {
                    tokio::select! {
                        () = cancel.cancelled() => return Err(Thrown::cancelled()),
                        () = tokio::time::sleep(Duration::from_millis(find_ms)) => {}
                    }
                    return Ok(EngineReply::Mongo(json!([])));
                }
                if refuses {
                    return Err(Thrown::Error(json!({ "code": 13, "message": "not authorized on admin" })));
                }
                Ok(EngineReply::Mongo(json!({ "cursor": { "firstBatch": [{ "opid": 4721 }] }, "ok": 1 })))
            })
        }
    }

    fn find(comment: Option<&str>) -> ConnectionRequest {
        let mut options = json!({ "limit": 50 });
        if let Some(comment) = comment {
            options["comment"] = Json::from(comment);
        }
        on(
            &ConnectionId::from("c-local"),
            MongoRequest {
                database: "shop".to_owned(),
                collection: Some("orders".to_owned()),
                method: "find".to_owned(),
                arguments: vec![json!({}), options],
                limit: Some(50),
                time_limit_ms: None,
                session: None,
            },
        )
    }

    fn server(find_ms: u64) -> (Arc<Server>, Arc<dyn Engines>) {
        on_server(Server { sent: Mutex::new(Vec::new()), find_ms, refuses: false })
    }

    fn on_server(server: Server) -> (Arc<Server>, Arc<dyn Engines>) {
        let server = Arc::new(server);
        let engines: Arc<dyn Engines> = Arc::new(KillOnCancel { inner: Arc::clone(&server) as Arc<dyn Engines> });
        (server, engines)
    }

    fn methods(server: &Server) -> Vec<String> {
        server
            .sent
            .lock()
            .unwrap()
            .iter()
            .map(|sent| sent.arguments[0].get("killOp").map_or_else(|| sent.method.clone(), |_| "killOp".to_owned()))
            .collect()
    }

    mod runner_cancel {
        use super::*;

        #[tokio::test]
        async fn sends_a_find_with_a_comment_of_its_own_and_kills_its_operations_when_it_is_cancelled() {
            let (server, engines) = server(30_000);
            let cancel = CancellationToken::new();
            let stopping = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                stopping.cancel();
            });
            let request = find(Some(RUN_COMMENT));
            let reply = engines.send(&request, &cancel).await;
            assert!(matches!(reply, Err(Thrown::Cancelled { .. })));
            for _ in 0..100 {
                if methods(&server).len() == 3 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(methods(&server), vec!["find", "runCommand", "killOp"]);
            let sent = server.sent.lock().unwrap().clone();
            let comment = sent[0].arguments[1]["comment"].as_str().unwrap().to_owned();
            assert!(comment.starts_with("datardo:") && comment != RUN_COMMENT && comment.len() == 44);
            assert_eq!(sent[1].arguments[0]["pipeline"][1]["$match"]["$or"][0], json!({ "command.comment": comment }));
            assert_eq!(sent[2].arguments[0], json!({ "killOp": { "$numberInt": "1" }, "op": 4721 }));
        }

        #[tokio::test]
        async fn stops_the_wait_at_once_on_a_server_that_refuses_current_op() {
            let (server, engines) = on_server(Server { sent: Mutex::new(Vec::new()), find_ms: 30_000, refuses: true });
            let cancel = CancellationToken::new();
            let stopping = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                stopping.cancel();
            });
            let reply = engines.send(&find(Some(RUN_COMMENT)), &cancel).await;
            assert!(matches!(reply, Err(Thrown::Cancelled { .. })));
            tokio::time::sleep(Duration::from_millis(30)).await;
            assert_eq!(methods(&server), vec!["find", "runCommand"]);
        }

        #[tokio::test]
        async fn kills_nothing_for_a_run_that_already_ended() {
            let (server, engines) = server(1);
            let cancel = CancellationToken::new();
            assert!(engines.send(&find(Some(RUN_COMMENT)), &cancel).await.is_ok());
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancel.cancel();
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(methods(&server), vec!["find"]);
        }

        #[tokio::test]
        async fn sends_a_request_without_the_mark_as_it_is_and_kills_nothing() {
            let (server, engines) = server(30_000);
            let cancel = CancellationToken::new();
            cancel.cancel();
            let request = find(None);
            assert!(engines.send(&request, &cancel).await.is_err());
            tokio::time::sleep(Duration::from_millis(20)).await;
            let sent = server.sent.lock().unwrap().clone();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].arguments[1], json!({ "limit": 50 }));
        }

        #[test]
        fn makes_a_new_random_uuid_for_each_run() {
            let (one, two) = (new_run_id(), new_run_id());
            assert_ne!(one, two);
            assert_eq!(one.len(), 36);
            assert_eq!(one.chars().nth(14), Some('4'));
        }
    }
}
