//! Ported from `src/features/saved-query/connection-list.ts`
//! Feature: saved-query.connection-list
//!
//! Every saved query the current connection can run, whatever its collection, for Go to and for **Pinned** of the tree
//! island: its saved queries for me, and the files of its queries folder that name no connection or this one, whose
//! collection the tree last read (a database whose collections were not read yet lists its files). Recent queries are
//! not listed. The main process answers the app read `saved-query.connection-list` with `{ connectionName, mine,
//! folder, databases? }`: the queries for me of the connection, the reading of its queries folder (or `null`), and the
//! databases the tree last read, each with its collections when they were read.

use super::list::{list_of, mine_of, saved_in_order};
use super::read_folder::{folder_queries_of, no_folder_queries, queries_folder_of};
use super::show::query_line;
use super::text;
use super::types::{SavedQuery, SavedQueryPlace, fields_of, namespace_of, pin_of_saved, query_json};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::nav::Pin;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The app read that the main process answers with the saved queries of a connection.
pub const CONNECTION_LIST_ACTION: &str = "saved-query.connection-list";

/// A saved query as Go to lists it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ConnectionQueryItem {
    /// The saved query.
    pub query: SavedQuery,
    /// Its name.
    pub title: String,
    /// `shop.orders · Me` or `shop.orders · Folder`.
    pub context: String,
    /// The query on one line, as in the queries list.
    pub line: String,
}

/// The saved queries of a connection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionQueries {
    /// The name of the connection.
    pub connection_name: String,
    /// Its saved queries.
    pub items: Vec<ConnectionQueryItem>,
}

/// The databases the tree last read, and the collections of those whose collections it read.
type TreeNames = Option<BTreeMap<String, Option<BTreeSet<String>>>>;

fn tree_names_of(value: Option<&Json>) -> TreeNames {
    let Some(Json::Array(databases)) = value else {
        return None;
    };
    let mut names = BTreeMap::new();
    for each in databases {
        let fields = fields_of(Some(each));
        let Some(name) = fields.get("name").and_then(Json::as_str) else {
            continue;
        };
        let read = match fields.get("collections") {
            Some(Json::Array(collections)) => {
                Some(collections.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            }
            _ => None,
        };
        names.insert(name.to_owned(), read);
    }
    Some(names)
}

fn is_in_tree(query: &SavedQuery, tree: &TreeNames) -> bool {
    let Some(tree) = tree else {
        return true;
    };
    match tree.get(query.database()) {
        None => false,
        Some(None) => true,
        Some(Some(collections)) => collections.contains(query.collection()),
    }
}

fn is_for_connection(query: &SavedQuery, connection_name: &str) -> bool {
    match query {
        SavedQuery::Me(_) => true,
        SavedQuery::Folder(query) => query
            .connection
            .as_deref()
            .is_none_or(|named| js_trim(named).to_lowercase() == js_trim(connection_name).to_lowercase()),
    }
}

fn item_of(query: SavedQuery) -> ConnectionQueryItem {
    let place = match query {
        SavedQuery::Me(_) => text::show::ME,
        SavedQuery::Folder(_) => text::show::FOLDER,
    };
    ConnectionQueryItem {
        title: query.name().to_owned(),
        context: text::connection_list::context(&namespace_of(query.database(), query.collection()), place),
        line: query_line(query.query()),
        query,
    }
}

/// Whether Go to finds an item by the text typed: in its name, its description or the name of its collection.
#[must_use]
pub fn is_found(item: &ConnectionQueryItem, typed: &str) -> bool {
    let wanted = js_trim(typed).to_lowercase();
    [item.query.name(), item.query.description().unwrap_or(""), item.query.collection()]
        .iter()
        .any(|each| each.to_lowercase().contains(&wanted))
}

/// What a pin of a saved query holds: for a query for me, the query itself; for one in the folder, the path of its file
/// inside the queries folder, so that the pin follows the file and is gone with it.
#[must_use]
pub fn pin_of(query: &SavedQuery) -> Json {
    to_json(&pin_of_saved(query))
}

/// What a click on a pinned saved query starts `saved-query.run` with: the query it names, read from the list, so that
/// a query saved again runs as it is now; for one for me, the query the pin holds when it is no longer listed. `None`
/// for a pin of anything else.
#[must_use]
pub fn pin_run_args(connection: &str, pin: &Pin) -> Option<Json> {
    let Pin::SavedQuery { database, collection, name, place, file, query } = pin else {
        return None;
    };
    let mut saved = JsonObject::new();
    saved.insert("place".to_owned(), to_json(&place.unwrap_or(SavedQueryPlace::Me)));
    saved.insert("name".to_owned(), Json::from(name.as_str()));
    if let Some(file) = file {
        saved.insert("file".to_owned(), Json::from(file.as_str()));
    }
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(connection));
    args.insert("database".to_owned(), Json::from(database.as_str()));
    args.insert("collection".to_owned(), Json::from(collection.as_str()));
    args.insert("saved".to_owned(), Json::Object(saved));
    if let Some(query) = query {
        args.insert("query".to_owned(), query.clone());
    }
    Some(Json::Object(args))
}

/// What choosing an item, or its pin, starts `saved-query.run` with.
#[must_use]
pub fn run_args(connection: &str, query: &SavedQuery) -> Json {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(connection));
    args.insert("database".to_owned(), Json::from(query.database()));
    args.insert("collection".to_owned(), Json::from(query.collection()));
    args.insert("query".to_owned(), query_json(query.query()));
    args.insert("name".to_owned(), Json::from(query.name()));
    Json::Object(args)
}

/// Asks Datardo's data for the saved queries of `args.connection`, or of the current connection; `args.databases`, the
/// names the tree of the window last read, is handed on and comes back in the reply.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = fields_of(Some(args));
    let connection = match fields.get("connection") {
        Some(Json::String(named)) => named.clone(),
        _ => context.state.nav.current.as_ref().map(|current| current.as_str().to_owned()).unwrap_or_default(),
    };
    let folder = queries_folder_of(context, &connection).map_or(Json::Null, Json::from);
    let mut request = JsonObject::new();
    request.insert("connection".to_owned(), Json::from(connection));
    request.insert("queriesFolder".to_owned(), folder);
    if let Some(databases @ Json::Array(_)) = fields.get("databases") {
        request.insert("databases".to_owned(), databases.clone());
    }
    Ok(ReadStart::Request(ReadRequest::App { action: CONNECTION_LIST_ACTION.to_owned(), args: Json::Object(request) }))
}

/// The saved queries of the connection that Go to and **Pinned** may show, in order of name.
#[must_use]
pub fn connection_queries(replies: &[Reply]) -> ConnectionQueries {
    let reply = replies.first().map(Reply::to_json);
    let reply = fields_of(reply.as_ref());
    let connection_name = reply.get("connectionName").and_then(Json::as_str).unwrap_or("").to_owned();
    let folder = match reply.get("folder") {
        None | Some(Json::Null) => no_folder_queries(),
        Some(folder) => folder_queries_of(Some(folder), None),
    };
    let mine = list_of(reply.get("mine"), mine_of).into_iter().map(SavedQuery::Me);
    let tree = tree_names_of(reply.get("databases"));
    let files = folder
        .queries
        .into_iter()
        .map(SavedQuery::Folder)
        .filter(|each| is_for_connection(each, &connection_name) && is_in_tree(each, &tree));
    let items = saved_in_order(mine.chain(files).collect()).into_iter().map(item_of).collect();
    ConnectionQueries { connection_name, items }
}

/// The saved queries of the connection, as JSON ([`connection_queries`]).
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&connection_queries(replies)))
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "saved-query.connection-list", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_connection_list {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::saved_query::file_format::query_file_text;
        use crate::saved_query::testing::{REPO_FOLDER, app_state, context_on, find, mine, paid};
        use crate::saved_query::types::{FolderSavedQuery, MySavedQuery, QueryFile, mine_json};
        use datardo_shared::ids::ConnectionId;
        use datardo_shared::js::{json_text, utf16_length};
        use serde_json::json;

        fn file_of(name: &str, more: &Json) -> String {
            let mut fields = json!({ "name": name, "database": "shop", "collection": "orders", "filter": "{}" });
            if let (Some(fields), Some(more)) = (fields.as_object_mut(), more.as_object()) {
                for (key, value) in more {
                    fields.insert(key.clone(), value.clone());
                }
            }
            json_text(&fields)
        }

        fn reading(files: &[(&str, String)]) -> Json {
            json!({
                "folder": REPO_FOLDER,
                "files": files
                    .iter()
                    .map(|(file, text)| json!({ "file": file, "text": text, "size": utf16_length(text) }))
                    .collect::<Vec<_>>(),
            })
        }

        fn folder() -> Json {
            let paid_this_month = query_file_text(&QueryFile {
                name: "Paid this month".to_owned(),
                description: None,
                connection: None,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                query: paid(),
            });
            reading(&[
                ("shop/orders/paid-this-month.json", paid_this_month),
                ("shop/orders/prod.json", file_of("Prod only", &json!({ "connection": "Production" }))),
                (
                    "shop/archive/old.json",
                    json_text(&json!({ "name": "Old", "database": "shop", "collection": "archive" })),
                ),
                ("logs/x.json", json_text(&json!({ "name": "Logs", "database": "logs", "collection": "x" }))),
            ])
        }

        fn databases() -> Json {
            json!([{ "name": "shop", "collections": ["orders"] }, { "name": "logs" }])
        }

        fn parsed(reply: Json) -> ConnectionQueries {
            connection_queries(&[Reply::App(reply)])
        }

        #[test]
        fn finds_paid_this_month_by_paid_on_local_as_shop_orders_folder() {
            let result =
                parsed(json!({ "connectionName": "Local", "mine": [], "folder": folder(), "databases": databases() }));
            let found: Vec<[&str; 3]> = result
                .items
                .iter()
                .filter(|each| is_found(each, "paid"))
                .map(|each| [each.title.as_str(), each.context.as_str(), each.line.as_str()])
                .collect();
            assert_eq!(found, [["Paid this month", "shop.orders · Folder", "{ status: \"paid\" }"]]);
        }

        #[test]
        fn does_not_find_a_file_for_production_nor_one_for_a_collection_local_does_not_have_a_database_not_read_yet_lists_its_files()
         {
            let result =
                parsed(json!({ "connectionName": "Local", "mine": [], "folder": folder(), "databases": databases() }));
            assert_eq!(
                result.items.iter().map(|each| each.title.as_str()).collect::<Vec<_>>(),
                ["Logs", "Paid this month"]
            );
        }

        #[test]
        fn lists_the_queries_for_me_of_the_connection_given_found_by_name_description_or_collection() {
            let big = MySavedQuery { description: Some("Over 100".to_owned()), ..mine("Big", find("{}", "", "")) };
            let result = parsed(json!({ "connectionName": "Local", "mine": [mine_json(&big)], "folder": null }));
            let item = result.items.first().unwrap();
            assert_eq!(item.context, "shop.orders · Me");
            assert!(is_found(item, "over"));
            assert!(is_found(item, "ORDERS"));
            assert!(!is_found(item, "sales"));
        }

        #[test]
        fn asks_for_the_saved_queries_of_the_current_connection_and_lists_none_when_there_are_none() {
            let mut state = app_state();
            state.nav.current = Some(ConnectionId::from("c-prod"));
            let context = context_on("saved-query.connection-list", "c-local", state);
            let start = (FEATURE.request)(&context, &Json::Null).unwrap();
            let ReadStart::Request(request) = start else { panic!("not a request: {start:?}") };
            assert_json(
                &request,
                &json!({
                    "kind": "app",
                    "action": "saved-query.connection-list",
                    "args": { "connection": "c-prod", "queriesFolder": REPO_FOLDER },
                }),
            );
            assert!(parsed(json!({ "connectionName": "Local", "mine": [], "folder": null })).items.is_empty());
        }

        #[test]
        fn pins_a_query_for_me_with_the_query_itself_and_one_in_the_folder_with_the_path_of_its_file() {
            assert_eq!(
                pin_of(&SavedQuery::Me(mine("Paid", paid()))),
                json!({
                    "kind": "saved-query",
                    "place": "me",
                    "database": "shop",
                    "collection": "orders",
                    "name": "Paid",
                    "query": { "kind": "find", "filter": "{ status: \"paid\" }", "sort": "", "projection": "" },
                })
            );
            let file = FolderSavedQuery {
                name: "P".to_owned(),
                description: None,
                connection: None,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                query: find("{}", "", ""),
                file: "shop/orders/p.json".to_owned(),
            };
            assert_eq!(
                pin_of(&SavedQuery::Folder(file)),
                json!({
                    "kind": "saved-query",
                    "place": "folder",
                    "database": "shop",
                    "collection": "orders",
                    "name": "P",
                    "file": "shop/orders/p.json",
                })
            );
        }

        // From `test/unit/saved-query/wiring.test.ts`.

        /// What `saved-query.connection-list` gives for Local, from what the main process read.
        fn local_queries() -> ConnectionQueries {
            let text = json_text(&json!({
                "name": "Paid this month",
                "database": "shop",
                "collection": "orders",
                "filter": "{ status: \"paid\" }",
            }));
            parsed(json!({
                "connectionName": "Local",
                "mine": [],
                "folder": {
                    "folder": REPO_FOLDER,
                    "files": [{ "file": "shop/orders/paid-this-month.json", "size": 10, "text": text }],
                },
            }))
        }

        /// What Go to finds for `typed`, with the saved queries of Local known.
        fn looked(typed: &str, state: &datardo_shared::state::AppState) -> Vec<crate::palette::types::Candidate> {
            use crate::palette::sources::{Looked, SourcesInput, sources};
            use crate::palette::types::PaletteKnowledge;
            let knowledge = PaletteKnowledge {
                saved_queries: Some([("c-local".to_owned(), local_queries())].into_iter().collect()),
                ..PaletteKnowledge::default()
            };
            match sources(typed, SourcesInput { state, knowledge: &knowledge }) {
                Looked::Look { candidates, .. } => candidates,
                Looked::NothingTyped => Vec::new(),
            }
        }

        #[test]
        fn lists_paid_this_month_in_go_to_on_local_as_shop_orders_folder_and_choosing_it_opens_shop_orders_with_the_query_run()
         {
            use crate::connection::testing::assert_match;
            use crate::palette::open_result::plan as open_result;
            use crate::palette::types::CandidateKind;
            use crate::saved_query::testing::{app_args, step_texts};
            use datardo_shared::feature::first_answers;
            use datardo_shared::json::to_json;
            let mut state = app_state();
            state.nav.current = Some(ConnectionId::from("c-local"));
            let candidates = looked("paid", &state);
            let row = candidates.iter().find(|each| each.kind == CandidateKind::SavedQuery).unwrap();
            assert_match(
                row,
                &json!({ "name": "Paid this month", "context": "shop.orders \u{b7} Folder", "source": "saved-queries" }),
            );
            let args = json!({ "opens": to_json(&row.opens), "background": false });
            let outcome =
                open_result(&context_on("palette.open-result", "c-local", state), &first_answers(args)).unwrap();
            assert_eq!(step_texts(&outcome), ["set the query of orders to \"Paid this month\""]);
            assert_match(
                &app_args(&outcome, "saved-query.load"),
                &json!({
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "query": { "kind": "find", "filter": "{ status: \"paid\" }" },
                }),
            );
        }

        #[test]
        fn lists_the_saved_queries_of_a_connection_that_is_not_the_current_one_with_its_name_under() {
            let contexts: Vec<String> = looked("?", &app_state()).into_iter().map(|each| each.context).collect();
            assert_eq!(contexts, ["Local / shop.orders \u{b7} Folder"]);
        }

        #[test]
        fn starts_saved_query_run_on_a_pinned_query_with_the_query_it_names_read_from_the_list_as_it_is_now() {
            use crate::saved_query::testing::in_folder;
            use crate::saved_query::types::pin_of_saved;
            let paid_this_month =
                in_folder("Paid this month", "paid-this-month.json", find("{ status: \"paid\" }", "", ""));
            let pin = pin_of_saved(&SavedQuery::Folder(paid_this_month));
            assert_eq!(
                pin_run_args("c-local", &pin),
                Some(json!({
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "saved": { "place": "folder", "name": "Paid this month", "file": "shop/orders/paid-this-month.json" },
                }))
            );
            // `readPin` of `src/main/nav.ts` reading the pins back is the application's (`core/app`), not ported here.
        }
    }
}
