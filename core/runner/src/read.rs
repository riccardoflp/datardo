//! Sends what a Read asks for (`runner.run`, "read"): to Datardo's own data through an app action, or to the engines,
//! one request after the other, each failure ending the read or given to `parse` as a reply when the Read asks so.
//! Ported from `src/runner/read.ts`.

use crate::ports::{CancellationToken, Progress};
use crate::runtime::Runner;
use crate::thrown::Thrown;
use datardo_features::runner::error::without_secrets;
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{FailedRequests, ReadRequest, Reply};

impl Runner {
    /// The replies of a read's requests, in order. An app read that takes long says how far it is through
    /// `progress`, in its item of work in progress (`runner.progress`): a comparison, the structure of a database.
    ///
    /// # Errors
    /// The first request that failed, when the Read does not take failures as replies; an app read that failed; an
    /// action the app does not have; [`Thrown::Cancelled`].
    pub async fn send_read(
        &self,
        request: &ReadRequest,
        cancel: &CancellationToken,
        progress: Option<Progress>,
    ) -> Result<Vec<Reply>, Thrown> {
        match request {
            ReadRequest::App { action, args } => {
                let Some(run) = self.ports().app_actions.get(action) else {
                    return Err(Thrown::message(format!("Datardo has no action named {action}.")));
                };
                Ok(vec![Reply::App(run(args.clone(), cancel.clone(), progress).await?)])
            }
            ReadRequest::Engine { requests, failed_requests } => {
                let mut replies = Vec::with_capacity(requests.len());
                for each in requests {
                    let reply = if *failed_requests == Some(FailedRequests::AreReplies) {
                        self.reply_or_failure(each, cancel).await?
                    } else {
                        self.ports().engines.send(each, cancel).await?.into_reply()
                    };
                    replies.push(reply);
                }
                Ok(replies)
            }
        }
    }

    /// The reply of one request, or its failure as [`Reply::Failed`] for a Read that takes failures as replies
    /// (`failedRequests: 'are-replies'`): the server's message, without secrets, and its code when it is a number or
    /// a text. A cancelled read still ends.
    async fn reply_or_failure(&self, request: &ConnectionRequest, cancel: &CancellationToken) -> Result<Reply, Thrown> {
        match self.ports().engines.send(request, cancel).await {
            Ok(reply) => Ok(reply.into_reply()),
            Err(_) if cancel.is_cancelled() => Err(Thrown::cancelled()),
            // The read asked for its failures: its `parse` says what each one means, and the next request goes on.
            // The server's code goes with the message, so that `parse` can tell a missing role (13) from a command
            // the server does not allow (8000, 115, 59).
            Err(error) => {
                let code = error.code().filter(|code| code.is_number() || code.is_string()).cloned();
                Ok(Reply::Failed { message: without_secrets(&error.text()), code })
            }
        }
    }
}

/// A Read whose requests may fail one by one: with `failedRequests: 'are-replies'`, a request that fails is given to
/// `parse` as `{ kind: 'error', message, code? }` and the next requests go on; without it, the first failure ends the read
/// as before. Ported from `test/unit/runner/failed-requests.test.ts`.
#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::EngineReply;
    use crate::start::StartOptions;
    use crate::testing::{Options, Server, harness, intent, key_of};
    use datardo_shared::bridge::IntentResult;
    use datardo_shared::engine_request::{EngineRequest, redis_command};
    use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, RunnableFeature};
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::json::Json;
    use serde_json::json;
    use std::sync::Arc;

    fn three(failed_requests: Option<FailedRequests>) -> ReadStart {
        let requests = ["one", "two", "three"]
            .iter()
            .map(|key| ConnectionRequest {
                connection: ConnectionId::from("local"),
                request: EngineRequest::Redis(redis_command(0, &["GET", key])),
            })
            .collect();
        ReadStart::Request(ReadRequest::Engine { requests, failed_requests })
    }

    fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
        Ok(Json::Array(replies.iter().map(Reply::to_json).collect()))
    }

    fn feature(request: fn(&Context, &Json) -> Decided<ReadStart>) -> RunnableFeature {
        RunnableFeature::Read(ReadFeature { id: "test.three", request, parse, after: None })
    }

    fn are_replies() -> RunnableFeature {
        feature(|_context, _args| Ok(three(Some(FailedRequests::AreReplies))))
    }

    /// A server whose second request fails with a message that holds a password.
    fn failing_second() -> Server {
        Arc::new(|request, _cancel| {
            let key = key_of(&request);
            Box::pin(async move {
                if key == "two" {
                    Err(Thrown::message("NOPERM cannot reach redis://app:s3cret@cache:6379"))
                } else {
                    Ok(EngineReply::Mongo(json!(key)))
                }
            })
        })
    }

    mod the_runner_gives_a_failed_request_to_parse_when_the_read_asks_for_it {
        use super::*;

        #[tokio::test]
        async fn gives_the_failure_in_place_of_its_reply_and_sends_the_requests_after_it() {
            let test = harness(Options {
                features: vec![are_replies()],
                server: Some(failing_second()),
                ..Options::default()
            });
            let result = test.runner.start(intent("test.three"), StartOptions::default()).await;
            assert_eq!(test.sent_count(), 3);
            assert_eq!(
                result,
                IntentResult::Read {
                    result: json!(["one", { "kind": "error", "message": "NOPERM cannot reach redis://app:***@cache:6379" }, "three"])
                }
            );
            assert!(test.state().runner.notifications.is_empty());
        }

        #[tokio::test]
        async fn gives_the_servers_code_with_the_failure_when_it_is_a_number_or_a_text() {
            let server: Server = Arc::new(|request, _cancel| {
                let key = key_of(&request);
                Box::pin(async move {
                    match key.as_str() {
                        "one" => Err(Thrown::with_code("not authorized", 13)),
                        "two" => Err(Thrown::with_code("NOPERM", "NOPERM")),
                        _ => Err(Thrown::with_code("odd", json!({ "a": 1 }))),
                    }
                })
            });
            let test = harness(Options { features: vec![are_replies()], server: Some(server), ..Options::default() });
            let result = test.runner.start(intent("test.three"), StartOptions::default()).await;
            assert_eq!(
                result,
                IntentResult::Read {
                    result: json!([
                        { "kind": "error", "message": "not authorized", "code": 13 },
                        { "kind": "error", "message": "NOPERM", "code": "NOPERM" },
                        { "kind": "error", "message": "odd" },
                    ])
                }
            );
        }

        #[tokio::test]
        async fn ends_the_read_at_the_first_failure_when_the_read_does_not_ask_for_its_failures() {
            let without = feature(|_context, _args| Ok(three(None)));
            let ending = feature(|_context, _args| Ok(three(Some(FailedRequests::EndTheRead))));
            for read in [without, ending] {
                let test =
                    harness(Options { features: vec![read], server: Some(failing_second()), ..Options::default() });
                let result = test.runner.start(intent("test.three"), StartOptions::default()).await;
                assert_eq!(test.sent_count(), 2);
                assert!(matches!(result, IntentResult::Failed { .. }));
            }
        }

        #[tokio::test]
        async fn still_ends_a_read_that_is_cancelled() {
            let controller = CancellationToken::new();
            let stop = controller.clone();
            let server: Server = Arc::new(move |_request, cancel| {
                let stop = stop.clone();
                Box::pin(async move {
                    tokio::spawn(async move { stop.cancel() });
                    cancel.cancelled().await;
                    Err(Thrown::message("The operation was aborted."))
                })
            });
            let test = harness(Options { features: vec![are_replies()], server: Some(server), ..Options::default() });
            let options = StartOptions { cancel: Some(controller), ..StartOptions::default() };
            let result = test.runner.start(intent("test.three"), options).await;
            assert_eq!(result, IntentResult::Cancelled);
            assert_eq!(test.sent_count(), 1);
        }
    }
}
