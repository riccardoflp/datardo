//! Ported from `src/features/nav/open-on-another-connection.ts`
//! Feature: nav.open-on-another-connection. Opens what the active tab shows, with the same query, on another
//! connection of the same engine: the same collection on staging and on production, the same keys on two caches. It
//! reads only, on both sides.

use super::switch_connection::{engine_text, switcher_groups};
use super::text;
use super::types::{
    ActiveTab, NavInput, SavedConnection, app_plan, app_step, find_connection, nav_input, start_args, tab_connection,
    text_arg,
};
use datardo_shared::engine_request::{
    ConnectionRequest, EngineRequest, MongoRequest, RedisReply, redis_command, redis_command_bytes,
};
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, OperationFeature, Outcome, ReadFeature, ReadRequest, ReadStart, Reply, ask,
    need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::string_of;
use datardo_shared::json::{Bytes, Json, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The identifier of the read this feature asks for on the other connection.
pub const SIDE_READ_ID: &str = "nav.open-on-another-connection:read";

/// The tabs it is shown on: a collection tab, a keys tab, a key tab.
#[must_use]
pub fn is_shown_on(tab: &ActiveTab) -> bool {
    matches!(tab.shows, TabShows::Collection { .. } | TabShows::Keys { .. } | TabShows::Key { .. })
}

/// The other saved connections of the engine of the active tab, never the tab's own.
#[must_use]
pub fn other_connections(input: &NavInput) -> Vec<&SavedConnection> {
    let Some(own) = find_connection(&input.connections, tab_connection(&input.active_tab.shows)) else {
        return Vec::new();
    };
    if !is_shown_on(&input.active_tab) {
        return Vec::new();
    }
    input.connections.iter().filter(|connection| connection.engine == own.engine && connection.id != own.id).collect()
}

/// Why the button is disabled, or `None` when another connection can be chosen.
#[must_use]
pub fn disabled_reason(input: &NavInput) -> Option<String> {
    let own = find_connection(&input.connections, tab_connection(&input.active_tab.shows))?;
    if !other_connections(input).is_empty() {
        return None;
    }
    Some(text::another::no_other(engine_text(own.engine)))
}

/// What is read on the connection chosen, to know whether the same thing is there.
#[must_use]
pub fn side_requests(tab: &ActiveTab, other: &SavedConnection) -> Vec<ConnectionRequest> {
    let request = match &tab.shows {
        TabShows::Collection { database, .. } => EngineRequest::Mongodb(MongoRequest {
            database: database.clone(),
            collection: None,
            method: "getCollectionInfos".to_owned(),
            arguments: vec![json!({}), json!({ "nameOnly": true })],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
        TabShows::Key { database, key, .. } => EngineRequest::Redis(redis_command_bytes(
            *database,
            vec![Bytes::from_text("EXISTS"), Bytes::from_text(key)],
        )),
        TabShows::Keys { database, .. } => {
            EngineRequest::Redis(redis_command(*database, &["SELECT", &database.to_string()]))
        }
        TabShows::App { .. }
        | TabShows::Document { .. }
        | TabShows::Page { .. }
        | TabShows::Playground { .. }
        | TabShows::Console { .. } => return Vec::new(),
    };
    vec![ConnectionRequest { connection: other.id.clone(), request }]
}

/// What the read found: the names of the collections, whether the key exists, whether the database answers.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SideFound {
    /// The names of the collections.
    Collections {
        /// The names.
        names: Vec<String>,
    },
    /// Whether the key exists, or the database answers.
    Exists {
        /// Whether.
        exists: bool,
    },
}

/// The name of a collection in the reply of `getCollectionInfos`: `String(info.name)` of an object, else
/// `String(info)`.
fn name_of(info: &Json) -> String {
    match info {
        Json::Object(fields) => string_of(fields.get("name")),
        other => string_of(Some(other)),
    }
}

/// Turns the replies of the side read into what it found.
#[must_use]
pub fn parse_side(replies: &[Reply]) -> SideFound {
    match replies.first() {
        Some(Reply::Mongo(Json::Array(infos)) | Reply::App(Json::Array(infos))) => {
            SideFound::Collections { names: infos.iter().map(name_of).collect() }
        }
        Some(Reply::Redis(RedisReply::Array(items))) => {
            SideFound::Collections { names: items.iter().map(|item| string_of(Some(&to_json(item)))).collect() }
        }
        Some(Reply::Mongo(reply) | Reply::App(reply)) => SideFound::Exists {
            exists: reply.as_f64() == Some(1.0) || reply.as_str() == Some("OK") || reply == &Json::Bool(true),
        },
        Some(Reply::Redis(reply)) => SideFound::Exists {
            exists: match reply {
                RedisReply::Number(number) => *number == 1.0,
                RedisReply::Bytes(bytes) => bytes.as_slice() == b"OK",
                RedisReply::Bool(flag) => *flag,
                _ => false,
            },
        },
        Some(Reply::Failed { .. }) | None => SideFound::Exists { exists: false },
    }
}

/// The decision once the side read is back: a refusal, or the plan that opens the tab there.
#[must_use]
pub fn decide(tab: &ActiveTab, other: &SavedConnection, found: &SideFound) -> Outcome {
    match &tab.shows {
        TabShows::Collection { database, collection, .. } => {
            let names: &[String] = match found {
                SideFound::Collections { names } => names,
                SideFound::Exists { .. } => &[],
            };
            if names.is_empty() {
                return refuse(
                    "nav.open-on-another-connection/no-database",
                    text::another::no_database(&other.name, database),
                );
            }
            if !names.contains(collection) {
                let message = text::another::no_collection(&other.name, collection, database);
                return refuse("nav.open-on-another-connection/no-collection", message);
            }
            opened(&format!("open {database}.{collection} on {}", other.name), tab, other)
        }
        TabShows::Key { database, key, .. } => {
            if *found == (SideFound::Exists { exists: false }) {
                let message = text::another::no_key(&other.name, key, &format!("db{database}"));
                return refuse("nav.open-on-another-connection/no-key", message);
            }
            opened(&format!("open the key {key} in db{database} on {}", other.name), tab, other)
        }
        TabShows::Keys { database, namespace, .. } => {
            let database = format!("db{database}");
            if *found == (SideFound::Exists { exists: false }) {
                let message = text::another::no_database(&other.name, &database);
                return refuse("nav.open-on-another-connection/no-database", message);
            }
            let what = match namespace {
                None => database,
                Some(namespace) => format!("{namespace} in {database}"),
            };
            opened(&format!("open the keys of {what} on {}", other.name), tab, other)
        }
        TabShows::App { .. }
        | TabShows::Document { .. }
        | TabShows::Page { .. }
        | TabShows::Playground { .. }
        | TabShows::Console { .. } => run(app_plan(text::commands::OPEN_ON_ANOTHER, Vec::new(), Vec::new())),
    }
}

fn opened(words: &str, tab: &ActiveTab, other: &SavedConnection) -> Outcome {
    let mut shows = to_json(tab);
    if let Json::Object(fields) = &mut shows {
        fields.insert("connection".to_owned(), Json::String(other.id.as_str().to_owned()));
    }
    run(app_plan(
        text::commands::OPEN_ON_ANOTHER,
        vec![app_step(words, "tab.open", json!({ "shows": shows }))],
        Vec::new(),
    ))
}

/// The plan for the nav input given.
///
/// # Errors
/// When what the side read found is not what [`parse_side`] gives.
pub fn plan_for(input: &NavInput, answers: &Answers) -> Decided<Outcome> {
    let others = other_connections(input);
    if others.is_empty() {
        return Ok(run(app_plan(text::commands::OPEN_ON_ANOTHER, Vec::new(), Vec::new())));
    }
    let args = start_args(answers);
    let picked = answers.get("connection").filter(|picked| !picked.is_null()).or_else(|| args.get("connection"));
    let other = picked.and_then(Json::as_str).and_then(|picked| others.iter().copied().find(|each| each.id == picked));
    let Some(other) = other else {
        let owned: Vec<SavedConnection> = others.into_iter().cloned().collect();
        let choices = switcher_groups(&owned, None, "")
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| Choice {
                value: row.connection.id.as_str().to_owned(),
                label: row.connection.name,
                description: row.connection.read_only.then(|| text::connection::READ_ONLY.to_owned()),
                color: None,
                element: None,
            })
            .collect();
        return Ok(ask(Question {
            title: text::another::QUESTION.to_owned(),
            text: None,
            button: text::another::BUTTON.to_owned(),
            fields: vec![Field::PickOne(PickOne {
                key: "connection".to_owned(),
                label: text::another::QUESTION.to_owned(),
                choices,
                default: None,
            })],
            element: None,
            about: None,
            key: None,
        }));
    };
    let Some(found) = answers.get("found").filter(|found| !found.is_null()) else {
        return Ok(need_read("found", SIDE_READ_ID, json!({ "connection": other.id })));
    };
    let found: SideFound = serde_json::from_value(found.clone()).map_err(|error| Failure::new(error.to_string()))?;
    Ok(decide(&input.active_tab, other, &found))
}

/// Opens what the active tab shows on another connection: `args.connection`, or the one the user picks.
///
/// # Errors
/// When what the side read found is not what [`parse_side`] gives.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    plan_for(&nav_input(&context.state), answers)
}

/// The feature, as the runner starts it.
pub const OPEN_ON_ANOTHER_CONNECTION: OperationFeature =
    OperationFeature { id: "nav.open-on-another-connection", plan };

/// What the side read sends: the requests of [`side_requests`] on the connection asked for.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn side_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let input = nav_input(&context.state);
    let other = text_arg(args, "connection").and_then(|asked| {
        let asked = ConnectionId::from(asked);
        find_connection(&input.connections, Some(&asked)).cloned()
    });
    let requests = other.map(|other| side_requests(&input.active_tab, &other)).unwrap_or_default();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// What the side read found, as JSON.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn side_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&parse_side(replies)))
}

/// The read on the other connection, as the runner starts it for [`plan`].
pub const SIDE_READ: ReadFeature =
    ReadFeature { id: "nav.open-on-another-connection:read", request: side_request, parse: side_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_open_on_another_connection {
        use super::super::*;
        use crate::nav::testing::{
            cache_local, connection, input, keys_of, local, orders_tab, outcome_json, production, staging,
        };
        use datardo_shared::engine_request::EngineName;
        use datardo_shared::feature::first_answers;

        fn cache_staging() -> SavedConnection {
            connection("cache-staging", "Cache staging", EngineName::Redis)
        }

        fn key_tab() -> ActiveTab {
            ActiveTab::of(TabShows::Key {
                connection: cache_local().id,
                database: 0,
                key: "orders:2026:42".to_owned(),
                key_hex: None,
                separator: ":".to_owned(),
            })
        }

        fn keys_tab() -> ActiveTab {
            ActiveTab::of(keys_of(&cache_local(), 3, None))
        }

        fn all() -> Vec<SavedConnection> {
            vec![local(), staging(), production(), cache_local(), cache_staging()]
        }

        fn answers(value: Json) -> Answers {
            match value {
                Json::Object(object) => object,
                _ => Answers::new(),
            }
        }

        fn names(connections: &[&SavedConnection]) -> Vec<String> {
            connections.iter().map(|each| each.name.clone()).collect()
        }

        #[test]
        fn asks_which_connection_offering_the_others_of_the_same_engine_and_never_the_tab_s_own() {
            let nav = NavInput { connections: all(), active_tab: orders_tab(), ..input() };
            assert_eq!(names(&other_connections(&nav)), vec!["Staging", "Production"]);
            let outcome = outcome_json(&plan_for(&nav, &first_answers(Json::Null)).unwrap());
            assert_eq!(outcome["kind"], "ask");
            assert_eq!(outcome["question"]["title"], "Open on which connection?");
            let keys = NavInput { connections: all(), active_tab: key_tab(), ..input() };
            assert_eq!(names(&other_connections(&keys)), vec!["Cache staging"]);
        }

        #[test]
        fn reads_the_collections_of_shop_on_the_connection_chosen_then_opens_shop_orders_there() {
            let nav = NavInput { connections: all(), active_tab: orders_tab(), ..input() };
            let outcome = plan_for(&nav, &answers(json!({ "args": null, "connection": "staging" }))).unwrap();
            assert_eq!(
                outcome_json(&outcome),
                json!({ "kind": "read", "need": { "key": "found", "read": SIDE_READ_ID, "args": { "connection": "staging" } } })
            );
            let requests = to_json(&side_requests(&orders_tab(), &staging()));
            assert_eq!(requests[0]["connection"], "staging");
            assert_eq!(requests[0]["request"]["database"], "shop");
            assert_eq!(requests[0]["request"]["method"], "getCollectionInfos");
            assert_eq!(requests[0]["request"]["arguments"], json!([{}, { "nameOnly": true }]));
            let found = parse_side(&[Reply::Mongo(json!([{ "name": "orders" }, { "name": "users" }]))]);
            let outcome =
                plan_for(&nav, &answers(json!({ "args": null, "connection": "staging", "found": to_json(&found) })))
                    .unwrap();
            let outcome = outcome_json(&outcome);
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["steps"][0]["text"], "open shop.orders on Staging");
            assert_eq!(outcome["plan"]["steps"][0]["action"], "tab.open");
        }

        #[test]
        fn carries_over_the_section_shown() {
            let tab = ActiveTab { section: Some("Indexes".to_owned()), ..orders_tab() };
            let outcome =
                outcome_json(&decide(&tab, &staging(), &SideFound::Collections { names: vec!["orders".to_owned()] }));
            let shows = &outcome["plan"]["steps"][0]["args"]["shows"];
            assert_eq!(shows["section"], "Indexes");
            assert_eq!(shows["connection"], "staging");
        }

        #[test]
        fn refuses_when_staging_has_shop_without_orders_and_when_it_has_no_collection_in_shop() {
            assert_eq!(
                decide(&orders_tab(), &staging(), &SideFound::Collections { names: vec!["users".to_owned()] }),
                refuse("nav.open-on-another-connection/no-collection", "Staging has no collection orders in shop.")
            );
            assert_eq!(
                decide(&orders_tab(), &staging(), &SideFound::Collections { names: Vec::new() }),
                refuse("nav.open-on-another-connection/no-database", "Staging has no database shop.")
            );
        }

        #[test]
        fn on_the_key_tab_of_orders_2026_42_refuses_when_exists_returns_0() {
            let request = to_json(&side_requests(&key_tab(), &cache_staging())[0].request);
            assert_eq!(request["engine"], "redis");
            assert_eq!(request["database"], 0);
            assert_eq!(
                decide(&key_tab(), &cache_staging(), &parse_side(&[Reply::Redis(RedisReply::Number(0.0))])),
                refuse("nav.open-on-another-connection/no-key", "Cache staging has no key orders:2026:42 in db0.")
            );
            let opened = outcome_json(&decide(
                &key_tab(),
                &cache_staging(),
                &parse_side(&[Reply::Redis(RedisReply::Number(1.0))]),
            ));
            assert_eq!(opened["plan"]["steps"][0]["text"], "open the key orders:2026:42 in db0 on Cache staging");
        }

        #[test]
        fn on_a_keys_tab_of_db3_refuses_a_server_where_the_database_is_not_there() {
            assert_eq!(
                decide(&keys_tab(), &cache_staging(), &SideFound::Exists { exists: false }),
                refuse("nav.open-on-another-connection/no-database", "Cache staging has no database db3.")
            );
        }

        #[test]
        fn sends_nothing_but_reads_on_a_read_only_connection_too() {
            let read_only = SavedConnection { read_only: true, ..staging() };
            let requests = side_requests(&orders_tab(), &read_only);
            assert!(requests.iter().all(|each| matches!(
                &each.request,
                EngineRequest::Mongodb(request) if request.method == "getCollectionInfos"
            )));
        }

        /// The TypeScript also reads the scope bar, which the window draws (D76).
        #[test]
        fn with_local_the_only_mongodb_connection_is_disabled_and_says_why() {
            let nav = NavInput { connections: vec![local(), cache_local()], active_tab: orders_tab(), ..input() };
            assert_eq!(disabled_reason(&nav).as_deref(), Some("No other MongoDB connection."));
        }

        /// The TypeScript reads the scope bar, which the window draws (D76); here, the tabs it is shown on.
        #[test]
        fn is_not_shown_on_home() {
            let nav = NavInput { connections: all(), ..input() };
            assert!(!is_shown_on(&nav.active_tab));
            assert!(other_connections(&nav).is_empty());
        }
    }
}
