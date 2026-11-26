//! Ported from `src/main/actions/pubsub.ts`
//!
//! The actions of the Pub/Sub area: the app steps that open and close the page's own connection (`pubsub.open`,
//! `pubsub.hello`, `pubsub.auth`, `pubsub.close`), that change its list of subscriptions (`pubsub.add`,
//! `pubsub.remove`), its list of messages (`pubsub.pause`, `pubsub.resume`, `pubsub.clear`), what it shows
//! (`pubsub.events-of`, `pubsub.choices`), that open its tab (`pubsub.open-page`), and the system's dialog of the file
//! of an export (`pubsub.choose-file`). The password `HELLO` and `AUTH` send is read here from the secret storage and
//! goes to the page's client only: no step, no state and no line of the Log holds it.

use super::{action, fields, needed, text as text_field};
use crate::connections::{client_settings, find_connection, full_connection_string, thrown};
use crate::pubsub::{change_page, close_client, flush_messages, opening, page_now, received};
use crate::services::Services;
use crate::shell::{Choosing, FileDialog};
use crate::tabs::{Opening, open_tab};
use datardo_engines::{EngineError, PubSubPush, redis_address};
use datardo_features::connection::connect::REDIS_CONNECT_MS;
use datardo_features::pubsub::clear::cleared_page;
use datardo_features::pubsub::follow_oplog::oplog_link_of;
use datardo_features::pubsub::keep::kept_with_link;
use datardo_features::pubsub::pause::{paused_page, resumed_page};
use datardo_features::pubsub::show::{choices_asked, pubsub_tab};
use datardo_features::pubsub::subscribe::page_with_added;
use datardo_features::pubsub::text;
use datardo_features::pubsub::types::{NamedSubscription, PUBSUB_CLIENT_NAME, named_subscription, pubsub_client};
use datardo_features::pubsub::unsubscribe::page_without;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, CancellationToken, StateHolder};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, RedisRequest};
use datardo_shared::feature::StartedBy;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::pubsub::{PageConnection, PubSubPage};
use datardo_shared::state::tabs::TabSeed;
use std::sync::Arc;

fn connection_of(args: &Json) -> Result<ConnectionId, Thrown> {
    needed(args, "connection").map(ConnectionId::from)
}

fn page_of(services: &Services, connection: &ConnectionId) -> Result<PubSubPage, Thrown> {
    page_now(services, connection).ok_or_else(|| {
        let name = find_connection(services, connection).map_or_else(|| connection.to_string(), |saved| saved.name);
        Thrown::message(format!("The Pub/Sub page of {name} is not open."))
    })
}

fn subscriptions_of(args: &Json) -> Vec<NamedSubscription> {
    fields(args)
        .get("subscriptions")
        .and_then(Json::as_array)
        .map(|listed| listed.iter().filter_map(|each| named_subscription(Some(each))).collect())
        .unwrap_or_default()
}

/// Sends words on the page's client; an error of the server fails the step with its code.
async fn send_words(
    services: &Services,
    connection: &ConnectionId,
    words: &[String],
    cancel: &CancellationToken,
) -> Result<(), Thrown> {
    let request = ConnectionRequest {
        connection: pubsub_client(connection),
        request: EngineRequest::Redis(RedisRequest {
            database: 0,
            command: words.iter().map(|word| Bytes::from_text(word)).collect(),
            time_limit_ms: None,
        }),
    };
    services.engines.send(&request, cancel).await.map(|_| ()).map_err(|error| thrown(&error))
}

/// The password of the connection, from its connection string in the secret storage; empty when it has none.
fn password_of(services: &Services, connection: &ConnectionId) -> Result<String, Thrown> {
    let Some(full) = full_connection_string(services, connection) else { return Ok(String::new()) };
    redis_address(full.expose()).map(|address| address.password).map_err(|error| thrown(&error))
}

fn user_of(args: &Json) -> Option<String> {
    text_field(args, "user").map(str::to_owned)
}

/// `pubsub.open` `{ connection }`: opens the page's client, through the connection's TLS options and tunnel.
async fn open(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let saved = find_connection(&services, &connection);
    let settings =
        saved.as_ref().and_then(|saved| client_settings(&services, saved, REDIS_CONNECT_MS, StartedBy::User));
    let Some(settings) = settings else {
        let name = saved.map_or_else(|| connection.to_string(), |saved| saved.name);
        return Err(thrown(&EngineError::new(text::subscribe::not_connected(&name))));
    };
    opening(&services, &connection);
    change_page(&services, &connection, |mut page| {
        page.fields.page_connection = PageConnection::Connecting;
        page
    });
    let weak = Arc::downgrade(&services);
    let receiving = connection.clone();
    let listener = Arc::new(move |push: PubSubPush| {
        if let Some(services) = weak.upgrade() {
            received(&services, &receiving, push);
        }
    });
    if let Err(error) = services.engines.open_pub_sub(&pubsub_client(&connection), &settings, &cancel, listener).await {
        change_page(&services, &connection, |mut page| {
            if page.fields.page_connection == PageConnection::Connecting {
                page.fields.page_connection = if page.fields.disconnected_at.is_none() {
                    PageConnection::Closed
                } else {
                    PageConnection::Disconnected
                };
            }
            page
        });
        return Err(thrown(&error));
    }
    Ok(Json::Null)
}

/// `pubsub.hello` `{ connection, user? }`: `HELLO 3`, with `AUTH` and the password when there is a user.
async fn hello(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let mut words = vec!["HELLO".to_owned(), "3".to_owned()];
    if let Some(user) = user_of(&args) {
        words.extend(["AUTH".to_owned(), user, password_of(&services, &connection)?]);
    }
    words.extend(["SETNAME".to_owned(), PUBSUB_CLIENT_NAME.to_owned()]);
    send_words(&services, &connection, &words, &cancel).await?;
    Ok(Json::Null)
}

/// `pubsub.auth` `{ connection, user }`: `AUTH` on a server without RESP3.
async fn auth(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    let user = user_of(&args).unwrap_or_else(|| "default".to_owned());
    let words = vec!["AUTH".to_owned(), user, password_of(&services, &connection)?];
    send_words(&services, &connection, &words, &cancel).await?;
    Ok(Json::Null)
}

/// `pubsub.close` `{ connection }`: the page's client closed, with its last subscription.
async fn close(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let connection = connection_of(&args)?;
    close_client(&services, &connection).await;
    change_page(&services, &connection, |mut page| {
        page.fields.disconnected_at = None;
        page.fields.retry_at = None;
        page.fields.retry_error = None;
        page.fields.page_connection = PageConnection::Closed;
        page.fields.tries = 0;
        page
    });
    Ok(Json::Null)
}

/// What a page action does to the page, from its arguments.
type PageChange = fn(&Services, PubSubPage, &Json) -> PubSubPage;

/// Changes the page with what is received until now in its list first, so that the order of the list holds.
fn page_action(services: &Arc<Services>, change: PageChange) -> AppAction {
    let services = Arc::clone(services);
    super::at_once(move |args| {
        let connection = connection_of(args)?;
        page_of(&services, &connection)?;
        flush_messages(&services, &connection);
        change_page(&services, &connection, |page| change(&services, page, args));
        Ok(Json::Null)
    })
}

fn added(_: &Services, mut page: PubSubPage, args: &Json) -> PubSubPage {
    page.fields.field_error = None;
    page_with_added(&page, &subscriptions_of(args))
}

/// `pubsub.events-of` `{ connection, eventsOf }`: the rows of the events of a MongoDB connection, or `null` for
/// **Off**.
fn events_of(services: &Services, page: PubSubPage, args: &Json) -> PubSubPage {
    let state = services.state.get();
    let saved = text_field(args, "eventsOf")
        .and_then(|mongo| saved_connection(&state.connections, &ConnectionId::from(mongo)).cloned());
    let link = saved.as_ref().and_then(oplog_link_of);
    let mut after = page.clone();
    after.fields.events_of = saved.filter(|_| link.is_some()).map(|saved| saved.saved.id);
    after.kept = kept_with_link(&page.kept, link.as_ref());
    after
}

/// `pubsub.choices` `{ connection, choices }`: the kind of the field and the filter, kept with the tab.
fn choices(_: &Services, mut page: PubSubPage, args: &Json) -> PubSubPage {
    let asked = fields(args).get("choices").and_then(Json::as_object).and_then(choices_asked);
    if let Some(asked) = asked {
        page.fields.name_kind = asked.name_kind;
        page.fields.filter = asked.filter;
    }
    page
}

/// `pubsub.open-page` `{ connection }`: the Pub/Sub tab of the connection opened or made active, as `tab.open` does.
/// It opens the tab itself: a plan started from a step would wait in the runner's line behind the plan of the step.
fn open_page(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let connection = connection_of(args)?;
    open_tab(
        services,
        TabSeed { shows: pubsub_tab(&connection), section: None, memory: None, draft: None },
        Opening::shown(),
    );
    page_of(services, &connection)?;
    Ok(Json::Null)
}

/// `pubsub.choose-file` `{ name }`: the system's save dialog for an export; the path, or null.
async fn choose_file(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let mut dialog = FileDialog::new(Choosing::SaveFile, text::export::QUESTION);
    dialog.button = Some(text::export::BUTTON.to_owned());
    let name = text_field(&args, "name").unwrap_or("pubsub.jsonl");
    // The documents folder, as Electron's `documents`, else the home folder.
    let folder = services.shell.home().map(|home| {
        let documents = home.join("Documents");
        if documents.is_dir() { documents } else { home }
    });
    dialog.default_path = Some(folder.map_or_else(|| name.into(), |folder| folder.join(name)));
    let chosen = services.shell.choose(dialog).await.filter(|path| !path.as_os_str().is_empty());
    Ok(chosen.map_or(Json::Null, |path| Json::from(path.to_string_lossy().into_owned())))
}

/// The actions of the Pub/Sub area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let opening = Arc::clone(services);
    let greeting = Arc::clone(services);
    let authenticating = Arc::clone(services);
    let closing = Arc::clone(services);
    let showing = Arc::clone(services);
    let choosing = Arc::clone(services);
    vec![
        ("pubsub.open", action(move |args, cancel, _| open(Arc::clone(&opening), args, cancel))),
        ("pubsub.hello", action(move |args, cancel, _| hello(Arc::clone(&greeting), args, cancel))),
        ("pubsub.auth", action(move |args, cancel, _| auth(Arc::clone(&authenticating), args, cancel))),
        ("pubsub.close", action(move |args, _, _| close(Arc::clone(&closing), args))),
        ("pubsub.add", page_action(services, added)),
        ("pubsub.remove", page_action(services, |_, page, args| page_without(&page, &subscriptions_of(args)))),
        ("pubsub.pause", page_action(services, |_, page, _| paused_page(&page))),
        ("pubsub.resume", page_action(services, |_, page, _| resumed_page(&page))),
        ("pubsub.clear", page_action(services, |_, page, _| cleared_page(&page))),
        ("pubsub.events-of", page_action(services, events_of)),
        ("pubsub.choices", page_action(services, choices)),
        ("pubsub.open-page", super::at_once(move |args| open_page(&showing, args))),
        ("pubsub.choose-file", action(move |args, _, _| choose_file(Arc::clone(&choosing), args))),
    ]
}
