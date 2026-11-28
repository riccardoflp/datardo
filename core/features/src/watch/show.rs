//! Ported from `src/features/watch/show.ts`
//! Feature: watch.show
//!
//! The Watch changes page: the change events of a collection, a database or the whole deployment as they arrive,
//! newest first. The window draws it (`src/features/watch/show.ts`) from its state (`page/state.rs`); [`plan`] is
//! what **Watch changes** and Go to start: it opens the page in a page tab of the connection's group, one for each
//! thing watched, connecting the connection first when it is not connected. The stream opens by itself when the page opens
//! (`watch.stream`).

use super::text::{control_text, show_text};
use super::types::Watched;
use crate::history::types::object_of;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, NO_DANGER, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply,
    Undo, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde_json::json;

/// The page of a Watch changes tab.
pub const WATCH_PAGE: &str = "watch";

/// The title of the tab: **Watch: `<collection>`**, **Watch: `<database>`** or **Watch: `<connection>`**.
#[must_use]
pub fn watch_title(watched: &Watched, connection_name: &str) -> String {
    show_text::tab_title(watched.collection.as_deref().or(watched.database.as_deref()).unwrap_or(connection_name))
}

/// What the page's tab shows: one tab for each thing watched.
#[must_use]
pub fn watch_shows(watched: &Watched, connection_name: &str) -> TabShows {
    TabShows::Page {
        connection: ConnectionId::from(watched.connection.as_str()),
        title: watch_title(watched, connection_name),
        page: WATCH_PAGE.to_owned(),
        database: watched.database.clone(),
        of: watched.collection.clone().map(|collection| vec![collection]),
    }
}

/// What a tab's shows says is watched, for Go to: its collection, or its database; not a view's collection.
fn watched_of_tab(shows: &TabShows) -> Option<Watched> {
    let watched = |connection: &ConnectionId, database: Option<&String>, collection: Option<&String>| Watched {
        connection: connection.as_str().to_owned(),
        database: database.cloned(),
        collection: collection.cloned(),
    };
    match shows {
        TabShows::Collection { connection, database, collection, view } => {
            let collection = if *view == Some(true) { None } else { Some(collection) };
            Some(watched(connection, Some(database), collection))
        }
        TabShows::Document { connection, database, collection, .. } => {
            Some(watched(connection, Some(database), Some(collection)))
        }
        TabShows::Page { connection, page, database, of, .. } => {
            let Some(database) = database else {
                return Some(watched(connection, None, None));
            };
            let collection = if page == WATCH_PAGE { of.as_ref().and_then(|of| of.first()) } else { None };
            Some(watched(connection, Some(database), collection))
        }
        _ => None,
    }
}

/// What is watched, from the target: a collection, a database, a connection; for Go to, the active tab's.
#[must_use]
pub fn watched_of(context: &Context) -> Option<Watched> {
    let of = |connection: &ConnectionId, database: Option<&String>, collection: Option<&String>| Watched {
        connection: connection.as_str().to_owned(),
        database: database.cloned(),
        collection: collection.cloned(),
    };
    match &context.target {
        Target::Collection { connection, database, collection } => {
            return Some(of(connection, Some(database), Some(collection)));
        }
        Target::Database { connection, database } => return Some(of(connection, Some(database), None)),
        Target::Connection { connection } => return Some(of(connection, None, None)),
        Target::App | Target::Tab { .. } => {}
        _ => return None,
    }
    active_tab_of(&context.state.tabs)
        .and_then(|active| watched_of_tab(&active.shows))
        .or_else(|| context.state.nav.current.as_ref().map(|current| of(current, None, None)))
}

/// Feature: watch.show — opens the page of what is watched, connecting the connection first when it is not.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let watched = watched_of(context);
    let saved = watched.as_ref().and_then(|watched| {
        saved_connection(&context.state.connections, &ConnectionId::from(watched.connection.as_str()))
    });
    let mut after = Vec::new();
    if let (Some(watched), Some(saved)) = (&watched, saved.filter(|saved| saved.saved.engine == EngineName::Mongodb)) {
        let connection = saved.saved.id.clone();
        let target = Target::Connection { connection: connection.clone() };
        if connection_state(&context.state.connections, &connection) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        let shows = watch_shows(watched, &saved.saved.name);
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": to_json(&shows) })),
        });
    }
    Ok(run(Plan {
        title: show_text::COMMAND.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: control_text::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

/// The identifier of the read of whether the watched collection records pre-images.
pub const PRE_IMAGES_READ_ID: &str = "watch.show:pre-images";

/// `db.getSiblingDB("shop").getCollectionInfos({ name: "orders" })`.
#[must_use]
pub fn pre_images_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![json!({ "name": collection }), json!({ "nameOnly": false })],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// Whether the collection records pre-images: `options.changeStreamPreAndPostImages.enabled` of the first collection
/// of the reply of `listCollections`.
#[must_use]
pub fn records_pre_images(reply: Option<&Json>) -> bool {
    let info = reply.and_then(Json::as_array).and_then(|list| list.first());
    let options = object_of(object_of(info).get("options"));
    object_of(options.get("changeStreamPreAndPostImages")).get("enabled") == Some(&Json::Bool(true))
}

fn pre_images_read_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = object_of(Some(args));
    let text = |key: &str| fields.get(key).and_then(Json::as_str);
    let (Some(connection), Some(database), Some(collection)) =
        (text("connection"), text("database"), text("collection"))
    else {
        return Err(Failure::new("watch.show:pre-images needs a collection."));
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(connection),
            request: EngineRequest::Mongodb(pre_images_request(database, collection)),
        }],
        failed_requests: None,
    }))
}

fn pre_images_read_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Bool(records_pre_images(replies.first().map(Reply::to_json).as_ref())))
}

/// `watch.show:pre-images`: started with `{ connection, database, collection }`; answers whether the collection
/// records pre-images.
pub const PRE_IMAGES_READ: ReadFeature = ReadFeature {
    id: "watch.show:pre-images",
    request: pre_images_read_request,
    parse: pre_images_read_parse,
    after: None,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    mod watch_show {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of, from_json};
        use crate::history::testing::mongo_state;
        use crate::watch::testing::{TAB, outcome_json, typescript_outcome};
        use datardo_shared::state::tabs::Tab;

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn local_on(collection: Option<&str>) -> Target {
            let connection = ConnectionId::from("c-local");
            match collection {
                Some(collection) => {
                    Target::Collection { connection, database: "shop".to_owned(), collection: collection.to_owned() }
                }
                None => Target::Connection { connection },
            }
        }

        #[test]
        fn opens_the_tab_watch_orders_which_says_watching_and_waits_for_changes() {
            let outcome =
                plan(&context_of("watch.show", mongo_state("replica-set"), local_on(Some("orders"))), &Answers::new())
                    .unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show orders"));
            let opened = plan_of(outcome);
            assert_eq!(
                to_json(&opened.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": {
                        "shows": {
                            "kind": "page",
                            "connection": "c-local",
                            "page": "watch",
                            "title": "Watch: orders",
                            "database": "shop",
                            "of": ["orders"],
                        },
                    },
                }])
            );
            let outcome =
                plan(&context_of("watch.show", mongo_state("unknown"), local_on(Some("orders"))), &Answers::new())
                    .unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show not connected"));
            let not_connected = plan_of(outcome);
            assert_eq!(
                to_json(&not_connected.after[0]),
                json!({
                    "kind": "start",
                    "feature": "connection.connect",
                    "target": { "kind": "connection", "connection": "c-local" },
                })
            );
        }

        #[test]
        fn opens_the_tab_watch_local_for_the_deployment() {
            let outcome =
                plan(&context_of("watch.show", mongo_state("replica-set"), local_on(None)), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show deployment"));
            let opened = plan_of(outcome);
            assert_match(
                &to_json(opened.after.last().unwrap()),
                &json!({ "args": { "shows": { "title": "Watch: Local", "page": "watch" } } }),
            );
        }

        #[test]
        fn opens_nothing_on_a_view_go_to_on_its_tab_watches_its_database() {
            let mut state = mongo_state("replica-set");
            let tab: Tab = from_json(json!({
                "id": TAB,
                "shows": {
                    "kind": "collection",
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "big_orders",
                    "view": true,
                },
                "lastActive": 1,
                "loaded": true,
            }));
            state.tabs.tabs = vec![tab];
            state.tabs.active = Some(datardo_shared::ids::TabId::from(TAB));
            let opened = plan_of(plan(&context_of("watch.show", state, Target::App), &Answers::new()).unwrap());
            assert_match(
                &to_json(opened.after.last().unwrap()),
                &json!({ "args": { "shows": { "title": "Watch: shop", "database": "shop" } } }),
            );
        }
    }
}
