//! Ported from `src/main/pubsub-commands.ts`
//!
//! What the Pub/Sub pages add around the runner, in the core: the `SUBSCRIBE` and `PSUBSCRIBE` sent to a page's client
//! are watched, so that a subscription is shown answered once the server confirms it, or leaves the list with the
//! server's error under the field (`pubsub.subscribe`); the reply of `PUBLISH` says how many clients received the
//! message (`pubsub.publish`); **Reconnect now** tries at once (`pubsub.reconnect`); and the file of an export is
//! written from the rows its plan names (`pubsub.export`).

use crate::console_commands::start_with_consoles;
use crate::pubsub::{change_page, page_now, subscribe_again};
use crate::services::Services;
use crate::stores::lock;
use datardo_features::pubsub::export::{ExportFormat, exported_text};
use datardo_features::pubsub::publish::{LAST_CHANNEL_KEY, published_text};
use datardo_features::pubsub::subscribe::{page_with_answered, page_with_refused, subscribe_error};
use datardo_features::pubsub::text;
use datardo_features::pubsub::types::{NamedSubscription, kept_rows, pubsub_owner, rows_numbered};
use datardo_runner::notify::Notice;
use datardo_runner::ports::{CancellationToken, EngineReply, Engines, PortFuture, StateHolder};
use datardo_runner::{Runner, Thrown};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisReply};
use datardo_shared::feature::Level;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::pubsub::{PageConnection, SubscriptionKind};
use std::sync::{Arc, Weak};

fn command_name(command: &[Bytes]) -> String {
    command.first().map(|name| String::from_utf8_lossy(&name.0).to_uppercase()).unwrap_or_default()
}

/// The names of a `SUBSCRIBE` or a `PSUBSCRIBE`, with their kind; none for another command.
#[must_use]
pub fn subscribed_names(command: &[Bytes]) -> Option<Vec<NamedSubscription>> {
    let kind = match command_name(command).as_str() {
        "SUBSCRIBE" => SubscriptionKind::Channel,
        "PSUBSCRIBE" => SubscriptionKind::Pattern,
        _ => return None,
    };
    Some(command.iter().skip(1).map(|name| NamedSubscription { kind, name: name.clone() }).collect())
}

fn is_publish(command: &[Bytes]) -> bool {
    command_name(command) == "PUBLISH"
}

/// Sends a `SUBSCRIBE` or a `PSUBSCRIBE` of a page, and shows its names answered, or refused with the error.
async fn watched_subscribe(
    inner: &dyn Engines,
    services: &Services,
    connection: &ConnectionId,
    names: &[NamedSubscription],
    request: &ConnectionRequest,
    cancel: &CancellationToken,
) -> Result<EngineReply, Thrown> {
    match inner.send(request, cancel).await {
        Ok(reply) => {
            change_page(services, connection, |page| {
                let mut answered = page_with_answered(&page, names);
                // A page coming back after its connection closed opens with the row of the gap (`pubsub.reconnect`).
                if page.fields.page_connection == PageConnection::Connecting && page.fields.disconnected_at.is_none() {
                    answered.fields.page_connection = PageConnection::Open;
                }
                answered
            });
            Ok(reply)
        }
        Err(error) => {
            let message = error.text();
            change_page(services, connection, |page| {
                let mut refused = page_with_refused(&page, names);
                refused.fields.field_error = Some(subscribe_error(names, &message));
                refused
            });
            Err(error)
        }
    }
}

/// The engines as the runner uses them, with the commands of the Pub/Sub pages watched.
pub struct WithPubSub {
    /// The engines underneath.
    pub inner: Arc<dyn Engines>,
    /// The core, for the pages.
    pub services: Weak<Services>,
}

impl Engines for WithPubSub {
    fn send<'a>(
        &'a self,
        request: &'a ConnectionRequest,
        cancel: &'a CancellationToken,
    ) -> PortFuture<'a, Result<EngineReply, Thrown>> {
        Box::pin(async move {
            let (EngineRequest::Redis(sent), Some(services)) = (&request.request, self.services.upgrade()) else {
                return self.inner.send(request, cancel).await;
            };
            if let Some(owner) = pubsub_owner(&request.connection)
                && let Some(names) = subscribed_names(&sent.command)
                && page_now(&services, &owner).is_some()
            {
                return watched_subscribe(self.inner.as_ref(), &services, &owner, &names, request, cancel).await;
            }
            let reply = self.inner.send(request, cancel).await?;
            if let EngineReply::Redis(RedisReply::Number(clients)) = &reply
                && is_publish(&sent.command)
                && let Some(publish) = lock(&services.pubsub.publishing).get_mut(&request.connection)
            {
                *publish = Some(*clients);
            }
            Ok(reply)
        })
    }
}

fn remembered_channel(services: &Services, connection: &ConnectionId) -> String {
    let state = services.state.get();
    state
        .runner
        .remembered
        .get(LAST_CHANNEL_KEY)
        .and_then(|remembered| remembered.get(connection.as_str()))
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// `pubsub.publish`: the notification says how many clients the server says received the message, and the page keeps
/// the channel for the next **Publish…**.
async fn publish(
    services: &Arc<Services>,
    runner: &Arc<Runner>,
    intent: Intent,
    connection: &ConnectionId,
) -> IntentResult {
    lock(&services.pubsub.publishing).insert(connection.clone(), None);
    let result = start_with_consoles(services, runner, intent).await;
    let clients = lock(&services.pubsub.publishing).remove(connection).flatten();
    if let (IntentResult::Done, Some(clients)) = (&result, clients) {
        let channel = remembered_channel(services, connection);
        change_page(services, connection, |mut page| {
            page.fields.last_channel = Some(channel.clone());
            page
        });
        services.notify(Notice::new("pubsub.publish", Level::Success, published_text(&channel, clients)));
    }
    result
}

/// Starts a feature from the window, with what the Pub/Sub pages add around their features; any other is started as
/// the consoles start it.
pub async fn start_with_pubsub(services: &Arc<Services>, runner: &Arc<Runner>, intent: Intent) -> IntentResult {
    let connection = intent.target.connection().cloned().or_else(|| services.state.get().nav.current.clone());
    let Some(connection) = connection.filter(|_| services.pubsub.started()) else {
        return start_with_consoles(services, runner, intent).await;
    };
    match intent.feature.as_str() {
        "pubsub.reconnect" => subscribe_again(Arc::clone(services), connection).await,
        "pubsub.publish" => publish(services, runner, intent, &connection).await,
        "pubsub.subscribe" => {
            let result = start_with_consoles(services, runner, intent).await;
            let done = matches!(result, IntentResult::Done);
            change_page(services, &connection, |mut page| {
                if page.fields.page_connection == PageConnection::Connecting && !done {
                    page.fields.page_connection = PageConnection::Closed;
                }
                page
            });
            result
        }
        _ => start_with_consoles(services, runner, intent).await,
    }
}

/// `pubsub.messages` `{ connection, format, rows }`: the rows the plan of an export named, as they are now.
///
/// # Errors
/// *There are no messages to export.* when the page is not open.
pub fn messages_file(services: &Services, args: &Json) -> Result<String, Thrown> {
    let fields = crate::actions::fields(args);
    let page = fields
        .get("connection")
        .and_then(Json::as_str)
        .and_then(|connection| page_now(services, &ConnectionId::from(connection)))
        .ok_or_else(|| Thrown::message(text::export::EMPTY))?;
    let numbers: Vec<u64> = fields
        .get("rows")
        .and_then(Json::as_array)
        .map(|rows| rows.iter().filter_map(Json::as_u64).collect())
        .unwrap_or_default();
    let format = match fields.get("format").and_then(Json::as_str) {
        Some("json") => ExportFormat::Json,
        Some("csv") => ExportFormat::Csv,
        _ => ExportFormat::Jsonl,
    };
    Ok(exported_text(&rows_numbered(&kept_rows(&page.kept), &numbers), format, page.fields.offset_minutes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_commands_watched {
        use super::*;

        #[test]
        fn are_the_subscribes_with_their_names() {
            let command = vec![Bytes::from_text("psubscribe"), Bytes::from_text("news.*")];
            assert_eq!(
                subscribed_names(&command),
                Some(vec![NamedSubscription { kind: SubscriptionKind::Pattern, name: Bytes::from_text("news.*") }])
            );
            assert_eq!(subscribed_names(&[Bytes::from_text("GET"), Bytes::from_text("k")]), None);
            assert!(is_publish(&[Bytes::from_text("publish")]));
        }
    }
}
